#!/usr/bin/env python3
"""Fail when a scheduled workflow's latest run on the default branch is not green.

Issue #714: scheduled workflows on ``main`` are not required checks, so a red
scheduled lane (mutation, fuzz, simulation, network, metrics, security,
verification, release) stays invisible until someone lists workflow runs by
hand. Run this helper during session-start triage:

    python3 scripts/ci/vscode-github-token.py exec -- \
        python3 scripts/ci/check-scheduled-workflows.py

Only workflows with a ``schedule:`` trigger are evaluated. The latest run on
``--branch`` decides the verdict, whatever its trigger. Only ``success``,
``skipped``, and ``neutral`` are accepted; every other conclusion, a disabled or
missing workflow, and a branch with no runs are not green. Pending runs fail too
because the lane has no green evidence yet. ``--fixture`` replays a
``{workflows, runs}`` document; ``--list-workflows`` skips the network.

The bearer token is sent only to the validated API URL, and redirects are
refused so a loopback or compromised endpoint cannot forward it to another
origin (#720).
"""

from __future__ import annotations

import argparse
import http.client
import ipaddress
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

try:
    import yaml
except ModuleNotFoundError as error:  # pragma: no cover - environment guard
    raise SystemExit(
        "error: PyYAML is required; install it with "
        "`python3 -m pip install pyyaml`"
    ) from error

ACCEPTED_CONCLUSIONS = frozenset({"success", "skipped", "neutral"})
LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost"})
DEFAULT_API_URL = "https://api.github.com"
DEFAULT_BRANCH = "main"
HTTP_TIMEOUT_SECONDS = 30
WORKFLOWS_PER_PAGE = 100
MAX_WORKFLOW_PAGES = 10
TOKEN_VARIABLES = ("GITHUB_PERSONAL_ACCESS_TOKEN", "GH_TOKEN", "GITHUB_TOKEN")
REMOTE_SCHEMES = frozenset({"https", "ssh", "git+ssh", "ssh+git"})
REMOTE_HOST = re.compile(r"^[A-Za-z0-9.-]+$")
SCP_LIKE_REMOTE = re.compile(
    r"^(?:(?P<user>[^@/?#\s:]+)@)?(?P<host>[^@:/\s?#]+):(?P<path>[^?#\s]+)$"
)
REPO_PATH = re.compile(
    r"^(?P<owner>[A-Za-z0-9_.-]+)/(?P<repo>[A-Za-z0-9_.-]+?)(?:\.git)?$"
)
API_LABEL = re.compile(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$")


class TriageError(RuntimeError):
    """An actionable triage failure that must not escape as a traceback."""


@dataclass(frozen=True)
class ScheduledWorkflow:
    """A workflow file that declares a ``schedule:`` trigger."""

    path: str
    name: str


@dataclass(frozen=True)
class RemoteWorkflow:
    """The remote Actions workflow registration."""

    id: int
    name: str
    path: str
    state: str


@dataclass(frozen=True)
class RunSummary:
    """The fields needed from an Actions workflow run."""

    id: int
    event: str
    status: str
    conclusion: str | None
    created_at: str
    url: str
    head_sha: str


@dataclass(frozen=True)
class Fixture:
    """A recorded API payload used by tests and offline triage."""

    workflows: Mapping[str, RemoteWorkflow]
    runs: Mapping[str, RunSummary | None]


@dataclass(frozen=True)
class Lane:
    """One scheduled workflow and its triage verdict."""

    workflow: ScheduledWorkflow
    remote: RemoteWorkflow | None
    run: RunSummary | None
    verdict: str
    detail: str


def _mapping(value: object, source: str) -> Mapping[str, object]:
    if not isinstance(value, dict):
        raise TriageError(f"{source}: expected a mapping")
    return cast(Mapping[str, object], value)


def _string_field(payload: Mapping[str, object], key: str, source: str) -> str:
    value = payload.get(key)
    if not isinstance(value, str):
        raise TriageError(f"{source}: field {key!r} must be a string")
    return value


def _optional_string_field(
    payload: Mapping[str, object], key: str, source: str
) -> str | None:
    value = payload.get(key)
    if value is None:
        return None
    if not isinstance(value, str):
        raise TriageError(f"{source}: field {key!r} must be a string or null")
    return value


def _integer_field(payload: Mapping[str, object], key: str, source: str) -> int:
    value = payload.get(key)
    if not isinstance(value, int) or isinstance(value, bool):
        raise TriageError(f"{source}: field {key!r} must be an integer")
    return value


def _workflow_name(payload: Mapping[Any, Any], path: Path) -> str:
    name = payload.get("name")
    if isinstance(name, str) and name.strip():
        return name
    return path.name


def _trigger_names(payload: Mapping[Any, Any], display_path: str) -> frozenset[str] | None:
    if "on" in payload:
        raw = payload["on"]
    elif True in payload:
        # PyYAML resolves the YAML 1.1 ``on`` key to the boolean True.
        raw = payload[True]
    else:
        return None
    if raw is None:
        return frozenset()
    if isinstance(raw, str):
        return frozenset({raw})
    if isinstance(raw, (list, tuple)):
        names: set[str] = set()
        for item in raw:
            if not isinstance(item, str):
                raise TriageError(f"{display_path}: trigger names must be strings")
            names.add(item)
        return frozenset(names)
    if isinstance(raw, dict):
        names = set()
        for key in raw:
            if not isinstance(key, str):
                raise TriageError(f"{display_path}: trigger names must be strings")
            names.add(key)
        return frozenset(names)
    raise TriageError(
        f"{display_path}: the 'on' trigger must be a string, list, or mapping"
    )


def _yaml_error_line(error: yaml.YAMLError) -> int:
    """Return the 1-based line of a YAML parse error, or 0 when unknown."""
    mark = getattr(error, "problem_mark", None)
    line = getattr(mark, "line", None)
    return line + 1 if isinstance(line, int) and line >= 0 else 0


def discover_scheduled_workflows(root: Path) -> list[ScheduledWorkflow]:
    """Return every workflow under root that declares a schedule trigger."""
    workflows_dir = root / ".github" / "workflows"
    if not workflows_dir.is_dir():
        raise TriageError(f"cannot find workflow directory: {workflows_dir}")
    discovered: list[ScheduledWorkflow] = []
    candidates = sorted([*workflows_dir.glob("*.yml"), *workflows_dir.glob("*.yaml")])
    for path in candidates:
        display_path = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeError) as error:
            raise TriageError(
                f"{display_path}:0: cannot read workflow: {error}"
            ) from error
        try:
            payload = yaml.safe_load(text)
        except yaml.YAMLError as error:
            raise TriageError(
                f"{display_path}:{_yaml_error_line(error)}: invalid YAML: {error}"
            ) from error
        if payload is None:
            continue
        document = _mapping(payload, display_path)
        trigger_names = _trigger_names(document, display_path)
        if trigger_names is None or "schedule" not in trigger_names:
            continue
        discovered.append(
            ScheduledWorkflow(
                path=display_path,
                name=_workflow_name(document, path),
            )
        )
    return discovered


