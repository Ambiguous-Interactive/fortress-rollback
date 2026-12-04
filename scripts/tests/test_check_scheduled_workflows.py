#!/usr/bin/env python3
"""Regression tests for the scheduled-lane session triage helper (issue #714)."""

from __future__ import annotations

import http.server
import importlib.util
import json
import os
import re
import socketserver
import subprocess
import sys
import threading
import urllib.parse
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from types import ModuleType

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "ci" / "check-scheduled-workflows.py"

TOKEN_VARIABLES = ("GITHUB_TOKEN", "GH_TOKEN", "GITHUB_PERSONAL_ACCESS_TOKEN")


def _error_lines(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [
        line
        for line in result.stderr.splitlines()
        if line.startswith("scheduled-lane-triage: error:")
    ]


class _RecordingHandler(http.server.BaseHTTPRequestHandler):
    """Serve one canned response and record every request it receives."""

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler API
        self.server.requests.append(  # type: ignore[attr-defined]
            (self.path, {key.lower(): value for key, value in self.headers.items()})
        )
        self.server.respond(self)  # type: ignore[attr-defined]

    def log_message(self, *args: object) -> None:
        """Silence the default stderr access log."""


class _Server(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True


class _RecordingServer:
    def __init__(self, respond) -> None:  # type: ignore[no-untyped-def]
        self.requests: list[tuple[str, dict[str, str]]] = []
        self._httpd = _Server(("127.0.0.1", 0), _RecordingHandler)
        self._httpd.requests = self.requests
        self._httpd.respond = respond
        self._thread = threading.Thread(target=self._httpd.serve_forever, daemon=True)
        self._thread.start()

    @property
    def url(self) -> str:
        host, port = self._httpd.server_address[:2]
        return f"http://{host}:{port}"

    def close(self) -> None:
        self._httpd.shutdown()
        self._httpd.server_close()
        self._thread.join(timeout=5)


def _json_response(
    payload: object,
) -> Callable[[http.server.BaseHTTPRequestHandler], None]:
    body = json.dumps(payload).encode("utf-8")

    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(200)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(body)))
        handler.end_headers()
        handler.wfile.write(body)

    return respond


def _status_response(
    status: int, location: str | None = None
) -> Callable[[http.server.BaseHTTPRequestHandler], None]:
    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(status)
        if location is not None:
            handler.send_header("Location", location)
        handler.send_header("Content-Length", "0")
        handler.end_headers()

    return respond


def _raw_response(
    body: bytes, *, declared_length: int | None = None
) -> Callable[[http.server.BaseHTTPRequestHandler], None]:
    """Serve a raw body, optionally lying about the length to truncate it."""

    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(200)
        handler.send_header("Content-Type", "application/json")
        handler.send_header(
            "Content-Length", str(len(body) if declared_length is None else declared_length)
        )
        handler.end_headers()
        handler.wfile.write(body)
        handler.wfile.flush()

    return respond


def _api_router(
    workflow_pages: list[dict[str, object]],
    workflow_runs: dict[int, dict[str, object]],
    *,
    repo: str = "example/owner",
) -> Callable[[http.server.BaseHTTPRequestHandler], None]:
    """Route workflow-list pages and per-workflow latest-run requests.

    A page beyond ``workflow_pages`` returns an empty workflow list so the
    pagination oracle sees an incomplete registration set.
    """

    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        parsed = urllib.parse.urlsplit(handler.path)
        query = urllib.parse.parse_qs(parsed.query)
        prefix = f"/repos/{repo}/actions/workflows"
        if parsed.path == prefix:
            page = int(query.get("page", ["1"])[0])
            if page <= len(workflow_pages):
                payload = workflow_pages[page - 1]
            else:
                expected_total = (
                    workflow_pages[0].get("total_count", 0) if workflow_pages else 0
                )
                payload = {"total_count": expected_total, "workflows": []}
            _json_response(payload)(handler)
            return
        match = re.fullmatch(rf"{re.escape(prefix)}/(?P<id>\d+)/runs", parsed.path)
        if match is not None and int(match.group("id")) in workflow_runs:
            _json_response(
                {"workflow_runs": [workflow_runs[int(match.group("id"))]]}
            )(handler)
            return
        _status_response(404)(handler)

    return respond


