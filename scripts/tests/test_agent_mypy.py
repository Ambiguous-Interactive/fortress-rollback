#!/usr/bin/env python3
"""Unit tests for the agent-mypy.py preflight wrapper.

CI enforces strict production Python type checking with the blocking
`Python Type Check (mypy, Python 3.10 floor)` job, pinned to mypy 2.3.1 plus
`tomli` and `types-PyYAML`. The wrapper mirrors that gate locally, so these
tests use injected resolvers and a fake `subprocess.run` to exercise every
branch deterministically:

- missing binary        -> FAIL CLOSED with an actionable install hint
- version mismatch      -> FAIL CLOSED naming both versions
- unreadable version    -> FAIL CLOSED
- missing mypy.ini      -> FAIL CLOSED
- matching version      -> run the CI-equivalent command and propagate findings
- OSError on invoke     -> FAIL CLOSED
- resolution order      -> `MYPY` override, repository `.venv`, then `PATH`
"""

from __future__ import annotations

import importlib.util
import re
import subprocess
from pathlib import Path

import pytest
import yaml

# Import the hook module (hyphenated filename requires importlib).
scripts_dir = Path(__file__).parent.parent
spec = importlib.util.spec_from_file_location(
    "agent_mypy",
    scripts_dir / "hooks" / "agent-mypy.py",
)
assert spec is not None and spec.loader is not None
agent_mypy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_mypy)

main = agent_mypy.main
resolve_mypy = agent_mypy.resolve_mypy
read_version = agent_mypy.read_version


class _FakeCompleted:
    def __init__(self, returncode: int, stdout: str = "", stderr: str = "") -> None:
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr


def _patch_support_versions(
    monkeypatch: pytest.MonkeyPatch, versions: dict[str, str] | None = None
) -> None:
    defaults = {
        name: version for name, version in agent_mypy.MYPY_PINNED_SUPPORT_PACKAGES
    }
    monkeypatch.setattr(
        agent_mypy,
        "read_support_versions",
        lambda *a, **k: dict(defaults) if versions is None else versions,
    )


def test_missing_mypy_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: None)

    assert main([]) == 1
    err = capsys.readouterr().err
    assert agent_mypy.MYPY_PINNED_VERSION in err
    assert "not found" in err
    assert "pip install" in err


def test_version_mismatch_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(
        agent_mypy, "resolve_mypy", lambda *a, **k: Path("/usr/bin/mypy")
    )
    monkeypatch.setattr(agent_mypy, "read_version", lambda *a, **k: "2.2.0")

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "2.2.0" in err
    assert agent_mypy.MYPY_PINNED_VERSION in err


def test_unreadable_version_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(
        agent_mypy, "resolve_mypy", lambda *a, **k: Path("/usr/bin/mypy")
    )
    monkeypatch.setattr(agent_mypy, "read_version", lambda *a, **k: None)

    assert main([]) == 1
    assert "version" in capsys.readouterr().err.lower()


def test_missing_config_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys, tmp_path: Path
) -> None:
    monkeypatch.setattr(agent_mypy, "REPO_ROOT", tmp_path)
    monkeypatch.setattr(
        agent_mypy, "resolve_mypy", lambda *a, **k: Path("/usr/bin/mypy")
    )
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "mypy.ini" in err
    assert "missing" in err.lower()


def test_support_version_mismatch_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(
        monkeypatch, {"tomli": "2.4.1", "types-PyYAML": "6.0.12.20240101"}
    )

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "types-PyYAML" in err
    assert "6.0.12.20260815" in err


def test_missing_support_package_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(monkeypatch, {"tomli": "2.4.1"})

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "types-PyYAML" in err
    assert "is not installed" in err


def test_unreadable_support_versions_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    monkeypatch.setattr(agent_mypy, "read_support_versions", lambda *a, **k: None)

    assert main([]) == 1
    assert "support-package" in capsys.readouterr().err.lower()