def _remote_workflow(entry: object, source: str) -> RemoteWorkflow:
    payload = _mapping(entry, source)
    return RemoteWorkflow(
        id=_integer_field(payload, "id", source),
        name=_string_field(payload, "name", source),
        path=_string_field(payload, "path", source),
        state=_string_field(payload, "state", source),
    )


def _run_summary(entry: object, source: str) -> RunSummary:
    payload = _mapping(entry, source)
    return RunSummary(
        id=_integer_field(payload, "id", source),
        event=_string_field(payload, "event", source),
        status=_string_field(payload, "status", source),
        conclusion=_optional_string_field(payload, "conclusion", source),
        created_at=_string_field(payload, "created_at", source),
        url=_string_field(payload, "html_url", source),
        head_sha=_string_field(payload, "head_sha", source),
    )


def load_fixture(path: Path) -> Fixture:
    """Load a recorded API payload, failing closed on malformed input."""
    display_path = path.as_posix()
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        raise TriageError(f"{display_path}:0: cannot read fixture: {error}") from error
    try:
        payload = json.loads(text)
    except json.JSONDecodeError as error:
        raise TriageError(
            f"{display_path}:{error.lineno}: invalid JSON: {error}"
        ) from error
    document = _mapping(payload, display_path)
    raw_workflows = document.get("workflows")
    if not isinstance(raw_workflows, list):
        raise TriageError(f"{display_path}: 'workflows' must be a JSON array")
    workflows: dict[str, RemoteWorkflow] = {}
    for entry in raw_workflows:
        remote = _remote_workflow(entry, display_path)
        workflows[remote.path] = remote
    raw_runs = document.get("runs")
    if not isinstance(raw_runs, dict):
        raise TriageError(f"{display_path}: 'runs' must be a JSON object")
    runs: dict[str, RunSummary | None] = {}
    for workflow_path, entry in cast(Mapping[str, object], raw_runs).items():
        if entry is None:
            runs[workflow_path] = None
            continue
        runs[workflow_path] = _run_summary(entry, f"{display_path}:{workflow_path}")
    return Fixture(workflows=workflows, runs=runs)