def _load_module() -> ModuleType:
    spec = importlib.util.spec_from_file_location("check_scheduled_workflows", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


@contextmanager
def _serving(respond) -> Iterator[_RecordingServer]:  # type: ignore[no-untyped-def]
    server = _RecordingServer(respond)
    try:
        yield server
    finally:
        server.close()


def _write_workflow(root: Path, filename: str, *, schedule: bool, name: str) -> str:
    """Write one workflow file under ``root`` and return its repo-relative path."""
    workflows = root / ".github" / "workflows"
    workflows.mkdir(parents=True, exist_ok=True)
    triggers = "on:\n  push:\n    branches: [main]\n"
    if schedule:
        triggers = "on:\n  schedule:\n    - cron: '0 3 * * *'\n"
    path = workflows / filename
    path.write_text(
        f"name: {json.dumps(name)}\n{triggers}\njobs:\n  noop:\n    runs-on: ubuntu-latest\n",
        encoding="utf-8",
    )
    return f".github/workflows/{filename}"


def _run(
    args: list[str],
    *,
    credential: str | None = "test-credential",
    repo: str | None = "example/owner",
) -> subprocess.CompletedProcess[str]:
    """Run the helper with the network credentials removed from the environment."""
    env = dict(os.environ)
    for variable in TOKEN_VARIABLES:
        env.pop(variable, None)
    if credential is not None:
        env["GITHUB_TOKEN"] = credential
    command = [sys.executable, str(SCRIPT)]
    if repo is not None:
        command.extend(["--repo", repo])
    return subprocess.run(
        [*command, *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env=env,
    )


def _git(root: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    """Run one git command in ``root`` for remote-resolution fixtures."""
    return subprocess.run(
        ["git", "-C", str(root), *args],
        capture_output=True,
        text=True,
        check=check,
    )


def _run_record(
    *,
    event: str = "schedule",
    status: str = "completed",
    conclusion: str | None = "success",
    run_id: int = 1,
) -> dict[str, object]:
    return {
        "id": run_id,
        "event": event,
        "status": status,
        "conclusion": conclusion,
        "created_at": "2026-12-01T00:00:00Z",
        "html_url": f"https://example.invalid/actions/runs/{run_id}",
        "head_sha": "0" * 40,
    }


def _write_fixture(
    root: Path,
    workflows: list[dict[str, object]],
    runs: dict[str, object],
) -> Path:
    fixture = root / "fixture.json"
    fixture.write_text(
        json.dumps({"workflows": workflows, "runs": runs}),
        encoding="utf-8",
    )
    return fixture


def _remote_workflow(
    path: str,
    *,
    name: str = "Nightly",
    workflow_id: int = 1,
    state: str = "active",
) -> dict[str, object]:
    return {"id": workflow_id, "name": name, "path": path, "state": state}


def test_list_workflows_matches_an_independent_yaml_oracle() -> None:
    workflow_dir = REPO_ROOT / ".github" / "workflows"
    expected = []
    for path in sorted([*workflow_dir.glob("*.yml"), *workflow_dir.glob("*.yaml")]):
        data = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        triggers = data.get("on", data.get(True))
        if isinstance(triggers, dict):
            scheduled = "schedule" in triggers
        elif isinstance(triggers, str):
            scheduled = triggers == "schedule"
        elif isinstance(triggers, list):
            scheduled = "schedule" in triggers
        else:
            scheduled = False
        if scheduled:
            expected.append(path.relative_to(REPO_ROOT).as_posix())

    assert expected, "the repository must have at least one scheduled workflow"
    result = _run(["--workflow-root", str(REPO_ROOT), "--list-workflows", "--json"])

    assert result.returncode == 0, result.stdout + result.stderr
    listed = [entry["path"] for entry in json.loads(result.stdout)["workflows"]]
    assert listed == expected
    assert ".github/workflows/ci-pr.yml" not in listed


def test_accepted_conclusions_pass(tmp_path: Path) -> None:
    paths = [
        _write_workflow(tmp_path, f"lane-{index}.yml", schedule=True, name=f"Lane {index}")
        for index in range(3)
    ]
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path, workflow_id=index + 1) for index, path in enumerate(paths)],
        {
            paths[0]: _run_record(conclusion="success"),
            paths[1]: _run_record(conclusion="skipped"),
            paths[2]: _run_record(conclusion="neutral"),
        },
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 0, result.stdout + result.stderr
    report = json.loads(
        _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture), "--json"]).stdout
    )
    assert report["accepted"] is True
    assert report["summary"] == {
        "total": 3,
        "accepted": 3,
        "pending": 0,
        "failed": 0,
    }
    assert {lane["verdict"] for lane in report["lanes"]} == {"accepted"}


