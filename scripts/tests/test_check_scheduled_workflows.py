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
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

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


def _json_response(payload: object):
    body = json.dumps(payload).encode("utf-8")

    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(200)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(body)))
        handler.end_headers()
        handler.wfile.write(body)

    return respond


def _status_response(status: int, location: str | None = None):
    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(status)
        if location is not None:
            handler.send_header("Location", location)
        handler.send_header("Content-Length", "0")
        handler.end_headers()

    return respond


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
        f"name: {name}\n{triggers}\njobs:\n  noop:\n    runs-on: ubuntu-latest\n",
        encoding="utf-8",
    )
    return f".github/workflows/{filename}"


def _run(
    args: list[str],
    *,
    credential: str | None = "test-credential",
) -> subprocess.CompletedProcess[str]:
    """Run the helper with the network credentials removed from the environment."""
    env = dict(os.environ)
    for variable in TOKEN_VARIABLES:
        env.pop(variable, None)
    if credential is not None:
        env["GITHUB_TOKEN"] = credential
    return subprocess.run(
        [sys.executable, str(SCRIPT), "--repo", "example/owner", *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env=env,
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
    spec = importlib.util.spec_from_file_location("check_scheduled_workflows", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)

    assert module.validate_api_url("https://api.github.com/") == "https://api.github.com"
    for allowed in ("http://127.0.0.1:8080", "http://localhost:8080", "http://[::1]:8080"):
        assert module.validate_api_url(allowed) == allowed
    for rejected in ("http://api.github.com", "http://[::1", "file:///etc/passwd", "https://"):
        with pytest.raises(module.TriageError):
            module.validate_api_url(rejected)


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
