#!/usr/bin/env python3
"""Run the blocking CI mypy gate from agent-preflight.

CI enforces strict production Python type checking with the `Python Type Check
(mypy, Python 3.10 floor)` job in `.github/workflows/ci-quality.yml`. That job
installs a pinned mypy and runs `mypy --config-file mypy.ini`; it is blocking,
but `agent-preflight.py` did not invoke mypy, so an uncommitted Python type
error could pass `agent-preflight.py --full --auto-fix` and still fail CI
before a reviewer saw it (#723).

This wrapper closes that gap:

- resolution order: the `MYPY` override, the repository `.venv`, then `PATH`;
- the resolved mypy must report the CI-pinned version, and the pinned support
  packages are named in the install hint because they change what mypy can
  resolve;
- findings stream through as `path:line: error`, exit non-zero (blocking).

Unlike the advisory `typos` wrapper, a missing or mismatched mypy FAILS CLOSED.
The purpose of this check is to reproduce a blocking CI gate; a silent skip
would restore exactly the lost-round failure mode it exists to prevent.

Cross-platform: Linux, macOS, Windows.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

# Injected seams keep the resolution and version branches unit-testable without
# a real mypy install. ``Runner`` matches the slice of subprocess.run used here.
Which = Callable[[str], str | None]
Runner = Callable[..., subprocess.CompletedProcess[str]]

# Single source of truth for the local/CI parity check. Keep in sync with the
# `Install pinned type checker` step in ci-quality.yml; the workflow contract
# test pins the version, the support packages, and the command.
MYPY_PINNED_VERSION = "2.3.1"
MYPY_PINNED_REQUIREMENTS = (
    "mypy==2.3.1",
    "tomli==2.4.1",
    "types-PyYAML==6.0.12.20260815",
)
# The support packages change what mypy can resolve. Checking only the mypy
# release would let an older `types-PyYAML` or missing `tomli` pass locally and
# fail CI, so the owning interpreter is asked for each installed version.
MYPY_PINNED_SUPPORT_PACKAGES = (
    ("tomli", "2.4.1"),
    ("types-PyYAML", "6.0.12.20260815"),
)
MYPY_SUPPORT_VERSION_PROBE = (
    "import importlib.metadata as metadata, json\n"
    "names = ('tomli', 'types-PyYAML')\n"
    "versions = {}\n"
    "missing = []\n"
    "for name in names:\n"
    "    try:\n"
    "        versions[name] = metadata.version(name)\n"
    "    except metadata.PackageNotFoundError:\n"
    "        missing.append(name)\n"
    "print(json.dumps({'versions': versions, 'missing': missing}))\n"
)

# The exact CI invocation. `mypy.ini` selects `files = scripts`, its strictness,
# and the import search paths, so the wrapper must pass the same config.
MYPY_CONFIG = "mypy.ini"
MYPY_COMMAND_ARGS = ("--config-file", MYPY_CONFIG)

REPO_ROOT = Path(__file__).resolve().parents[2]


def venv_python(repo_root: Path = REPO_ROOT) -> Path:
    """Return the platform-specific Python inside the repository virtualenv."""
    if os.name == "nt":
        return repo_root / ".venv" / "Scripts" / "python.exe"
    return repo_root / ".venv" / "bin" / "python"


def repository_mypy(repo_root: Path = REPO_ROOT) -> Path | None:
    """Return the mypy binary inside the repository virtualenv, if present."""
    candidates = (
        repo_root / ".venv" / "Scripts" / "mypy.exe",
        repo_root / ".venv" / "Scripts" / "mypy",
        repo_root / ".venv" / "bin" / "mypy",
    )
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def install_hint(
    executable: Path | None = None,
    repo_root: Path = REPO_ROOT,
    fallback_executable: Path | None = None,
    explicit_override: str | None = None,
) -> str:
    """Return a runnable install command for the environment that owns mypy.

    The CI job installs the pinned mypy plus the two support packages that make
    its import resolution match CI. A bare `pip install` is not runnable in this
    project: the devcontainer's system Python is PEP 668 externally managed, so
    the documented remedy needs `--break-system-packages` unless a repository
    virtualenv owns the binary.
    """
    fallback = (
        Path(sys.executable) if fallback_executable is None else fallback_executable
    )
    requirements = " ".join(
        f'"{requirement}"' for requirement in MYPY_PINNED_REQUIREMENTS
    )
    venv_interpreter = venv_python(repo_root)
    interpreter, flags = (
        (venv_interpreter, "")
        if venv_interpreter.is_file()
        else (fallback, "--break-system-packages ")
    )
    if explicit_override:
        found = (
            f" (found {executable})" if executable is not None else " and was not found"
        )
        return (
            f"MYPY is set to {explicit_override}, which takes precedence over "
            f"every other install{found}. Point MYPY at a matching "
            f"{MYPY_PINNED_VERSION} binary, or unset it and install the pinned "
            f'release with "{interpreter}" -m pip install {flags}{requirements}. '
            "CI runs this gate as blocking, so it cannot be skipped."
        )
    replace = f", replacing {executable}" if executable is not None else ""
    return (
        f'Install the pinned release with "{interpreter}" -m pip install '
        f"{flags}{requirements}{replace}. CI runs this gate as blocking, so it "
        "cannot be skipped."
    )


def resolve_mypy(
    repo_root: Path = REPO_ROOT,
    environ: Mapping[str, str] | None = None,
    which: Which | None = None,
) -> Path | None:
    """Resolve the mypy binary: explicit override, repository venv, then PATH."""
    environment = os.environ if environ is None else environ
    finder = shutil.which if which is None else which
    override = environment.get("MYPY")
    if override:
        # Anchor the override so the version probe and the type check execute
        # the same file, even when the caller used `./` or `~`.
        candidate = Path(os.path.abspath(os.path.expanduser(override)))
        # An explicit override that does not exist must not silently fall
        # through to a different binary; report it as unavailable instead.
        return candidate if candidate.is_file() else None
    venv_binary = repository_mypy(repo_root)
    if venv_binary is not None:
        return venv_binary
    discovered = finder("mypy")
    # `shutil.which` can return a relative path when PATH contains a relative
    # directory. Anchor it before `main` changes to the repository root so the
    # validated binary and the executed binary are the same file.
    return Path(os.path.abspath(discovered)) if discovered else None


def read_version(executable: Path, run: Runner | None = None) -> str | None:
    """Return the `mypy --version` release string, or None when unreadable."""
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
    if len(parts) < 2 or parts[0] != "mypy":
        return None
    return parts[1]


def interpreter_for(executable: Path, which: Which | None = None) -> Path | None:
    """Return the Python interpreter that runs the mypy executable.

    A pip console script starts with a shebang naming the exact interpreter that
    runs it, so that is authoritative. `#!/usr/bin/env python3` names the `env`
    wrapper, not Python, so the env payload is resolved through PATH. A Windows
    launcher has no shebang; its virtualenv places `python.exe` next to it. A
    compiled launcher with neither cannot be asked for support-package versions,
    so the caller fails closed rather than guessing.
    """
    finder = shutil.which if which is None else which
    try:
        first_line = executable.read_text(
            encoding="utf-8", errors="replace"
        ).splitlines()[0]
    except (OSError, IndexError):
        first_line = ""
    if first_line.startswith("#!"):
        shebang = first_line[2:].strip().split()
        if shebang:
            first = Path(shebang[0])
            candidate: Path | None = first
            if first.name == "env":
                # `env` options (`-S`, `-i`, `--`) are not the command; the
                # first non-option token is the interpreter name.
                payload = [token for token in shebang[1:] if not token.startswith("-")]
                discovered = finder(payload[0]) if payload else None
                candidate = Path(discovered) if discovered else None
            elif not first.is_file():
                discovered = finder(first.name)
                candidate = Path(discovered) if discovered else None
            if candidate is not None and candidate.is_file():
                return candidate
    for name in ("python3", "python", "python3.exe", "python.exe"):
        candidate = executable.parent / name
        if candidate.is_file():
            return candidate
    return None


def read_support_versions(
    executable: Path,
    run: Runner | None = None,
) -> dict[str, str] | None:
    """Return the installed support-package versions from mypy's environment."""
    interpreter = interpreter_for(executable)
    if interpreter is None:
        return None
    runner = subprocess.run if run is None else run
    try:
        completed = runner(
            [str(interpreter), "-c", MYPY_SUPPORT_VERSION_PROBE],
            capture_output=True,
            text=True,
            check=False,
        )  # noqa: S603 - resolved interpreter, no shell
    except (OSError, subprocess.SubprocessError):
        return None
    if completed.returncode != 0:
        return None
    try:
        payload = json.loads(completed.stdout or "")
    except json.JSONDecodeError:
        return None
    if not isinstance(payload, dict):
        return None
    versions = payload.get("versions")
    missing = payload.get("missing")
    if not isinstance(versions, dict) or not isinstance(missing, list):
        return None
    if missing:
        return None
    return {
        str(name): str(version)
        for name, version in versions.items()
        if isinstance(name, str) and isinstance(version, str)
    }