def test_non_green_conclusions_fail_closed(tmp_path: Path) -> None:
    conclusions = ["failure", "cancelled", "timed_out", "startup_failure", "action_required", "stale"]
    paths = [
        _write_workflow(tmp_path, f"lane-{index}.yml", schedule=True, name=f"Lane {index}")
        for index in range(len(conclusions))
    ]
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path, workflow_id=index + 1) for index, path in enumerate(paths)],
        {
            path: _run_record(conclusion=conclusion, run_id=index + 1)
            for index, (path, conclusion) in enumerate(zip(paths, conclusions, strict=True))
        },
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    error_lines = [line for line in result.stderr.splitlines() if line.startswith("error:")]
    assert len(error_lines) == len(conclusions)
    for path, conclusion in zip(paths, conclusions, strict=True):
        assert any(
            path in line and f"conclusion is {conclusion}" in line for line in error_lines
        ), result.stderr


def test_a_completed_run_without_a_conclusion_fails_closed(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path)],
        {path: _run_record(conclusion=None)},
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert "completed run has no conclusion" in result.stderr


def test_queued_and_in_progress_runs_are_pending_not_green(tmp_path: Path) -> None:
    paths = [
        _write_workflow(tmp_path, f"lane-{index}.yml", schedule=True, name=f"Lane {index}")
        for index in range(2)
    ]
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path, workflow_id=index + 1) for index, path in enumerate(paths)],
        {
            paths[0]: _run_record(status="queued", conclusion=None),
            paths[1]: _run_record(status="in_progress", conclusion=None),
        },
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert "run is queued" in result.stderr
    assert "run is in_progress" in result.stderr
    report = json.loads(
        _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture), "--json"]).stdout
    )
    assert report["summary"]["pending"] == 2
    assert report["accepted"] is False


def test_a_workflow_missing_from_the_remote_fails_closed(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")
    fixture = _write_fixture(tmp_path, [], {})

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert path in result.stderr
    assert "not registered on the remote" in result.stderr


def test_a_disabled_workflow_fails_closed(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path, state="disabled_manually")],
        {path: _run_record()},
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert "workflow state is disabled_manually" in result.stderr


