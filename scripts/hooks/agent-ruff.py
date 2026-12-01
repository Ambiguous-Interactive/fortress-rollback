#!/usr/bin/env python3
"""Run the blocking CI Ruff gate from agent-preflight.

CI enforces Python correctness and security linting with the
`Python Static Analysis (Ruff)` job in `.github/workflows/ci-quality.yml`,
pinned to Ruff 0.16.5 and invoked as `ruff check --output-format=github
scripts .github`. That job is blocking, but `agent-preflight.py` did not invoke
Ruff, so a Python-only change could pass
`agent-preflight.py --full --auto-fix` and still fail CI before a reviewer saw
it (#683).

This wrapper closes that gap:

- resolution order: the `RUFF` override, the repository `.venv`, then `PATH`;
- the resolved Ruff must report the CI-pinned version;
- findings stream through as `path:line: rule-id`, exit non-zero (blocking).

Unlike the advisory `typos` wrapper, a missing or mismatched Ruff FAILS CLOSED.
The purpose of this check is to reproduce a blocking CI gate; a silent skip
would restore exactly the lost-round failure mode it exists to prevent.

Cross-platform: Linux, macOS, Windows.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

# Injected seams keep the resolution and version branches unit-testable without
# a real Ruff install. ``Runner`` matches the slice of subprocess.run used here.
Which = Callable[[str], str | None]
Runner = Callable[..., subprocess.CompletedProcess[str]]

# Single source of truth for the local/CI parity check. Keep in sync with the
# `version:` input of `astral-sh/ruff-action` in ci-quality.yml; the workflow
# contract test pins both values.
RUFF_PINNED_VERSION = "0.16.5"

# The exact trees the blocking CI job lints.
RUFF_TARGETS = ("scripts", ".github")

REPO_ROOT = Path(__file__).resolve().parents[2]


def venv_python(repo_root: Path = REPO_ROOT) -> Path:
    """Return the platform-specific Python inside the repository virtualenv."""
    if os.name == "nt":
        return repo_root / ".venv" / "Scripts" / "python.exe"
    return repo_root / ".venv" / "bin" / "python"


def install_hint(
    executable: Path | None = None,
    repo_root: Path = REPO_ROOT,
    fallback_executable: Path | None = None,
    explicit_override: str | None = None,
) -> str:
    """Return a runnable install command for the environment that owns Ruff.

    A bare `pip install` is not runnable in this project: the devcontainer's
    system Python is PEP 668 externally managed, so the documented remedy needs
    `--break-system-packages` (the same form the preflight's pytest hint uses),
    and when a stale `.venv` binary shadowed the install the remedy must target
    the interpreter that owns that binary instead of system Python.

    An explicit `RUFF` override outranks every installed binary, so installing
    elsewhere cannot fix a stale override: the hint has to say that instead of
    promising a replacement it will not perform.
    """
    fallback = (
        Path(sys.executable) if fallback_executable is None else fallback_executable
    )
    venv_interpreter = venv_python(repo_root)
    if explicit_override:
        found = (
            f" (found {executable})" if executable is not None else " and was not found"
        )
        if venv_interpreter.is_file():
            interpreter, flags = venv_interpreter, ""
        else:
            interpreter, flags = fallback, "--break-system-packages "
        return (
            f"RUFF is set to {explicit_override}, which takes precedence over "
            f"every other install{found}. Point RUFF at a matching "
            f"{RUFF_PINNED_VERSION} binary, or unset it and install the pinned "
            f'release with "{interpreter}" -m pip install {flags}'
            f'"ruff=={RUFF_PINNED_VERSION}". CI runs this gate as blocking, so '
            "it cannot be skipped."
        )
    replace = f", replacing {executable}" if executable is not None else ""
    if venv_interpreter.is_file():
        return (
            f'Install the pinned release with "{venv_interpreter}" -m pip install '
            f'"ruff=={RUFF_PINNED_VERSION}"{replace}, or point RUFF at a matching '
            "binary. CI runs this gate as blocking, so it cannot be skipped."
        )
    return (
        f'Install the pinned release with "{fallback}" -m pip install '
        f'--break-system-packages "ruff=={RUFF_PINNED_VERSION}"{replace}, or point '
        "RUFF at a matching binary. CI runs this gate as blocking, so it cannot "
        "be skipped."
    )


def repository_ruff(repo_root: Path = REPO_ROOT) -> Path | None:
    """Return the Ruff binary inside the repository virtualenv, if present."""
    candidates = (
        repo_root / ".venv" / "Scripts" / "ruff.exe",
        repo_root / ".venv" / "Scripts" / "ruff",
        repo_root / ".venv" / "bin" / "ruff",
    )
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def resolve_ruff(
    repo_root: Path = REPO_ROOT,
    environ: Mapping[str, str] | None = None,
    which: Which | None = None,
) -> Path | None:
    """Resolve the Ruff binary: explicit override, repository venv, then PATH."""
    environment = os.environ if environ is None else environ
    finder = shutil.which if which is None else which
    override = environment.get("RUFF")
    if override:
        # `Path()` would drop a leading `./`, and the version probe plus the
        # lint run would then resolve `ruff` through PATH instead of executing
        # the file that was validated. Anchor the override to an absolute path
        # and expand `~` so a home-relative override works when quoted.
        candidate = Path(os.path.abspath(os.path.expanduser(override)))
        # An explicit override that does not exist must not silently fall
        # through to a different binary; report it as unavailable instead.
        return candidate if candidate.is_file() else None
    venv_binary = repository_ruff(repo_root)
    if venv_binary is not None:
        return venv_binary
    discovered = finder("ruff")
    return Path(discovered) if discovered else None


def read_version(executable: Path, run: Runner | None = None) -> str | None:
    """Return the `ruff --version` release string, or None when unreadable."""
    runner = subprocess.run if run is None else run
    try:
        completed = runner(
            [str(executable), "--version"],
            capture_output=True,
            text=True,
            check=False,
        )  # noqa: S603 - resolved absolute binary, no shell
    except (OSError, subprocess.SubprocessError):
        return None
    if completed.returncode != 0:
        return None
    parts = (completed.stdout or "").strip().split()
    if len(parts) < 2:
        return None
    return parts[1]


def main(argv: list[str] | None = None) -> int:
    """Run the CI-equivalent Ruff check; return its exit code."""
    targets = list(sys.argv[1:] if argv is None else argv) or list(RUFF_TARGETS)
    override_value = os.environ.get("RUFF")
    executable = resolve_ruff()
    if executable is None:
        print(
            f"[fail] Ruff {RUFF_PINNED_VERSION} (the version CI pins) was not found. "
            f"{install_hint(explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    version = read_version(executable)
    if version is None:
        print(
            f"[fail] could not read the Ruff version from {executable}; "
            f"CI pins {RUFF_PINNED_VERSION}. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1
    if version != RUFF_PINNED_VERSION:
        print(
            f"[fail] Ruff {version} at {executable} does not match the CI pin "
            f"{RUFF_PINNED_VERSION}. Running a different release locally makes a "
            f"green result meaningless. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    command = [
        str(executable),
        "check",
        "--output-format=concise",
        *targets,
    ]
    try:
        result = subprocess.run(command, check=False)  # noqa: S603 - no shell
    except OSError as exc:
        print(f"[fail] could not invoke Ruff at {executable}: {exc}", file=sys.stderr)
        return 1
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
