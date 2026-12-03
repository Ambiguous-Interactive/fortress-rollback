#!/usr/bin/env python3
"""Replace a pull request body through REST and verify the stored result.

`gh pr edit <n> --body-file <file>` fails on gh 2.46 with a GraphQL
`projectCards` deprecation error, exits non-zero, and leaves the body
unchanged (issue #653). A session that trusts the command can hand off a pull
request without the required goal, evidence, risk, and rollback sections.

This helper uses the REST pull-request endpoint instead:

    python3 scripts/ci/edit-pr-body.py <pr-number> --body-file <path>

It PATCHes ``{"body": ...}`` through ``gh api``, then GETs the pull request
and exits non-zero unless the stored body matches the requested body. The
resolved repository hostname (or an explicit ``--hostname``) is passed to both
calls, so an Enterprise checkout cannot write a same-named github.com
repository. The helper never runs ``gh pr edit``, never guesses a repository,
preserves the body file's line endings, and never echoes body contents.

Exit codes:
    0  the stored body matches the requested body
    1  validation, API, or verification failure
    2  command-line usage error
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import urllib.parse
from dataclasses import dataclass
from pathlib import Path

REPO_PATTERN = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
HOSTNAME_LABEL = re.compile(r"^[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?$")
GH_TIMEOUT_SECONDS = 60
GITHUB_PR_BODY_LIMIT = 65_536


class EditError(RuntimeError):
    """An actionable failure that must not escape as a traceback."""


@dataclass(frozen=True)
class GitHubTarget:
    """The repository and host that both REST calls must address."""

    repo: str
    hostname: str


@dataclass(frozen=True)
class PullRequest:
    """The fields this helper verifies after the REST update."""

    number: int
    body: str


def _run_gh(arguments: list[str], *, stdin: str | None = None) -> str:
    """Run one gh invocation, converting every failure into EditError."""
    # Fixed executable, list arguments (never a shell), and validated
    # repo/host/PR inputs; the body travels on stdin, so no argument can be
    # reinterpreted as shell syntax.
    try:
        result = subprocess.run(
            ["gh", *arguments],
            input=stdin,
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=False,
            timeout=GH_TIMEOUT_SECONDS,
        )
    except FileNotFoundError as error:
        raise EditError("gh executable not found on PATH") from error
    except OSError as error:
        raise EditError(f"cannot run gh: {error.strerror or error}") from error
    except UnicodeDecodeError as error:
        raise EditError(f"gh emitted non-UTF-8 output: {error}") from error
    except subprocess.TimeoutExpired as error:
        raise EditError(
            f"gh {' '.join(arguments)} timed out after {GH_TIMEOUT_SECONDS}s"
        ) from error
    if result.returncode != 0:
        lines = result.stderr.strip().splitlines()
        detail = lines[0] if lines else f"exit status {result.returncode}"
        raise EditError(f"gh {' '.join(arguments)} failed: {detail}")
    return result.stdout


def _is_valid_repo(value: str) -> bool:
    """Return whether value is one literal OWNER/REPO path pair."""
    if not REPO_PATTERN.fullmatch(value):
        return False
    owner, name = value.split("/")
    return owner not in {".", ".."} and name not in {".", ".."}


def _is_valid_hostname(value: str) -> bool:
    """Return whether value is a plain DNS hostname (no scheme, port, or dots-only labels)."""
    return bool(value) and all(
        HOSTNAME_LABEL.fullmatch(label) for label in value.split(".")
    )


def _parse_repo_argument(value: str) -> str:
    """argparse type for an explicit OWNER/REPO override."""
    repo = value.strip()
    if not _is_valid_repo(repo):
        raise argparse.ArgumentTypeError(f"expected OWNER/REPO, got {value!r}")
    return repo


def _parse_hostname_argument(value: str) -> str:
    """argparse type for an explicit GitHub hostname override."""
    hostname = value.strip()
    if not _is_valid_hostname(hostname):
        raise argparse.ArgumentTypeError(
            f"expected a hostname such as github.com, got {value!r}"
        )
    return hostname


def _parse_repository_payload(output: str) -> GitHubTarget:
    """Parse `gh repo view --json nameWithOwner,url` without losing the host."""
    try:
        payload = json.loads(output)
    except json.JSONDecodeError as error:
        raise EditError(
            f"gh returned invalid JSON for the repository: {error.msg}"
        ) from error
    if not isinstance(payload, dict):
        raise EditError("gh returned an unexpected repository payload")
    repo = payload.get("nameWithOwner")
    url = payload.get("url")
    if not isinstance(repo, str) or not _is_valid_repo(repo):
        raise EditError(f"cannot resolve the repository: gh returned {repo!r}")
    if not isinstance(url, str):
        raise EditError("cannot resolve the repository host: gh returned no url")
    try:
        hostname = urllib.parse.urlsplit(url).hostname
    except ValueError as error:
        raise EditError(f"cannot parse the repository URL {url!r}: {error}") from error
    if hostname is None or not _is_valid_hostname(hostname):
        raise EditError(f"cannot resolve the repository host from {url!r}")
    return GitHubTarget(repo=repo, hostname=hostname)


def _resolve_checkout_hostname() -> str:
    """Return the current checkout's host when --repo names another repository."""
    try:
        return _parse_repository_payload(
            _run_gh(["repo", "view", "--json", "nameWithOwner,url"])
        ).hostname
    except EditError as error:
        raise EditError(
            f"cannot resolve the checkout hostname ({error}); "
            "pass --hostname with --repo"
        ) from error


