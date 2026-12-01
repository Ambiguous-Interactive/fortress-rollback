#!/usr/bin/env python3
"""Unit tests for the agent-ruff.py preflight wrapper.

CI enforces Python correctness and security linting with the blocking
`Python Static Analysis (Ruff)` job, pinned to Ruff 0.16.5. The wrapper mirrors
that gate locally, so these tests use injected resolvers and a fake
`subprocess.run` to exercise every branch deterministically:

- missing binary        -> FAIL CLOSED with an actionable install hint
- version mismatch      -> FAIL CLOSED naming both versions
- unreadable version    -> FAIL CLOSED
- matching version      -> run the CI-equivalent command and propagate findings
- OSError on invoke     -> FAIL CLOSED
- resolution order      -> `RUFF` override, repository `.venv`, then `PATH`
"""

from __future__ import annotations

import importlib.util
import subprocess
from pathlib import Path

import pytest
import yaml

# Import the hook module (hyphenated filename requires importlib).
scripts_dir = Path(__file__).parent.parent
spec = importlib.util.spec_from_file_location(
    "agent_ruff",
    scripts_dir / "hooks" / "agent-ruff.py",
)
assert spec is not None and spec.loader is not None
agent_ruff = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_ruff)

main = agent_ruff.main
resolve_ruff = agent_ruff.resolve_ruff
read_version = agent_ruff.read_version


class _FakeCompleted:
    def __init__(self, returncode: int, stdout: str = "", stderr: str = "") -> None:
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr


def test_missing_ruff_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: None)

    assert main([]) == 1
    err = capsys.readouterr().err
    assert agent_ruff.RUFF_PINNED_VERSION in err
    assert "not found" in err
    assert "pip install" in err


def test_version_mismatch_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(
        agent_ruff, "resolve_ruff", lambda *a, **k: Path("/usr/bin/ruff")
    )
    monkeypatch.setattr(agent_ruff, "read_version", lambda *a, **k: "0.16.2")

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "0.16.2" in err
    assert agent_ruff.RUFF_PINNED_VERSION in err


def test_unreadable_version_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(
        agent_ruff, "resolve_ruff", lambda *a, **k: Path("/usr/bin/ruff")
    )
    monkeypatch.setattr(agent_ruff, "read_version", lambda *a, **k: None)

    assert main([]) == 1
    assert "version" in capsys.readouterr().err.lower()


def test_matching_version_runs_ci_equivalent_command(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: Path("/opt/ruff"))
    monkeypatch.setattr(
        agent_ruff, "read_version", lambda *a, **k: agent_ruff.RUFF_PINNED_VERSION
    )
    captured: dict[str, list[str]] = {}

    def _capture(cmd, *_a, **_k):
        captured["cmd"] = list(cmd)
        return _FakeCompleted(0)

    monkeypatch.setattr(agent_ruff.subprocess, "run", _capture)

    assert main([]) == 0
    assert captured["cmd"] == [
        "/opt/ruff",
        "check",
        "--output-format=concise",
        "scripts",
        ".github",
    ]


def test_ruff_findings_propagate_nonzero(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: Path("/opt/ruff"))
    monkeypatch.setattr(
        agent_ruff, "read_version", lambda *a, **k: agent_ruff.RUFF_PINNED_VERSION
    )
    monkeypatch.setattr(agent_ruff.subprocess, "run", lambda *a, **k: _FakeCompleted(1))

    assert main([]) == 1


def test_invoke_oserror_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: Path("/opt/ruff"))
    monkeypatch.setattr(
        agent_ruff, "read_version", lambda *a, **k: agent_ruff.RUFF_PINNED_VERSION
    )

    def _boom(*_a, **_k):
        raise OSError("vanished")

    monkeypatch.setattr(agent_ruff.subprocess, "run", _boom)

    assert main([]) == 1
    assert "could not invoke" in capsys.readouterr().err.lower()