def resolve_token(environment: Mapping[str, str]) -> str:
    """Return a GitHub token from the environment or fail with a remedy."""
    for variable in TOKEN_VARIABLES:
        value = environment.get(variable, "").strip()
        if value:
            return value
    raise TriageError(
        "no GitHub token found; set GITHUB_PERSONAL_ACCESS_TOKEN or GH_TOKEN, "
        "or run `python3 scripts/ci/vscode-github-token.py exec -- "
        "python3 scripts/ci/check-scheduled-workflows.py`"
    )


def _remote_path(remote: str) -> str | None:
    """Return the ``owner/name`` path from a supported Git origin, or None."""
    if any(char.isspace() for char in remote) or "?" in remote or "#" in remote:
        return None
    if "://" in remote:
        try:
            parsed = urllib.parse.urlsplit(remote)
            host = parsed.hostname
            _ = parsed.port  # Raises ValueError on a malformed port.
        except ValueError:
            return None
        authority = parsed.netloc.rsplit("@", 1)[-1]
        if (
            parsed.scheme not in REMOTE_SCHEMES
            or host is None
            or REMOTE_HOST.fullmatch(host) is None
            or authority.endswith(":")
            or not parsed.path.startswith("/")
        ):
            return None
        return parsed.path.removeprefix("/")
    match = SCP_LIKE_REMOTE.fullmatch(remote)
    if match is None:
        return None
    host = match.group("host")
    if match.group("user") is None and len(host) == 1 and host.isalpha():
        # A drive-relative Windows path such as C:owner/repo, not scp-like.
        return None
    return match.group("path")


def default_repo(root: Path) -> str:
    """Derive ``owner/name`` from the checkout's origin remote."""
    result = subprocess.run(
        ["git", "-C", str(root), "config", "--get", "remote.origin.url"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise TriageError(
            "cannot determine the repository from the origin remote; "
            "pass --repo OWNER/NAME"
        )
    remote = result.stdout.strip()
    path = _remote_path(remote)
    match = REPO_PATH.fullmatch(path) if path is not None else None
    if (
        match is None
        or match.group("owner") in {".", ".."}
        or match.group("repo") in {".", ".."}
    ):
        raise TriageError(
            f"cannot parse the origin remote {remote!r}; "
            "pass --repo OWNER/NAME"
        )
    return f"{match.group('owner')}/{match.group('repo')}"


def _valid_dns_name(host: str) -> bool:
    """Accept a DNS name whose labels are 1-63 characters and hyphen-safe."""
    name = host[:-1] if host.endswith(".") else host
    if not name or len(name) > 253:
        return False
    return all(API_LABEL.fullmatch(label) is not None for label in name.split("."))


def _valid_api_host(host: str) -> bool:
    """Accept a DNS name, IPv4 literal, or IPv6 literal and nothing else."""
    if _valid_dns_name(host):
        return True
    try:
        ipaddress.ip_address(host)
    except ValueError:
        return False
    return True


def validate_api_url(api_url: str) -> str:
    """Return the API base URL without a trailing slash, or fail closed.

    Bearer tokens must never cross an unencrypted connection, so plain HTTP is
    accepted only for a loopback test endpoint. Whitespace and non-printable
    characters are rejected before parsing because ``urlsplit`` silently strips
    some of them and would turn a malformed endpoint into a different host
    (#722).
    """
    if any(character.isspace() or not character.isprintable() for character in api_url):
        raise TriageError(
            f"--api-url is not a valid URL: {api_url!r}: "
            "whitespace and non-printable characters are not allowed"
        )
    try:
        parsed = urllib.parse.urlsplit(api_url)
        host = parsed.hostname
        _ = parsed.port  # Raises ValueError on a malformed port.
    except ValueError as error:
        raise TriageError(
            f"--api-url is not a valid URL: {api_url!r}: {error}"
        ) from error
    if host is None:
        raise TriageError(f"--api-url is not a valid URL: {api_url!r}: no host")
    if not _valid_api_host(host):
        raise TriageError(
            f"--api-url is not a valid URL: {api_url!r}: invalid host {host!r}"
        )
    if parsed.scheme == "https":
        return api_url.rstrip("/")
    if parsed.scheme == "http" and host in LOOPBACK_HOSTS:
        return api_url.rstrip("/")
    raise TriageError(
        "--api-url must be an https URL with a host; http is allowed only for "
        f"a loopback test endpoint: {api_url!r}"
    )


class _RefuseRedirects(urllib.request.HTTPRedirectHandler):
    """Refuse redirects so the bearer token cannot cross origins.

    ``urlopen`` follows redirects and forwards ``Authorization`` to the new
    origin. The API URL is validated before use, but a loopback or compromised
    endpoint could still bounce the token over plaintext, so every redirect is
    refused instead of re-validated (#720).
    """

    def redirect_request(
        self,
        req: urllib.request.Request,
        fp: Any,
        code: int,
        msg: str,
        headers: Any,
        newurl: str,
    ) -> None:
        del req, fp, headers
        raise TriageError(
            f"GitHub API redirected ({code} {msg}) to {newurl}; refusing to "
            "follow a redirect with a credential"
        )


def _http_json(url: str, token: str) -> object:
    request = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "fortress-rollback-scheduled-lane-triage",
        },
    )
    opener = urllib.request.build_opener(_RefuseRedirects)
    try:
        with opener.open(request, timeout=HTTP_TIMEOUT_SECONDS) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        raise TriageError(f"GitHub API returned HTTP {error.code} for {url}") from error
    except urllib.error.URLError as error:
        raise TriageError(f"cannot reach the GitHub API at {url}: {error.reason}") from error
    except (TimeoutError, OSError) as error:
        raise TriageError(f"cannot reach the GitHub API at {url}: {error}") from error
    except http.client.HTTPException as error:
        raise TriageError(f"malformed HTTP response for {url}: {error}") from error
    except json.JSONDecodeError as error:
        raise TriageError(f"GitHub API returned invalid JSON for {url}: {error}") from error