def _resolve_target(
    explicit_repo: str | None, explicit_hostname: str | None
) -> GitHubTarget:
    """Resolve the repository and the host that owns it."""
    if explicit_repo is not None:
        hostname = explicit_hostname or _resolve_checkout_hostname()
        return GitHubTarget(repo=explicit_repo, hostname=hostname)
    target = _parse_repository_payload(
        _run_gh(["repo", "view", "--json", "nameWithOwner,url"])
    )
    return GitHubTarget(
        repo=target.repo,
        hostname=explicit_hostname or target.hostname,
    )


def _read_body(path: Path) -> str:
    """Read the body file once and reject inputs that cannot be valid."""
    try:
        with path.open("r", encoding="utf-8", newline="") as handle:
            # Bound the read so a multi-gigabyte file is never loaded just to
            # discover that GitHub would reject it.
            body = handle.read(GITHUB_PR_BODY_LIMIT + 1)
    except UnicodeDecodeError as error:
        raise EditError(f"--body-file {path} is not valid UTF-8: {error}") from error
    except OSError as error:
        raise EditError(
            f"cannot read --body-file {path}: {error.strerror or error}"
        ) from error
    if not body.strip():
        raise EditError("--body-file is empty; refusing to clear the pull request body")
    if len(body) > GITHUB_PR_BODY_LIMIT:
        raise EditError(
            f"--body-file is {len(body)} characters; "
            f"GitHub limits pull request bodies to {GITHUB_PR_BODY_LIMIT}"
        )
    return body


def _patch_body(target: GitHubTarget, number: int, body: str) -> None:
    """PATCH the body through REST; never use `gh pr edit`."""
    _run_gh(
        [
            "api",
            "--hostname",
            target.hostname,
            "--method",
            "PATCH",
            f"repos/{target.repo}/pulls/{number}",
            "--input",
            "-",
        ],
        stdin=json.dumps({"body": body}),
    )


def _read_pr(target: GitHubTarget, number: int) -> PullRequest:
    """Read the stored pull request and validate the response shape."""
    output = _run_gh(
        [
            "api",
            "--hostname",
            target.hostname,
            f"repos/{target.repo}/pulls/{number}",
        ]
    )
    try:
        payload = json.loads(output)
    except json.JSONDecodeError as error:
        raise EditError(
            f"gh returned invalid JSON for PR #{number}: {error.msg}"
        ) from error
    if not isinstance(payload, dict):
        raise EditError(f"gh returned an unexpected payload for PR #{number}")
    stored_number = payload.get("number")
    stored_body = payload.get("body")
    if stored_number != number:
        raise EditError(f"gh returned PR #{stored_number!r}, expected #{number}")
    if not isinstance(stored_body, str):
        raise EditError(f"gh returned no body for PR #{number}")
    return PullRequest(number=stored_number, body=stored_body)


def main(argv: list[str] | None = None) -> int:
    """Patch one pull request body and verify the stored value."""
    parser = argparse.ArgumentParser(
        description="Replace a pull request body through REST and verify it stuck."
    )
    parser.add_argument("pr_number", type=int, help="pull request number")
    parser.add_argument(
        "--body-file",
        type=Path,
        required=True,
        help="UTF-8 file containing the complete pull request body",
    )
    parser.add_argument(
        "--repo",
        type=_parse_repo_argument,
        help=(
            "OWNER/REPO target (default: the current gh repository; the "
            "checkout hostname is kept unless --hostname is given)"
        ),
    )
    parser.add_argument(
        "--hostname",
        type=_parse_hostname_argument,
        help=(
            "GitHub hostname for the REST calls (default: resolved from the "
            "checkout; an explicit --repo keeps that host and requires "
            "--hostname outside a checkout)"
        ),
    )
    args = parser.parse_args(argv)
    if args.pr_number < 1:
        parser.error("pull request number must be a positive integer")
    try:
        body = _read_body(args.body_file)
        target = _resolve_target(args.repo, args.hostname)
        _patch_body(target, args.pr_number, body)
        stored = _read_pr(target, args.pr_number)
    except EditError as error:
        print(f"edit-pr-body: error: {error}", file=sys.stderr)
        return 1
    requested_bytes = len(body.encode("utf-8"))
    if stored.body != body:
        try:
            stored_detail = f"stored {len(stored.body.encode('utf-8'))} bytes"
        except UnicodeEncodeError:
            stored_detail = "stored body is not valid UTF-8"
        print(
            "edit-pr-body: error: stored body does not match the requested body "
            f"(requested {requested_bytes} bytes, {stored_detail})",
            file=sys.stderr,
        )
        return 1
    print(f"PR #{args.pr_number} body updated and verified ({requested_bytes} bytes).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
