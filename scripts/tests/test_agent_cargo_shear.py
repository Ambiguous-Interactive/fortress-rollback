#!/usr/bin/env python3
"""Unit tests for the agent-cargo-shear.py preflight wrapper.

CI enforces unused-dependency detection with the blocking `Unused Dependencies
(cargo-shear)` job, pinned to cargo-shear 1.13.3. The wrapper mirrors that gate
locally, so these tests use injected resolvers and a fake `subprocess.run` to
exercise every branch deterministically:

- missing binary        -> FAIL CLOSED with an actionable install hint
- version mismatch      -> FAIL CLOSED naming both versions
- `Version: dev` marker -> accepted (the published 1.13.3 asset reports it)
- unreadable version    -> FAIL CLOSED
- discovery failure     -> FAIL CLOSED
- matching version      -> run every discovered workspace and propagate findings
- OSError on invoke     -> FAIL CLOSED
- resolution order      -> `CARGO_SHEAR` override, then `PATH`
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
    "agent_cargo_shear",
    scripts_dir / "hooks" / "agent-cargo-shear.py",
)
assert spec is not None and spec.loader is not None
agent_cargo_shear = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_cargo_shear)

main = agent_cargo_shear.main
resolve_cargo_shear = agent_cargo_shear.resolve_cargo_shear
read_version = agent_cargo_shear.read_version
list_workspace_roots = agent_cargo_shear.list_workspace_roots


class _FakeCompleted:
    def __init__(self, returncode: int, stdout: str = "", stderr: str = "") -> None:
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr


def _patch_happy_path(monkeypatch: pytest.MonkeyPatch, roots=None) -> None:
    monkeypatch.setattr(
        agent_cargo_shear,
        "resolve_cargo_shear",
        lambda *a, **k: Path("/opt/cargo-shear"),
    )
    monkeypatch.setattr(
        agent_cargo_shear,
        "read_version",
        lambda *a, **k: agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION,
    )
    monkeypatch.setattr(
        agent_cargo_shear,
        "list_workspace_roots",
        lambda *a, **k: ["."] if roots is None else roots,
    )


def test_missing_cargo_shear_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(agent_cargo_shear, "resolve_cargo_shear", lambda *a, **k: None)

    assert main() == 1
    err = capsys.readouterr().err
    assert agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION in err
    assert "not found" in err
    assert "cargo install" in err


def test_version_mismatch_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    monkeypatch.setattr(
        agent_cargo_shear,
        "resolve_cargo_shear",
        lambda *a, **k: Path("/usr/bin/cargo-shear"),
    )
    monkeypatch.setattr(agent_cargo_shear, "read_version", lambda *a, **k: "1.14.0")

    assert main() == 1
    err = capsys.readouterr().err
    assert "1.14.0" in err
    assert agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION in err


def test_unreadable_version_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    monkeypatch.setattr(
        agent_cargo_shear,
        "resolve_cargo_shear",
        lambda *a, **k: Path("/usr/bin/cargo-shear"),
    )
    monkeypatch.setattr(agent_cargo_shear, "read_version", lambda *a, **k: None)

    assert main() == 1
    assert "version" in capsys.readouterr().err.lower()


def test_published_dev_marker_with_the_pinned_digest_is_accepted(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The v1.13.3 asset reports `Version: dev`; its digest identifies it."""
    _patch_happy_path(monkeypatch)
    monkeypatch.setattr(
        agent_cargo_shear,
        "read_version",
        lambda *a, **k: agent_cargo_shear.CARGO_SHEAR_DEV_VERSION,
    )
    monkeypatch.setattr(
        agent_cargo_shear,
        "sha256_file",
        lambda *a, **k: agent_cargo_shear.CARGO_SHEAR_PINNED_BINARY_SHA256,
    )
    monkeypatch.setattr(
        agent_cargo_shear.subprocess, "run", lambda *a, **k: _FakeCompleted(0)
    )

    assert main() == 0


def test_unidentified_dev_binary_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    _patch_happy_path(monkeypatch)
    monkeypatch.setattr(
        agent_cargo_shear,
        "read_version",
        lambda *a, **k: agent_cargo_shear.CARGO_SHEAR_DEV_VERSION,
    )
    monkeypatch.setattr(agent_cargo_shear, "sha256_file", lambda *a, **k: "0" * 64)
    monkeypatch.delenv(agent_cargo_shear.CARGO_SHEAR_UNVERIFIED_ENV, raising=False)

    assert main() == 1
    err = capsys.readouterr().err
    assert "placeholder" in err
    assert agent_cargo_shear.CARGO_SHEAR_PINNED_BINARY_SHA256 in err


