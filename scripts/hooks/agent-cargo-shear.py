#!/usr/bin/env python3
"""Run the blocking CI cargo-shear gate from agent-preflight.

CI enforces unused-dependency detection with the `Unused Dependencies
(cargo-shear)` job in `.github/workflows/ci-quality.yml`. That job installs
cargo-shear 1.13.3, discovers every tracked Cargo workspace through
`scripts/release/workspace_locks.py list`, and runs
`cargo shear --locked --deny-warnings --color never <workspace_root>` for each
one. The job is blocking, but `agent-preflight.py` did not invoke cargo-shear,
so an unused dependency could pass `agent-preflight.py --full --auto-fix`,
commit, and push before CI rejected it (#723).

This wrapper closes that gap:

- resolution order: the `CARGO_SHEAR` override, then `PATH`;
- the resolved binary must report the CI-pinned release. The published 1.13.3
  asset reports the placeholder `Version: dev` (verified against the CI-pinned
  SHA-256 asset), so `dev` is accepted and recorded as the upstream limitation;
- every tracked workspace is checked with the same flags CI uses;
- a missing tool or workspace-discovery failure FAILS CLOSED.

Unlike the advisory `typos` wrapper, this check is blocking. A silent skip
would restore exactly the lost-round failure mode it exists to prevent.

Cross-platform: Linux, macOS, Windows (the CI asset is Linux-only, but
`cargo install` works everywhere).
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

# Injected seams keep the resolution, version, and workspace-discovery branches
# unit-testable without a real cargo-shear install.
Which = Callable[[str], str | None]
Runner = Callable[..., subprocess.CompletedProcess[str]]

# Single source of truth for the local/CI parity check. Keep in sync with the
# `Install cargo-shear` and `Check for unused dependencies` steps in
# ci-quality.yml; the workflow contract test pins the version, asset digest,
# workspace discovery command, and flags.
CARGO_SHEAR_PINNED_VERSION = "1.13.3"
# SHA-256 of the Linux release asset CI installs. The version string alone is
# not enough identity for this tool (see CARGO_SHEAR_DEV_VERSION), so the
# workflow contract test pins the asset digest as well.
CARGO_SHEAR_PINNED_SHA256 = (
    "21ba04662e0eaa6059ca7e1adf48f3bdf1c6656b613b926f3bda0dc6f5b38f82"
)
# The upstream v1.13.3 release asset reports `Version: dev`; there is no
# version string to compare. Accepting only this documented marker keeps a
# future release string (for example `1.14.0`) failing closed until the pin is
# refreshed and the marker is re-verified.
CARGO_SHEAR_DEV_VERSION = "dev"
CARGO_SHEAR_COMMAND_FLAGS = ("--locked", "--deny-warnings", "--color", "never")
WORKSPACE_LIST_SCRIPT = "scripts/release/workspace_locks.py"

REPO_ROOT = Path(__file__).resolve().parents[2]


def install_hint(
    executable: Path | None = None,
    explicit_override: str | None = None,
) -> str:
    """Return a runnable install command for the pinned cargo-shear release.

    `cargo install` is portable. CI downloads the checked-in Linux asset, whose
    digest the workflow contract test pins; matching that digest locally is the
    only identity check available because the release reports `Version: dev`.
    """
    install = (
        f'Install the pinned release with "cargo install cargo-shear '
        f'--version {CARGO_SHEAR_PINNED_VERSION} --locked"'
    )
    if explicit_override:
        found = (
            f" (found {executable})" if executable is not None else " and was not found"
        )
        return (
            f"CARGO_SHEAR is set to {explicit_override}, which takes precedence "
            f"over every other install{found}. Point CARGO_SHEAR at a matching "
            f"{CARGO_SHEAR_PINNED_VERSION} binary, or unset it and {install.lower()}. "
            "CI runs this gate as blocking, so it cannot be skipped."
        )
    replace = f", replacing {executable}" if executable is not None else ""
    return (
        f"{install}{replace}, or point CARGO_SHEAR at a matching binary. CI "
        "runs this gate as blocking, so it cannot be skipped."
    )


def resolve_cargo_shear(
    environ: Mapping[str, str] | None = None,
    which: Which | None = None,
) -> Path | None:
    """Resolve the cargo-shear binary: explicit override, then PATH."""
    environment = os.environ if environ is None else environ
    finder = shutil.which if which is None else which
    override = environment.get("CARGO_SHEAR")
    if override:
        # Anchor the override so the version probe and the checks execute the
        # same file, even when the caller used `./` or `~`.
        candidate = Path(os.path.abspath(os.path.expanduser(override)))
        # An explicit override that does not exist must not silently fall
        # through to a different binary; report it as unavailable instead.
        return candidate if candidate.is_file() else None
    discovered = finder("cargo-shear")
    # `shutil.which` can return a relative path when PATH contains a relative
    # directory. Anchor it before `main` changes to the repository root so the
    # validated binary and the executed binary are the same file.
    return Path(os.path.abspath(discovered)) if discovered else None


def read_version(executable: Path, run: Runner | None = None) -> str | None:
    """Return the cargo-shear version marker, or None when unreadable.

    The published v1.13.3 asset prints `Version: dev`; older/newer builds may
    print `cargo-shear <version>` or `Version: <version>`.
    """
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
    if len(parts) == 2 and parts[0] in {"Version:", "cargo-shear"}:
        return parts[1]
    return None


def version_is_acceptable(version: str) -> bool:
    """Return True when the marker identifies the pinned release or its asset."""
    return version in {CARGO_SHEAR_PINNED_VERSION, CARGO_SHEAR_DEV_VERSION}


def list_workspace_roots(
    repo_root: Path = REPO_ROOT,
    python_executable: str | None = None,
    run: Runner | None = None,
) -> list[str] | None:
    """Return the tracked workspace roots, or None when discovery fails."""
    runner = subprocess.run if run is None else run
    command = [
        sys.executable if python_executable is None else python_executable,
        WORKSPACE_LIST_SCRIPT,
        "list",
    ]
    try:
        completed = runner(
            command,
            cwd=str(repo_root),
            capture_output=True,
            text=True,
            check=False,
        )  # noqa: S603 - resolved interpreter, repository script, no shell
    except (OSError, subprocess.SubprocessError):
        return None
    if completed.returncode != 0:
        return None
    roots = [
        line.removeprefix("workspace_root=")
        for line in (completed.stdout or "").splitlines()
        if line.startswith("workspace_root=")
    ]
    if not roots:
        return None
    return roots


def main() -> int:
    """Run the CI-equivalent cargo-shear checks; return the first failure code."""
    override_value = os.environ.get("CARGO_SHEAR")
    executable = resolve_cargo_shear()
    if executable is None:
        print(
            f"[fail] cargo-shear {CARGO_SHEAR_PINNED_VERSION} (the release CI "
            f"pins) was not found. {install_hint(explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    version = read_version(executable)
    if version is None:
        print(
            f"[fail] could not read the cargo-shear version from {executable}; "
            f"CI pins {CARGO_SHEAR_PINNED_VERSION} (the published asset reports "
            f"`Version: {CARGO_SHEAR_DEV_VERSION}`). "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1
    if not version_is_acceptable(version):
        print(
            f"[fail] cargo-shear {version} at {executable} does not match the CI "
            f"pin {CARGO_SHEAR_PINNED_VERSION} (or its published `Version: "
            f"{CARGO_SHEAR_DEV_VERSION}` asset). Running a different release "
            f"locally makes a green result meaningless. "
            f"{install_hint(executable, explicit_override=override_value)}",
            file=sys.stderr,
        )
        return 1

    roots = list_workspace_roots()
    if roots is None:
        print(
            f"[fail] could not discover any tracked Cargo workspace through "
            f"`{WORKSPACE_LIST_SCRIPT} list`; CI fails this gate when the "
            "workspace list is empty, so the local check cannot pass by omission.",
            file=sys.stderr,
        )
        return 1

    for root in roots:
        print(f"=== cargo-shear: {root} ===")
        command = [str(executable), *CARGO_SHEAR_COMMAND_FLAGS, root]
        try:
            result = subprocess.run(  # noqa: S603 - no shell
                command,
                cwd=str(REPO_ROOT),
                check=False,
            )
        except OSError as exc:
            print(
                f"[fail] could not invoke cargo-shear at {executable}: {exc}",
                file=sys.stderr,
            )
            return 1
        if result.returncode != 0:
            return result.returncode

    print("cargo-shear found no unused dependencies or warnings.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