def test_a_workflow_without_runs_on_the_branch_fails_closed(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")
    fixture = _write_fixture(tmp_path, [_remote_workflow(path)], {path: None})

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert "no runs on main" in result.stderr


def test_malformed_fixture_fails_closed_without_a_traceback(tmp_path: Path) -> None:
    _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")
    fixture = tmp_path / "fixture.json"
    fixture.write_text('{"workflows": "not-a-list", "runs": {}}', encoding="utf-8")

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert result.stderr.startswith("scheduled-lane-triage: error:")
    assert "Traceback" not in result.stderr


def test_missing_token_fails_closed_with_an_actionable_remedy(tmp_path: Path) -> None:
    _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")

    result = _run(["--workflow-root", str(tmp_path)], credential=None)

    assert result.returncode == 1
    assert "error:" in result.stderr
    assert "GITHUB_PERSONAL_ACCESS_TOKEN" in result.stderr
    assert "vscode-github-token.py exec" in result.stderr


def test_plain_http_to_a_public_host_fails_closed(tmp_path: Path) -> None:
    _write_workflow(tmp_path, "lane.yml", schedule=True, name="Lane")

    result = _run(
        ["--workflow-root", str(tmp_path), "--api-url", "http://api.github.com"]
    )

    assert result.returncode == 1
    assert "--api-url must be an https URL with a host" in result.stderr
    assert "Traceback" not in result.stderr


def test_api_url_requires_https_except_for_loopback_test_endpoints() -> None:
    module = _load_module()

    assert module.validate_api_url("https://api.github.com/") == "https://api.github.com"
    for allowed in ("http://127.0.0.1:8080", "http://localhost:8080", "http://[::1]:8080"):
        assert module.validate_api_url(allowed) == allowed
    for rejected in ("http://api.github.com", "http://[::1", "file:///etc/passwd", "https://"):
        with pytest.raises(module.TriageError):
            module.validate_api_url(rejected)


def test_api_url_rejects_whitespace_and_control_characters() -> None:
    module = _load_module()

    assert module.validate_api_url("http://[::1]:8080") == "http://[::1]:8080"
    for rejected in (
        "https://a b",
        "https://a\tb",
        "https://a\nb",
        "https://a\rb",
        "https://a\x1b[2Jb",
        "https://a\x7fb",
        "https://a\u0085b",
        "https://api.github.com/\u2003",
        "https://api.github.com/\u00a0",
        "https://api.github.com/\u2028",
    ):
        with pytest.raises(module.TriageError, match="not a valid URL"):
            module.validate_api_url(rejected)


def test_api_url_rejects_invalid_dns_label_shapes() -> None:
    module = _load_module()

    for allowed in (
        "https://api.github.com",
        "https://a-b.example",
        "http://localhost:8080",
    ):
        assert module.validate_api_url(allowed) == allowed
    for rejected in (
        "https://-bad.example",
        "https://bad-.example",
        "https://a..b",
        "https://a_b.example",
        "https://" + "a" * 64 + ".example",
    ):
        with pytest.raises(module.TriageError, match="not a valid URL"):
            module.validate_api_url(rejected)


def test_sanitize_text_escapes_control_characters() -> None:
    module = _load_module()

    assert module.sanitize_text("plain") == "plain"
    assert module.sanitize_text("a\x1b[2Jb") == r"a\x1b[2Jb"
    assert module.sanitize_text("a\nb\tc") == r"a\x0ab\x09c"
    assert module.sanitize_text("a\u0085b") == r"a\x85b"
    assert module.sanitize_text("a\u200bb") == r"a\u200bb"


def test_scheduled_lane_diagnostics_escape_control_characters(tmp_path: Path) -> None:
    path = _write_workflow(
        tmp_path, "nightly.yml", schedule=True, name="Nightly\x1b[2Jpwn"
    )
    run = _run_record(conclusion="failure\x1b[2J")
    run["html_url"] = "https://example.invalid/actions/runs/1\x1b[2J"
    fixture = _write_fixture(tmp_path, [_remote_workflow(path)], {path: run})

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 1
    assert "\x1b" not in result.stdout
    assert "\x1b" not in result.stderr
    assert "\\x1b[2J" in result.stdout
    assert "\\x1b[2J" in result.stderr


def test_json_report_escapes_control_characters_without_changing_data(
    tmp_path: Path,
) -> None:
    path = _write_workflow(
        tmp_path, "nightly.yml", schedule=True, name="Nightly\x1b[2Jpwn"
    )
    fixture = _write_fixture(tmp_path, [_remote_workflow(path)], {path: _run_record()})

    result = _run(
        ["--workflow-root", str(tmp_path), "--fixture", str(fixture), "--json"]
    )

    assert result.returncode == 0, result.stderr
    assert "\x1b" not in result.stdout
    report = json.loads(result.stdout)
    assert report["lanes"][0]["workflow"] == "Nightly\x1b[2Jpwn"


def test_json_report_names_the_workflow_run_and_head(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "lane.yml", schedule=True, name="Release Conductor")
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path, name="Release Conductor", workflow_id=7)],
        {path: _run_record(run_id=99, conclusion="startup_failure")},
    )

    result = _run(
        ["--workflow-root", str(tmp_path), "--fixture", str(fixture), "--json"]
    )

    assert result.returncode == 1
    report = json.loads(result.stdout)
    lane = report["lanes"][0]
    assert lane["workflow"] == "Release Conductor"
    assert lane["path"] == path
    assert lane["verdict"] == "failed"
    assert lane["run_id"] == 99
    assert lane["conclusion"] == "startup_failure"
    assert re.search(r"/actions/runs/99$", lane["run_url"])
    assert lane["head_sha"] == "0" * 40