def fetch_remote_workflows(
    repo: str, api_url: str, token: str
) -> dict[str, RemoteWorkflow]:
    """Return the remote workflow registrations keyed by repository path."""
    workflows: dict[str, RemoteWorkflow] = {}
    total_count: int | None = None
    seen_entries = 0
    for page in range(1, MAX_WORKFLOW_PAGES + 1):
        url = (
            f"{api_url}/repos/{repo}/actions/workflows"
            f"?per_page={WORKFLOWS_PER_PAGE}&page={page}"
        )
        payload = _mapping(_http_json(url, token), url)
        entries = payload.get("workflows")
        if not isinstance(entries, list):
            raise TriageError(f"{url}: 'workflows' must be a JSON array")
        seen_entries += len(entries)
        for entry in entries:
            remote = _remote_workflow(entry, url)
            if remote.path in workflows:
                raise TriageError(
                    f"{url}: workflow listing repeated {remote.path!r}; "
                    "refusing to evaluate a duplicate pagination snapshot"
                )
            workflows[remote.path] = remote
        page_total = _integer_field(payload, "total_count", url)
        if total_count is None:
            total_count = page_total
        elif page_total != total_count:
            raise TriageError(
                f"{url}: workflow listing reported {page_total} total "
                f"registrations but the first page reported {total_count}; "
                "rerun the triage; refusing to evaluate an inconsistent list"
            )
        if seen_entries >= total_count or not entries:
            break
    else:
        raise TriageError(
            f"workflow listing exceeded {MAX_WORKFLOW_PAGES} pages; "
            "refusing to evaluate an incomplete list"
        )
    if total_count is not None and seen_entries != total_count:
        raise TriageError(
            f"workflow listing returned {seen_entries} of {total_count} "
            "registrations; refusing to evaluate an incomplete list"
        )
    return workflows


def fetch_latest_run(
    repo: str, workflow_id: int, branch: str, api_url: str, token: str
) -> RunSummary | None:
    """Return the latest run for workflow_id on branch, or None."""
    branch_query = urllib.parse.quote(branch, safe="")
    url = (
        f"{api_url}/repos/{repo}/actions/workflows/{workflow_id}/runs"
        f"?branch={branch_query}&per_page=1"
    )
    payload = _mapping(_http_json(url, token), url)
    runs = payload.get("workflow_runs")
    if not isinstance(runs, list):
        raise TriageError(f"{url}: 'workflow_runs' must be a JSON array")
    if not runs:
        return None
    return _run_summary(runs[0], url)