def test_unverified_override_trusts_a_local_dev_build(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    _patch_happy_path(monkeypatch)
    monkeypatch.setattr(
        agent_cargo_shear,
        "read_version",
        lambda *a, **k: agent_cargo_shear.CARGO_SHEAR_DEV_VERSION,
    )
    monkeypatch.setattr(agent_cargo_shear, "sha256_file", lambda *a, **k: "0" * 64)
    monkeypatch.setenv(agent_cargo_shear.CARGO_SHEAR_UNVERIFIED_ENV, "1")
    monkeypatch.setattr(
        agent_cargo_shear.subprocess, "run", lambda *a, **k: _FakeCompleted(0)
    )

    assert main() == 0
    assert "warn" in capsys.readouterr().err.lower()


def test_discovery_failure_fails_closed(
    monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    _patch_happy_path(monkeypatch)
    monkeypatch.setattr(agent_cargo_shear, "list_workspace_roots", lambda *a, **k: None)

    assert main() == 1
    err = capsys.readouterr().err
    assert "discover" in err.lower()
    assert "workspace" in err.lower()


def test_matching_version_runs_every_workspace(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _patch_happy_path(monkeypatch, roots=[".", "fuzz", "tests/godot-emscripten"])
    captured: list[list[str]] = []

    def _capture(cmd, **kwargs):
        captured.append(list(cmd))
        assert kwargs.get("cwd") == str(agent_cargo_shear.REPO_ROOT)
        return _FakeCompleted(0)

    monkeypatch.setattr(agent_cargo_shear.subprocess, "run", _capture)

    assert main() == 0
    expected_flags = list(agent_cargo_shear.CARGO_SHEAR_COMMAND_FLAGS)
    assert captured == [
        ["/opt/cargo-shear", *expected_flags, "."],
        ["/opt/cargo-shear", *expected_flags, "fuzz"],
        ["/opt/cargo-shear", *expected_flags, "tests/godot-emscripten"],
    ]


def test_findings_propagate_and_stop_at_the_first_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _patch_happy_path(monkeypatch, roots=[".", "fuzz"])
    captured: list[list[str]] = []

    def _capture(cmd, **_kwargs):
        captured.append(list(cmd))
        return _FakeCompleted(1 if cmd[-1] == "." else 0)

    monkeypatch.setattr(agent_cargo_shear.subprocess, "run", _capture)

    assert main() == 1
    # The failing workspace is first, so the later workspace must not run.
    assert [cmd[-1] for cmd in captured] == ["."]


def test_invoke_oserror_fails_closed(monkeypatch: pytest.MonkeyPatch, capsys) -> None:
    _patch_happy_path(monkeypatch)

    def _boom(*_a, **_k):
        raise OSError("vanished")

    monkeypatch.setattr(agent_cargo_shear.subprocess, "run", _boom)

    assert main() == 1
    assert "could not invoke" in capsys.readouterr().err.lower()


def test_read_version_parses_the_published_dev_marker() -> None:
    completed = _FakeCompleted(0, "Version: dev\n")

    assert (
        read_version(Path("/opt/cargo-shear"), run=lambda *a, **k: completed) == "dev"
    )


def test_read_version_parses_a_release_version() -> None:
    completed = _FakeCompleted(0, "Version: 1.13.3\n")

    assert (
        read_version(Path("/opt/cargo-shear"), run=lambda *a, **k: completed)
        == "1.13.3"
    )


def test_read_version_parses_the_cargo_subcommand_form() -> None:
    completed = _FakeCompleted(0, "cargo-shear 1.13.3\n")

    assert (
        read_version(Path("/opt/cargo-shear"), run=lambda *a, **k: completed)
        == "1.13.3"
    )


def test_read_version_returns_none_on_unknown_output() -> None:
    completed = _FakeCompleted(0, "something else\n")

    assert read_version(Path("/opt/cargo-shear"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_nonzero_exit() -> None:
    completed = _FakeCompleted(2, "Version: dev\n")

    assert read_version(Path("/opt/cargo-shear"), run=lambda *a, **k: completed) is None


def test_read_version_returns_none_on_oserror() -> None:
    def _boom(*_a, **_k):
        raise OSError("vanished")

    assert read_version(Path("/opt/cargo-shear"), run=_boom) is None


def test_version_is_pinned_accepts_only_the_exact_release() -> None:
    assert agent_cargo_shear.version_is_pinned(
        agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION
    )
    assert not agent_cargo_shear.version_is_pinned(
        agent_cargo_shear.CARGO_SHEAR_DEV_VERSION
    )
    assert not agent_cargo_shear.version_is_pinned("1.14.0")


def test_install_hint_names_the_pinned_release(tmp_path: Path) -> None:
    hint = agent_cargo_shear.install_hint()

    assert "cargo install cargo-shear" in hint
    assert agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION in hint
    assert "--locked" in hint


def test_install_hint_does_not_promise_to_replace_an_explicit_override() -> None:
    stale = Path("/opt/cargo-shear-stale")

    hint = agent_cargo_shear.install_hint(stale, explicit_override=str(stale))

    assert f"CARGO_SHEAR is set to {stale}" in hint
    assert "takes precedence" in hint
    assert f"replacing {stale}" not in hint


def test_resolve_cargo_shear_prefers_env_override(tmp_path: Path) -> None:
    override = tmp_path / "cargo-shear"
    override.write_text("", encoding="utf-8")

    resolved = resolve_cargo_shear(
        environ={"CARGO_SHEAR": str(override)},
        which=lambda _name: "/usr/bin/cargo-shear",
    )

    assert resolved == override


def test_resolve_cargo_shear_ignores_missing_env_override(tmp_path: Path) -> None:
    resolved = resolve_cargo_shear(
        environ={"CARGO_SHEAR": str(tmp_path / "absent")},
        which=lambda _name: "/usr/bin/cargo-shear",
    )

    assert resolved is None


def test_resolve_cargo_shear_uses_path(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    binary = tmp_path / "cargo-shear"
    binary.write_text("", encoding="utf-8")
    monkeypatch.chdir(tmp_path)

    resolved = resolve_cargo_shear(
        environ={"CARGO_SHEAR": "./cargo-shear"}, which=lambda _name: None
    )

    assert resolved == binary
    assert resolved.is_absolute()


def test_resolve_cargo_shear_anchors_the_path_result(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    binary = tmp_path / "tools" / "cargo-shear"
    binary.parent.mkdir()
    binary.write_text("", encoding="utf-8")
    monkeypatch.chdir(tmp_path)

    assert (
        resolve_cargo_shear(environ={}, which=lambda _name: "tools/cargo-shear")
        == binary
    )
    assert resolve_cargo_shear(
        environ={}, which=lambda _name: "/usr/local/bin/cargo-shear"
    ) == Path("/usr/local/bin/cargo-shear")


def test_list_workspace_roots_parses_workspace_lines(tmp_path: Path) -> None:
    completed = _FakeCompleted(
        0,
        "workspace_root=.\nworkspace_manifest=Cargo.toml\n"
        "workspace_root=fuzz\nworkspace_manifest=fuzz/Cargo.toml\n",
    )
    captured: dict[str, object] = {}

    def _run(cmd, **kwargs):
        captured["cmd"] = list(cmd)
        captured["cwd"] = kwargs.get("cwd")
        return completed

    roots = list_workspace_roots(
        tmp_path, python_executable="/usr/bin/python3", run=_run
    )

    assert roots == [".", "fuzz"]
    assert captured["cmd"] == [
        "/usr/bin/python3",
        "scripts/release/workspace_locks.py",
        "list",
    ]
    assert captured["cwd"] == str(tmp_path)


def test_list_workspace_roots_fails_on_nonzero_exit(tmp_path: Path) -> None:
    completed = _FakeCompleted(1, stderr="boom")

    roots = list_workspace_roots(
        tmp_path, python_executable="/usr/bin/python3", run=lambda *a, **k: completed
    )

    assert roots is None


def test_list_workspace_roots_fails_on_empty_output(tmp_path: Path) -> None:
    completed = _FakeCompleted(0, "workspace_manifest=Cargo.toml\n")

    roots = list_workspace_roots(
        tmp_path, python_executable="/usr/bin/python3", run=lambda *a, **k: completed
    )

    assert roots is None


def test_list_workspace_roots_fails_on_oserror(tmp_path: Path) -> None:
    def _boom(*_a, **_k):
        raise OSError("vanished")

    roots = list_workspace_roots(
        tmp_path, python_executable="/usr/bin/python3", run=_boom
    )

    assert roots is None


def test_module_imports_subprocess() -> None:
    # Guard: the wrapper must keep the subprocess import the tests patch.
    assert agent_cargo_shear.subprocess is subprocess


def test_pinned_version_and_command_match_the_blocking_ci_job() -> None:
    """The local pin must not drift from the blocking CI job it mirrors."""
    workflow_path = scripts_dir.parent / ".github" / "workflows" / "ci-quality.yml"
    workflow = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
    steps = workflow["jobs"]["unused-deps-fast"]["steps"]

    install_steps = [
        step for step in steps if "cargo_shear_version=" in str(step.get("run", ""))
    ]
    assert len(install_steps) == 1, "fixture drift: expected one install step"
    install_run = install_steps[0]["run"]
    assert f'cargo_shear_version="{agent_cargo_shear.CARGO_SHEAR_PINNED_VERSION}"' in (
        install_run
    )
    assert agent_cargo_shear.CARGO_SHEAR_PINNED_SHA256 in install_run

    check_steps = [
        step
        for step in steps
        if "cargo shear --locked --deny-warnings" in str(step.get("run", ""))
    ]
    assert len(check_steps) == 1, "fixture drift: expected one cargo shear step"
    check_run = check_steps[0]["run"]
    assert agent_cargo_shear.WORKSPACE_LIST_SCRIPT in check_run
    assert len(agent_cargo_shear.CARGO_SHEAR_PINNED_BINARY_SHA256) == 64
    assert "workspace_locks.py list" in check_run
    for flag in agent_cargo_shear.CARGO_SHEAR_COMMAND_FLAGS:
        assert flag in check_run