def test_redirect_is_refused_without_forwarding_the_token(tmp_path: Path) -> None:
    """A validated loopback endpoint must not bounce the token elsewhere (#720)."""
    _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    with _serving(_json_response({"workflows": [], "total_count": 0})) as sink:
        with _serving(_status_response(302, f"{sink.url}/target")) as origin:
            result = _run(["--workflow-root", str(tmp_path), "--api-url", origin.url])
        sink_requests = list(sink.requests)

    assert result.returncode == 1
    assert sink_requests == [], "the redirect target received the credential"
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "redirect" in errors[0]
    assert "test-credential" not in result.stdout + result.stderr


def test_redirect_to_a_loopback_endpoint_is_also_refused(tmp_path: Path) -> None:
    """Even a redirect that stays on loopback is not followed."""
    _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    with _serving(_json_response({"workflows": [], "total_count": 0})) as sink:
        with _serving(_status_response(307, f"{sink.url}/target")) as origin:
            result = _run(["--workflow-root", str(tmp_path), "--api-url", origin.url])
        sink_requests = list(sink.requests)

    assert result.returncode == 1
    assert sink_requests == [], "the redirect target received the credential"
    assert len(_error_lines(result)) == 1, result.stderr


def test_network_triage_accepts_a_green_scheduled_lane(tmp_path: Path) -> None:
    """Exercise the real workflows-list plus latest-run request path."""
    path = _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    router = _api_router(
        [{"total_count": 1, "workflows": [_remote_workflow(path, workflow_id=7)]}],
        {7: _run_record(run_id=99)},
    )
    with _serving(router) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])
        requests = list(server.requests)

    assert result.returncode == 0, result.stdout + result.stderr
    assert "accepted Nightly" in result.stdout
    assert "summary: 1 accepted, 0 pending, 0 failed, 1 total" in result.stdout
    assert len(requests) == 2, requests
    list_path, list_headers = requests[0]
    run_path, run_headers = requests[1]
    assert urllib.parse.urlsplit(list_path).path == (
        "/repos/example/owner/actions/workflows"
    )
    assert urllib.parse.parse_qs(urllib.parse.urlsplit(list_path).query)["page"] == ["1"]
    assert urllib.parse.urlsplit(run_path).path == (
        "/repos/example/owner/actions/workflows/7/runs"
    )
    run_query = urllib.parse.parse_qs(urllib.parse.urlsplit(run_path).query)
    assert run_query["branch"] == ["main"]
    assert run_query["per_page"] == ["1"]
    for headers in (list_headers, run_headers):
        assert headers["authorization"] == "Bearer test-credential"
        assert headers["accept"] == "application/vnd.github+json"
        assert headers["x-github-api-version"] == "2022-11-28"
        assert headers["user-agent"] == "fortress-rollback-scheduled-lane-triage"


@pytest.mark.parametrize("status", [404, 503])
def test_network_triage_reports_http_errors_without_a_traceback(
    tmp_path: Path, status: int
) -> None:
    _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    with _serving(_status_response(status)) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert f"HTTP {status}" in errors[0]
    assert "Traceback" not in result.stderr


def test_network_triage_reports_malformed_json_without_a_traceback(
    tmp_path: Path,
) -> None:
    _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    with _serving(_raw_response(b"not-json")) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "invalid JSON" in errors[0]
    assert "Traceback" not in result.stderr


def test_network_triage_reports_a_truncated_response_without_a_traceback(
    tmp_path: Path,
) -> None:
    _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    with _serving(_raw_response(b'{"workflows":', declared_length=4096)) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "malformed HTTP response" in errors[0]
    assert "Traceback" not in result.stderr