def evaluate(
    workflow: ScheduledWorkflow,
    remote: RemoteWorkflow | None,
    run: RunSummary | None,
    branch: str,
) -> Lane:
    """Classify one scheduled lane from its latest run."""
    if remote is None:
        return Lane(
            workflow,
            remote,
            run,
            "failed",
            "workflow is not registered on the remote",
        )
    if remote.state != "active":
        return Lane(
            workflow,
            remote,
            run,
            "failed",
            f"workflow state is {remote.state}",
        )
    if run is None:
        return Lane(workflow, remote, run, "failed", f"no runs on {branch}")
    if run.status != "completed":
        return Lane(workflow, remote, run, "pending", f"run is {run.status}")
    if run.conclusion is None:
        return Lane(
            workflow,
            remote,
            run,
            "failed",
            "completed run has no conclusion",
        )
    if run.conclusion in ACCEPTED_CONCLUSIONS:
        return Lane(workflow, remote, run, "accepted", f"conclusion is {run.conclusion}")
    return Lane(workflow, remote, run, "failed", f"conclusion is {run.conclusion}")


def summarize(lanes: Sequence[Lane]) -> dict[str, int]:
    """Return verdict counts for a lane list."""
    summary = {"total": len(lanes), "accepted": 0, "pending": 0, "failed": 0}
    for lane in lanes:
        summary[lane.verdict] += 1
    return summary


def sanitize_text(value: str) -> str:
    """Escape non-printable characters so untrusted fields cannot control a terminal.

    Workflow names, paths, remote run fields, and API error text can come from a
    repository or a loopback ``--api-url`` stub. Escaping every non-printable
    character keeps a terminal escape sequence from being interpreted while
    remaining readable (``\\x1b``, ``\\u200b``, and so on); #722.
    """
    escaped: list[str] = []
    for character in value:
        if character.isprintable():
            escaped.append(character)
            continue
        code = ord(character)
        if code <= 0xFF:
            escaped.append(f"\\x{code:02x}")
        elif code <= 0xFFFF:
            escaped.append(f"\\u{code:04x}")
        else:
            escaped.append(f"\\U{code:08x}")
    return "".join(escaped)


def render_text(lanes: Sequence[Lane], repo: str, branch: str) -> str:
    """Render the human-readable triage table."""
    lines = [
        f"scheduled workflow triage: {sanitize_text(repo)} @ {sanitize_text(branch)}",
        "",
    ]
    for lane in lanes:
        lines.append(
            f"{lane.verdict:<8} {sanitize_text(lane.workflow.name)} "
            f"({sanitize_text(lane.workflow.path)})"
        )
        details = [sanitize_text(lane.detail)]
        if lane.run is not None:
            conclusion = (
                lane.run.conclusion if lane.run.conclusion is not None else "none"
            )
            details.append(
                f"event={sanitize_text(lane.run.event)} "
                f"status={sanitize_text(lane.run.status)} "
                f"conclusion={sanitize_text(conclusion)} "
                f"created={sanitize_text(lane.run.created_at)} "
                f"run={lane.run.id}"
            )
        lines.append("         " + " | ".join(details))
    summary = summarize(lanes)
    lines.append("")
    lines.append(
        f"summary: {summary['accepted']} accepted, {summary['pending']} pending, "
        f"{summary['failed']} failed, {summary['total']} total"
    )
    return "\n".join(lines)


def render_json(lanes: Sequence[Lane], repo: str, branch: str) -> str:
    """Render the machine-readable triage report."""
    summary = summarize(lanes)
    lanes_payload = []
    for lane in lanes:
        run = lane.run
        lanes_payload.append(
            {
                "workflow": lane.workflow.name,
                "path": lane.workflow.path,
                "verdict": lane.verdict,
                "detail": lane.detail,
                "remote_state": None if lane.remote is None else lane.remote.state,
                "event": None if run is None else run.event,
                "status": None if run is None else run.status,
                "conclusion": None if run is None else run.conclusion,
                "created_at": None if run is None else run.created_at,
                "run_id": None if run is None else run.id,
                "run_url": None if run is None else run.url,
                "head_sha": None if run is None else run.head_sha,
            }
        )
    return json.dumps(
        {
            "repo": repo,
            "branch": branch,
            "accepted": summary["failed"] == 0 and summary["pending"] == 0,
            "summary": summary,
            "lanes": lanes_payload,
        },
        indent=2,
        sort_keys=True,
    )