def main(argv: list[str] | None = None) -> int:
    """Run the CI-equivalent mypy check; return its exit code."""
    targets = list(sys.argv[1:] if argv is None else argv)
    override_value = os.environ.get("MYPY")
    executable = resolve_mypy()
    if executable is None:
        print(
            f"[fail] mypy {MYPY_PINNED_VERSION} (the version CI pins) was not "
            f"found. {install_hint(explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    version = read_version(executable)
    if version is None:
        print(
            f"[fail] could not read the mypy version from {executable}; "
            f"CI pins {MYPY_PINNED_VERSION}. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1
    if version != MYPY_PINNED_VERSION:
        print(
            f"[fail] mypy {version} at {executable} does not match the CI pin "
            f"{MYPY_PINNED_VERSION}. Running a different release locally makes a "
            f"green result meaningless. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    config = REPO_ROOT / MYPY_CONFIG
    if not config.is_file():
        print(
            f"[fail] {MYPY_CONFIG} is missing from {REPO_ROOT}; CI runs "
            "`mypy --config-file mypy.ini`, so the local check cannot mirror "
            "the blocking gate without it.",
            file=sys.stderr,
        )
        return 1

    support_versions = read_support_versions(executable)
    if support_versions is None:
        print(
            "[fail] could not read the installed support-package versions from "
            f"the interpreter that owns {executable}. CI installs "
            f"{', '.join(f'{name}=={version}' for name, version in MYPY_PINNED_SUPPORT_PACKAGES)}; "
            "use a MYPY binary whose adjacent interpreter owns those pins. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1
    for name, expected in MYPY_PINNED_SUPPORT_PACKAGES:
        actual = support_versions.get(name)
        if actual != expected:
            print(
                f"[fail] {name} {actual or 'is not installed'} in the mypy "
                f"environment at {executable} does not match the CI pin "
                f"{expected}. An older stub package can pass a local check that "
                f"fails CI. "
                f"{install_hint(executable, explicit_override=override_value)}",
                file=sys.stderr,
            )
            return 1

    command = [str(executable), *MYPY_COMMAND_ARGS, *targets]
    try:
        result = subprocess.run(  # noqa: S603 - no shell
            command,
            cwd=str(REPO_ROOT),
            check=False,
        )
    except OSError as exc:
        print(f"[fail] could not invoke mypy at {executable}: {exc}", file=sys.stderr)
        return 1
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