def test_network_triage_reads_every_workflow_list_page(tmp_path: Path) -> None:
    paths = [
        _write_workflow(tmp_path, f"lane-{index}.yml", schedule=True, name=f"Lane {index}")
        for index in range(2)
    ]
    router = _api_router(
        [
            {"total_count": 2, "workflows": [_remote_workflow(paths[0], workflow_id=7)]},
            {"total_count": 2, "workflows": [_remote_workflow(paths[1], workflow_id=8)]},
        ],
        {7: _run_record(run_id=70), 8: _run_record(run_id=80)},
    )
    with _serving(router) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url, "--json"])
        requests = list(server.requests)

    assert result.returncode == 0, result.stdout + result.stderr
    report = json.loads(result.stdout)
    assert report["summary"] == {
        "total": 2,
        "accepted": 2,
        "pending": 0,
        "failed": 0,
    }
    pages = [
        urllib.parse.parse_qs(urllib.parse.urlsplit(path).query).get("page")
        for path, _ in requests
        if urllib.parse.urlsplit(path).path.endswith("/actions/workflows")
    ]
    assert pages == [["1"], ["2"]]


def test_network_triage_fails_closed_on_an_incomplete_workflow_list(
    tmp_path: Path,
) -> None:
    path = _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    router = _api_router(
        [{"total_count": 2, "workflows": [_remote_workflow(path, workflow_id=7)]}],
        {7: _run_record()},
    )
    with _serving(router) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "returned 1 of 2 registrations" in errors[0]
    assert "Traceback" not in result.stderr


@pytest.mark.parametrize("later_total", [1, 3])
def test_network_triage_fails_closed_on_an_inconsistent_workflow_total(
    tmp_path: Path, later_total: int
) -> None:
    """A later page must not change the total and hide a shifted listing."""
    path = _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    router = _api_router(
        [
            {"total_count": 2, "workflows": [_remote_workflow(path, workflow_id=7)]},
            {"total_count": later_total, "workflows": []},
        ],
        {7: _run_record()},
    )
    with _serving(router) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert (
        f"reported {later_total} total registrations but the first page reported 2"
        in errors[0]
    )
    assert "Traceback" not in result.stderr


def test_network_triage_rejects_a_duplicate_pagination_snapshot(
    tmp_path: Path,
) -> None:
    """A repeated path must not let a shifted snapshot satisfy the total."""
    paths = [
        _write_workflow(tmp_path, f"lane-{index}.yml", schedule=True, name=f"Lane {index}")
        for index in range(2)
    ]
    router = _api_router(
        [
            {
                "total_count": 3,
                "workflows": [_remote_workflow(paths[0], workflow_id=7)],
            },
            {
                "total_count": 3,
                "workflows": [
                    _remote_workflow(paths[0], workflow_id=7),
                    _remote_workflow(paths[1], workflow_id=8),
                ],
            },
        ],
        {7: _run_record(), 8: _run_record()},
    )
    with _serving(router) as server:
        result = _run(["--workflow-root", str(tmp_path), "--api-url", server.url])

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "repeated" in errors[0] and paths[0] in errors[0]
    assert "Traceback" not in result.stderr


def test_network_triage_derives_the_repository_from_the_origin_remote(
    tmp_path: Path,
) -> None:
    path = _write_workflow(tmp_path, "nightly.yml", schedule=True, name="Nightly")
    _git(tmp_path, "init", "--quiet")
    _git(
        tmp_path,
        "remote",
        "add",
        "origin",
        "https://github.com/derived/owner.git",
    )
    router = _api_router(
        [{"total_count": 1, "workflows": [_remote_workflow(path, workflow_id=11)]}],
        {11: _run_record()},
        repo="derived/owner",
    )
    with _serving(router) as server:
        result = _run(
            ["--workflow-root", str(tmp_path), "--api-url", server.url],
            repo=None,
        )
        requests = list(server.requests)

    assert result.returncode == 0, result.stdout + result.stderr
    assert "scheduled workflow triage: derived/owner @ main" in result.stdout
    assert all(
        urllib.parse.urlsplit(path).path.startswith("/repos/derived/owner/")
        for path, _ in requests
    ), requests