def _print_lane_errors(lanes: Sequence[Lane]) -> None:
    for lane in lanes:
        if lane.verdict == "accepted":
            continue
        qualifier = "is pending" if lane.verdict == "pending" else "is not green"
        run = ""
        if lane.run is not None:
            run = f" (run {lane.run.id}: {sanitize_text(lane.run.url)})"
        print(
            f"error: scheduled lane {qualifier}: "
            f"{sanitize_text(lane.workflow.name)} "
            f"({sanitize_text(lane.workflow.path)}): "
            f"{sanitize_text(lane.detail)}{run}",
            file=sys.stderr,
        )


def triage(args: argparse.Namespace) -> int:
    """Evaluate every scheduled workflow and return the process exit code."""
    workflows = discover_scheduled_workflows(args.workflow_root)
    if not workflows:
        raise TriageError(
            f"no schedule-triggered workflows under {args.workflow_root}/.github/workflows"
        )
    if args.list_workflows:
        print(
            json.dumps(
                {
                    "workflows": [
                        {"path": workflow.path} for workflow in workflows
                    ]
                },
                indent=2,
                sort_keys=True,
            )
        )
        return 0

    repo = args.repo or default_repo(args.workflow_root)
    fixture = load_fixture(args.fixture) if args.fixture is not None else None
    api_url = args.api_url if fixture is not None else validate_api_url(args.api_url)
    if fixture is not None:
        token: str | None = None
        remote_workflows = fixture.workflows
    else:
        token = resolve_token(os.environ)
        remote_workflows = fetch_remote_workflows(repo, api_url, token)

    lanes: list[Lane] = []
    for workflow in workflows:
        remote = remote_workflows.get(workflow.path)
        if fixture is not None:
            run = fixture.runs.get(workflow.path)
        elif remote is not None:
            if token is None:
                raise TriageError(
                    "internal error: network triage requires a GitHub token"
                )
            run = fetch_latest_run(
                repo, remote.id, args.branch, api_url, token
            )
        else:
            run = None
        lanes.append(evaluate(workflow, remote, run, args.branch))

    if args.json:
        print(render_json(lanes, repo, args.branch))
    else:
        print(render_text(lanes, repo, args.branch))
    _print_lane_errors(lanes)
    summary = summarize(lanes)
    return 0 if summary["failed"] == 0 and summary["pending"] == 0 else 1


def build_parser() -> argparse.ArgumentParser:
    """Build the command-line parser."""
    parser = argparse.ArgumentParser(
        description=(
            "Fail when a schedule-triggered workflow's latest run on the "
            "default branch is not green."
        )
    )
    parser.add_argument(
        "--repo",
        help="GitHub repository as OWNER/NAME (default: derive from origin)",
    )
    parser.add_argument(
        "--branch",
        default=DEFAULT_BRANCH,
        help=f"default branch to inspect (default: {DEFAULT_BRANCH})",
    )
    parser.add_argument(
        "--workflow-root",
        type=Path,
        default=Path("."),
        help="checkout root containing .github/workflows (default: .)",
    )
    parser.add_argument(
        "--fixture",
        type=Path,
        help="recorded {workflows, runs} fixture to replay instead of contacting GitHub",
    )
    parser.add_argument(
        "--api-url",
        default=DEFAULT_API_URL,
        help=f"GitHub API base URL (default: {DEFAULT_API_URL})",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="emit a machine-readable report",
    )
    parser.add_argument(
        "--list-workflows",
        action="store_true",
        help="print the discovered scheduled workflows as JSON and exit",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    """CLI entry point."""
    args = build_parser().parse_args(argv)
    try:
        return triage(args)
    except TriageError as error:
        print(
            f"scheduled-lane-triage: error: {sanitize_text(str(error))}",
            file=sys.stderr,
        )
        return 1
    except (OSError, UnicodeError, http.client.HTTPException) as error:
        print(
            f"scheduled-lane-triage: error: {sanitize_text(str(error))}",
            file=sys.stderr,
        )
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