def test_extra_arguments_replace_default_targets(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: Path("/opt/ruff"))
    monkeypatch.setattr(
        agent_ruff, "read_version", lambda *a, **k: agent_ruff.RUFF_PINNED_VERSION
    )
    captured: dict[str, list[str]] = {}

    def _capture(cmd, *_a, **_k):
        captured["cmd"] = list(cmd)
        return _FakeCompleted(0)

    monkeypatch.setattr(agent_ruff.subprocess, "run", _capture)

    assert main(["scripts/tests"]) == 0
    # Replacement, not append: the CI targets must not also be linted.
    assert captured["cmd"] == [
        "/opt/ruff",
        "check",
        "--output-format=concise",
        "scripts/tests",
    ]


def test_read_version_parses_the_release_string() -> None:
    completed = _FakeCompleted(0, "ruff 0.16.5\n")

    assert read_version(Path("/opt/ruff"), run=lambda *a, **k: completed) == "0.16.5"


def test_read_version_returns_none_on_nonzero_exit() -> None:
    completed = _FakeCompleted(2, "ruff 0.16.5\n")

    assert read_version(Path("/opt/ruff"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_short_output() -> None:
    completed = _FakeCompleted(0, "ruff\n")

    assert read_version(Path("/opt/ruff"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_oserror() -> None:
    def _boom(*_a, **_k):
        raise OSError("vanished")

    assert read_version(Path("/opt/ruff"), run=_boom) is None


def test_install_hint_prefers_the_repository_venv_interpreter(
    tmp_path: Path,
) -> None:
    interpreter = tmp_path / ".venv" / "bin" / "python"
    interpreter.parent.mkdir(parents=True)
    interpreter.write_text("", encoding="utf-8")

    hint = agent_ruff.install_hint(
        repo_root=tmp_path, fallback_executable=Path("/usr/bin/python3")
    )

    assert str(interpreter) in hint
    # Inside the venv no PEP 668 override is needed.
    assert "--break-system-packages" not in hint


def test_install_hint_uses_break_system_packages_without_a_venv(
    tmp_path: Path,
) -> None:
    hint = agent_ruff.install_hint(
        repo_root=tmp_path, fallback_executable=Path("/usr/bin/python3")
    )

    assert "/usr/bin/python3" in hint
    assert "--break-system-packages" in hint


def test_install_hint_names_the_binary_to_replace(tmp_path: Path) -> None:
    hint = agent_ruff.install_hint(
        Path("/opt/ruff"),
        repo_root=tmp_path,
        fallback_executable=Path("/usr/bin/python3"),
    )

    assert "replacing /opt/ruff" in hint


def test_install_hint_does_not_promise_to_replace_an_explicit_override(
    tmp_path: Path,
) -> None:
    """A RUFF override outranks an install, so the hint must say so."""
    interpreter = tmp_path / ".venv" / "bin" / "python"
    interpreter.parent.mkdir(parents=True)
    interpreter.write_text("", encoding="utf-8")
    stale = tmp_path / "ruff-stale"

    hint = agent_ruff.install_hint(
        stale,
        repo_root=tmp_path,
        fallback_executable=Path("/usr/bin/python3"),
        explicit_override=str(stale),
    )

    assert f"RUFF is set to {stale}" in hint
    assert "takes precedence" in hint
    assert "unset it" in hint
    # The install into the venv would not touch the override binary.
    assert f"replacing {stale}" not in hint


def test_resolve_ruff_prefers_env_override(tmp_path: Path) -> None:
    override = tmp_path / "ruff"
    override.write_text("", encoding="utf-8")

    resolved = resolve_ruff(
        tmp_path,
        environ={"RUFF": str(override)},
        which=lambda _name: "/usr/bin/ruff",
    )

    assert resolved == override


def test_resolve_ruff_ignores_missing_env_override(tmp_path: Path) -> None:
    resolved = resolve_ruff(
        tmp_path,
        environ={"RUFF": str(tmp_path / "absent")},
        which=lambda _name: "/usr/bin/ruff",
    )

    assert resolved is None


def test_resolve_ruff_makes_a_relative_override_absolute(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """A relative override must execute the file that was validated, not PATH."""
    binary = tmp_path / "ruff"
    binary.write_text("", encoding="utf-8")
    monkeypatch.chdir(tmp_path)

    resolved = resolve_ruff(
        tmp_path, environ={"RUFF": "./ruff"}, which=lambda _name: None
    )

    assert resolved == binary
    assert resolved.is_absolute()


def test_resolve_ruff_expands_a_home_relative_override(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    binary = tmp_path / "bin" / "ruff"
    binary.parent.mkdir(parents=True)
    binary.write_text("", encoding="utf-8")
    monkeypatch.setenv("HOME", str(tmp_path))

    resolved = resolve_ruff(
        tmp_path, environ={"RUFF": "~/bin/ruff"}, which=lambda _name: None
    )

    assert resolved == binary


def test_resolve_ruff_falls_back_to_repository_venv(tmp_path: Path) -> None:
    binary = tmp_path / ".venv" / "bin" / "ruff"
    binary.parent.mkdir(parents=True)
    binary.write_text("", encoding="utf-8")

    resolved = resolve_ruff(tmp_path, environ={}, which=lambda _name: "/usr/bin/ruff")

    assert resolved == binary


def test_resolve_ruff_uses_path_last(tmp_path: Path) -> None:
    resolved = resolve_ruff(tmp_path, environ={}, which=lambda _name: "/usr/bin/ruff")

    assert resolved == Path("/usr/bin/ruff")


def test_install_hint_override_without_a_venv_uses_a_runnable_interpreter(
    tmp_path: Path,
) -> None:
    """The override remedy must not name a venv interpreter that does not exist."""
    hint = agent_ruff.install_hint(
        tmp_path / "ruff-stale",
        repo_root=tmp_path,
        fallback_executable=Path("/usr/bin/python3"),
        explicit_override=str(tmp_path / "ruff-stale"),
    )

    assert "/usr/bin/python3" in hint
    assert "--break-system-packages" in hint
    assert str(tmp_path / ".venv" / "bin" / "python") not in hint


def test_main_wires_the_override_value_into_the_hint(
    monkeypatch: pytest.MonkeyPatch,
    capsys,
    tmp_path: Path,
) -> None:
    """A dropped `explicit_override` argument would make the hint misleading."""
    stale = tmp_path / "ruff-stale"
    monkeypatch.setenv("RUFF", str(stale))
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: stale)
    monkeypatch.setattr(agent_ruff, "read_version", lambda *a, **k: "0.16.4")

    assert main([]) == 1
    err = capsys.readouterr().err
    assert f"RUFF is set to {stale}" in err
    assert "takes precedence" in err


def test_main_reports_a_missing_override(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setenv("RUFF", "/nonexistent/ruff")
    monkeypatch.setattr(agent_ruff, "resolve_ruff", lambda *a, **k: None)

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "RUFF is set to /nonexistent/ruff" in err
    assert "was not found" in err


def test_module_imports_subprocess() -> None:
    # Guard: the wrapper must keep the subprocess import the tests patch.
    assert agent_ruff.subprocess is subprocess


def test_pinned_version_and_targets_match_the_blocking_ci_job() -> None:
    """The local pin must not drift from the blocking CI job it mirrors."""
    workflow_path = scripts_dir.parent / ".github" / "workflows" / "ci-quality.yml"
    workflow = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
    steps = workflow["jobs"]["python-static-analysis"]["steps"]
    ruff_steps = [
        step
        for step in steps
        if str(step.get("uses", "")).startswith("astral-sh/ruff-action")
    ]

    assert len(ruff_steps) == 1, "fixture drift: expected one ruff-action step"
    ruff_with = ruff_steps[0]["with"]
    assert ruff_with["version"] == agent_ruff.RUFF_PINNED_VERSION
    assert ruff_with["src"].split() == list(agent_ruff.RUFF_TARGETS)
    assert ruff_with["args"].startswith("check")