def test_default_repo_resolves_https_and_scp_like_remotes(tmp_path: Path) -> None:
    module = _load_module()
    checkout = tmp_path / "checkout"
    checkout.mkdir()
    _git(checkout, "init", "--quiet")

    cases = {
        "https://github.com/first/alpha.git": "first/alpha",
        "https://github.com/second/beta": "second/beta",
        "git@github.com:third/gamma.git": "third/gamma",
        "ssh://git@github.com/fourth/delta.git": "fourth/delta",
        "git+ssh://git@github.com/fifth/epsilon.git": "fifth/epsilon",
        "ssh+git://git@github.com/sixth/zeta.git": "sixth/zeta",
        "https://user:pass@github.com/seventh/eta.git": "seventh/eta",
        "ssh://git@github.com:22/eighth/theta.git": "eighth/theta",
        "git@h:owner/repo.git": "owner/repo",
    }
    for remote, expected in cases.items():
        _git(checkout, "remote", "remove", "origin", check=False)
        _git(checkout, "remote", "add", "origin", remote)
        assert module.default_repo(checkout) == expected, remote

    _git(checkout, "remote", "remove", "origin")
    with pytest.raises(module.TriageError, match="cannot determine the repository"):
        module.default_repo(checkout)

    _git(checkout, "remote", "add", "origin", "https://github.com")
    with pytest.raises(module.TriageError, match="cannot parse the origin remote"):
        module.default_repo(checkout)


def test_resolve_token_prefers_the_documented_environment_order() -> None:
    module = _load_module()

    assert (
        module.resolve_token(
            {
                "GITHUB_PERSONAL_ACCESS_TOKEN": "personal",
                "GH_TOKEN": "gh",
                "GITHUB_TOKEN": "github",
            }
        )
        == "personal"
    )
    assert module.resolve_token({"GH_TOKEN": "gh", "GITHUB_TOKEN": "github"}) == "gh"
    assert module.resolve_token({"GITHUB_TOKEN": "github"}) == "github"


def test_resolve_token_rejects_blank_values() -> None:
    module = _load_module()

    with pytest.raises(module.TriageError, match="no GitHub token found"):
        module.resolve_token(
            {
                "GITHUB_PERSONAL_ACCESS_TOKEN": "  ",
                "GH_TOKEN": "",
                "GITHUB_TOKEN": "\t",
            }
        )


def test_default_repo_rejects_local_and_non_origin_forms(tmp_path: Path) -> None:
    module = _load_module()
    checkout = tmp_path / "checkout"
    checkout.mkdir()
    _git(checkout, "init", "--quiet")

    rejected = (
        "/local/path",
        "../relative/path",
        "file:///local/path",
        "https://github.com/owner/repo/extra",
        "https://a b/owner/repo",
        "https://github.com?attacker/owner/repo",
        "https://github.com#fragment/owner/repo",
        "http://github.com/owner/repo.git",
        "C:\\local\\path",
        "../cache/git@github.com:owner/repo",
        "../cache/https://github.com/owner/repo",
        "https://@/owner/repo",
        "ssh://git?x@github.com/owner/repo",
        "@github.com:owner/repo",
        "https://github.com:bad/owner/repo",
        "https://github.com/owner/repo?ref=main",
        "https://github.com/../repo",
        "https://github.com/owner/..",
        "https://github.com:/owner/repo",
        "ssh://git@github.com:/owner/repo",
        "C:owner/repo",
        "c:owner/repo",
        "https://github.com/owner/repo?",
        "https://github.com/owner/repo#",
        "https://github.com/owner/re\tpo",
        "https://github.com/owner/re\npo",
    )
    for remote in rejected:
        _git(checkout, "remote", "remove", "origin", check=False)
        _git(checkout, "remote", "add", "origin", remote)
        with pytest.raises(module.TriageError, match="cannot parse the origin remote") as error:
            module.default_repo(checkout)
        assert repr(remote) in str(error.value)
