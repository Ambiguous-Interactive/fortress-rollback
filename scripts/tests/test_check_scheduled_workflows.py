#!/usr/bin/env python3
"""Regression tests for the scheduled-lane session triage helper (issue #714)."""

from __future__ import annotations

import importlib.util
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "ci" / "check-scheduled-workflows.py"

TOKEN_VARIABLES = ("GITHUB_TOKEN", "GH_TOKEN", "GITHUB_PERSONAL_ACCESS_TOKEN")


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
        if isinstance(triggers, dict) and "schedule" in triggers:
            expected.append(path.relative_to(REPO_ROOT).as_posix())

    assert expected, "the repository must have at least one scheduled workflow"
    result = _run(["--workflow-root", str(REPO_ROOT), "--list-workflows", "--json"])

    assert result.returncode == 0, result.stdout + result.stderr
    listed = [entry["path"] for entry in json.loads(result.stdout)["workflows"]]
    assert listed == expected
    assert ".github/workflows/ci-pr.yml" not in listed


def test_list_workflows_ignores_workflows_without_a_schedule_trigger(
    tmp_path: Path,
) -> None:
    _write_workflow(tmp_path, "scheduled.yml", schedule=True, name="Scheduled")
    _write_workflow(tmp_path, "push-only.yml", schedule=False, name="Push only")

    result = _run(["--workflow-root", str(tmp_path), "--list-workflows", "--json"])

    assert result.returncode == 0, result.stdout + result.stderr
    assert [entry["path"] for entry in json.loads(result.stdout)["workflows"]] == [
        ".github/workflows/scheduled.yml"
    ]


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
    conclusions = ["failure", "cancelled", "timed_out", "startup_failure", "stale"]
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


def test_a_workflow_without_a_schedule_trigger_is_not_triaged(tmp_path: Path) -> None:
    path = _write_workflow(tmp_path, "push-only.yml", schedule=False, name="Push only")
    fixture = _write_fixture(
        tmp_path,
        [_remote_workflow(path)],
        {path: _run_record(conclusion="failure")},
    )

    result = _run(["--workflow-root", str(tmp_path), "--fixture", str(fixture)])

    assert result.returncode == 0, result.stdout + result.stderr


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
    assert "GITHUB_TOKEN" in result.stderr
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
    for allowed in (
        "http://127.0.0.1:8080",
        "http://localhost:8080",
        "http://[::1]:8080",
    ):
        assert module.validate_api_url(allowed) == allowed
    for rejected in ("http://api.github.com", "file:///etc/passwd", "https://"):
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