def test_matching_version_runs_ci_equivalent_command(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(monkeypatch)
    captured: dict[str, object] = {}

    def _capture(cmd, **kwargs):
        captured["cmd"] = list(cmd)
        captured["cwd"] = kwargs.get("cwd")
        return _FakeCompleted(0)

    monkeypatch.setattr(agent_mypy.subprocess, "run", _capture)

    assert main([]) == 0
    assert captured["cmd"] == [
        "/opt/mypy",
        "--config-file",
        "mypy.ini",
    ]
    assert captured["cwd"] == str(agent_mypy.REPO_ROOT)


def test_extra_arguments_are_appended_to_the_ci_command(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(monkeypatch)
    captured: dict[str, list[str]] = {}

    def _capture(cmd, **kwargs):
        captured["cmd"] = list(cmd)
        return _FakeCompleted(0)

    monkeypatch.setattr(agent_mypy.subprocess, "run", _capture)

    assert main(["scripts/hooks/check-toml.py"]) == 0
    assert captured["cmd"] == [
        "/opt/mypy",
        "--config-file",
        "mypy.ini",
        "scripts/hooks/check-toml.py",
    ]


def test_mypy_findings_propagate_nonzero(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(monkeypatch)
    monkeypatch.setattr(agent_mypy.subprocess, "run", lambda *a, **k: _FakeCompleted(1))

    assert main([]) == 1


def test_invoke_oserror_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: Path("/opt/mypy"))
    monkeypatch.setattr(
        agent_mypy, "read_version", lambda *a, **k: agent_mypy.MYPY_PINNED_VERSION
    )
    _patch_support_versions(monkeypatch)

    def _boom(*_a, **_k):
        raise OSError("vanished")

    monkeypatch.setattr(agent_mypy.subprocess, "run", _boom)

    assert main([]) == 1
    assert "could not invoke" in capsys.readouterr().err.lower()


def test_read_version_parses_the_compiled_release_string() -> None:
    completed = _FakeCompleted(0, "mypy 2.3.1 (compiled: yes)\n")

    assert read_version(Path("/opt/mypy"), run=lambda *a, **k: completed) == "2.3.1"


def test_read_version_returns_none_on_nonzero_exit() -> None:
    completed = _FakeCompleted(2, "mypy 2.3.1 (compiled: yes)\n")

    assert read_version(Path("/opt/mypy"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_short_output() -> None:
    completed = _FakeCompleted(0, "mypy\n")

    assert read_version(Path("/opt/mypy"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_for_a_different_tool() -> None:
    completed = _FakeCompleted(0, "ruff 0.16.5\n")

    assert read_version(Path("/opt/mypy"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_oserror() -> None:
    def _boom(*_a, **_k):
        raise OSError("vanished")

    assert read_version(Path("/opt/mypy"), run=_boom) is None


def test_interpreter_for_prefers_the_adjacent_python(tmp_path: Path) -> None:
    mypy = tmp_path / "mypy"
    mypy.write_text("", encoding="utf-8")
    interpreter = tmp_path / "python"
    interpreter.write_text("", encoding="utf-8")

    assert agent_mypy.interpreter_for(mypy) == interpreter


def test_interpreter_for_reads_the_shebang(tmp_path: Path) -> None:
    interpreter = tmp_path / "python3.10"
    interpreter.write_text("", encoding="utf-8")
    mypy = tmp_path / "mypy"
    mypy.write_text(f"#!{interpreter}\n", encoding="utf-8")

    assert agent_mypy.interpreter_for(mypy) == interpreter


def test_interpreter_for_returns_none_without_an_interpreter(tmp_path: Path) -> None:
    mypy = tmp_path / "mypy"
    mypy.write_text("not a script\n", encoding="utf-8")

    assert agent_mypy.interpreter_for(mypy) is None


def test_read_support_versions_parses_the_probe_json(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(
        agent_mypy, "interpreter_for", lambda _executable: tmp_path / "python3"
    )
    completed = _FakeCompleted(
        0,
        '{"versions": {"tomli": "2.4.1", "types-PyYAML": "6.0.12.20260815"}, '
        '"missing": []}',
    )

    versions = agent_mypy.read_support_versions(
        tmp_path / "mypy", run=lambda *a, **k: completed
    )

    assert versions == {"tomli": "2.4.1", "types-PyYAML": "6.0.12.20260815"}


def test_read_support_versions_returns_none_when_a_package_is_missing(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(
        agent_mypy, "interpreter_for", lambda _executable: tmp_path / "python3"
    )
    completed = _FakeCompleted(
        0, '{"versions": {"tomli": "2.4.1"}, "missing": ["types-PyYAML"]}'
    )

    assert (
        agent_mypy.read_support_versions(
            tmp_path / "mypy", run=lambda *a, **k: completed
        )
        is None
    )


def test_read_support_versions_returns_none_on_bad_json(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(
        agent_mypy, "interpreter_for", lambda _executable: tmp_path / "python3"
    )
    completed = _FakeCompleted(0, "not json")

    assert (
        agent_mypy.read_support_versions(
            tmp_path / "mypy", run=lambda *a, **k: completed
        )
        is None
    )


def test_read_support_versions_returns_none_on_oserror(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(
        agent_mypy, "interpreter_for", lambda _executable: tmp_path / "python3"
    )

    def _boom(*_a, **_k):
        raise OSError("vanished")

    assert agent_mypy.read_support_versions(tmp_path / "mypy", run=_boom) is None


def test_install_hint_prefers_the_repository_venv_interpreter(
    tmp_path: Path,
) -> None:
    interpreter = tmp_path / ".venv" / "bin" / "python"
    interpreter.parent.mkdir(parents=True)
    interpreter.write_text("", encoding="utf-8")

    hint = agent_mypy.install_hint(
        repo_root=tmp_path, fallback_executable=Path("/usr/bin/python3")
    )

    assert str(interpreter) in hint
    # Inside the venv no PEP 668 override is needed.
    assert "--break-system-packages" not in hint
    assert '"mypy==2.3.1"' in hint
    assert '"types-PyYAML==6.0.12.20260815"' in hint


def test_install_hint_uses_break_system_packages_without_a_venv(
    tmp_path: Path,
) -> None:
    hint = agent_mypy.install_hint(
        repo_root=tmp_path, fallback_executable=Path("/usr/bin/python3")
    )

    assert "/usr/bin/python3" in hint
    assert "--break-system-packages" in hint


def test_install_hint_names_the_binary_to_replace(tmp_path: Path) -> None:
    hint = agent_mypy.install_hint(
        Path("/opt/mypy"),
        repo_root=tmp_path,
        fallback_executable=Path("/usr/bin/python3"),
    )

    assert "replacing /opt/mypy" in hint


def test_install_hint_does_not_promise_to_replace_an_explicit_override(
    tmp_path: Path,
) -> None:
    """A MYPY override outranks an install, so the hint must say so."""
    interpreter = tmp_path / ".venv" / "bin" / "python"
    interpreter.parent.mkdir(parents=True)
    interpreter.write_text("", encoding="utf-8")
    stale = tmp_path / "mypy-stale"

    hint = agent_mypy.install_hint(
        stale,
        repo_root=tmp_path,
        fallback_executable=Path("/usr/bin/python3"),
        explicit_override=str(stale),
    )

    assert f"MYPY is set to {stale}" in hint
    assert "takes precedence" in hint
    assert "unset it" in hint
    # The install into the venv would not touch the override binary.
    assert f"replacing {stale}" not in hint


def test_resolve_mypy_prefers_env_override(tmp_path: Path) -> None:
    override = tmp_path / "mypy"
    override.write_text("", encoding="utf-8")

    resolved = resolve_mypy(
        tmp_path,
        environ={"MYPY": str(override)},
        which=lambda _name: "/usr/bin/mypy",
    )

    assert resolved == override


def test_resolve_mypy_ignores_missing_env_override(tmp_path: Path) -> None:
    resolved = resolve_mypy(
        tmp_path,
        environ={"MYPY": str(tmp_path / "absent")},
        which=lambda _name: "/usr/bin/mypy",
    )

    assert resolved is None


def test_resolve_mypy_makes_a_relative_override_absolute(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """A relative override must execute the file that was validated, not PATH."""
    binary = tmp_path / "mypy"
    binary.write_text("", encoding="utf-8")
    monkeypatch.chdir(tmp_path)

    resolved = resolve_mypy(
        tmp_path, environ={"MYPY": "./mypy"}, which=lambda _name: None
    )

    assert resolved == binary
    assert resolved.is_absolute()


def test_resolve_mypy_expands_a_home_relative_override(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    binary = tmp_path / "bin" / "mypy"
    binary.parent.mkdir(parents=True)
    binary.write_text("", encoding="utf-8")
    monkeypatch.setenv("HOME", str(tmp_path))

    resolved = resolve_mypy(
        tmp_path, environ={"MYPY": "~/bin/mypy"}, which=lambda _name: None
    )

    assert resolved == binary


def test_resolve_mypy_falls_back_to_repository_venv(tmp_path: Path) -> None:
    binary = tmp_path / ".venv" / "bin" / "mypy"
    binary.parent.mkdir(parents=True)
    binary.write_text("", encoding="utf-8")

    resolved = resolve_mypy(tmp_path, environ={}, which=lambda _name: "/usr/bin/mypy")

    assert resolved == binary


def test_resolve_mypy_uses_path_last(tmp_path: Path) -> None:
    resolved = resolve_mypy(tmp_path, environ={}, which=lambda _name: "/usr/bin/mypy")

    assert resolved == Path("/usr/bin/mypy")


def test_main_wires_the_override_value_into_the_hint(
    monkeypatch: pytest.MonkeyPatch,
    capsys,
    tmp_path: Path,
) -> None:
    """A dropped `explicit_override` argument would make the hint misleading."""
    stale = tmp_path / "mypy-stale"
    monkeypatch.setenv("MYPY", str(stale))
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: stale)
    monkeypatch.setattr(agent_mypy, "read_version", lambda *a, **k: "2.2.0")

    assert main([]) == 1
    err = capsys.readouterr().err
    assert f"MYPY is set to {stale}" in err
    assert "takes precedence" in err


def test_main_reports_a_missing_override(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setenv("MYPY", "/nonexistent/mypy")
    monkeypatch.setattr(agent_mypy, "resolve_mypy", lambda *a, **k: None)

    assert main([]) == 1
    err = capsys.readouterr().err
    assert "MYPY is set to /nonexistent/mypy" in err
    assert "was not found" in err


def test_module_imports_subprocess() -> None:
    # Guard: the wrapper must keep the subprocess import the tests patch.
    assert agent_mypy.subprocess is subprocess


def test_pinned_requirements_and_command_match_the_blocking_ci_job() -> None:
    """The local pin must not drift from the blocking CI job it mirrors."""
    workflow_path = scripts_dir.parent / ".github" / "workflows" / "ci-quality.yml"
    workflow = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
    steps = workflow["jobs"]["python-type-check"]["steps"]

    install_steps = [step for step in steps if "mypy==" in str(step.get("run", ""))]
    assert len(install_steps) == 1, "fixture drift: expected one mypy install step"
    installed = re.findall(
        r"(?<![\w.-])([A-Za-z0-9_.-]+==[A-Za-z0-9_.+-]+)",
        install_steps[0]["run"],
    )
    assert installed == list(agent_mypy.MYPY_PINNED_REQUIREMENTS)
    support_pins = dict(
        requirement.split("==", 1)
        for requirement in installed
        if not requirement.startswith("mypy==")
    )
    assert dict(agent_mypy.MYPY_PINNED_SUPPORT_PACKAGES) == support_pins

    check_steps = [
        step for step in steps if "mypy --config-file" in str(step.get("run", ""))
    ]
    assert len(check_steps) == 1, "fixture drift: expected one mypy check step"
    assert check_steps[0]["run"].strip() == " ".join(
        ("mypy", *agent_mypy.MYPY_COMMAND_ARGS)
    )
