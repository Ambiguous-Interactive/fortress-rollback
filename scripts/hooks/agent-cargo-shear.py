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
  asset reports the placeholder `Version: dev`, so a `dev` binary is accepted
  only when its SHA-256 matches the CI asset, or when
  `CARGO_SHEAR_UNVERIFIED=1` explicitly trusts a local build;
- every tracked workspace is checked with the same flags CI uses;
- a missing tool or workspace-discovery failure FAILS CLOSED.

Unlike the advisory `typos` wrapper, this check is blocking. A silent skip
would restore exactly the lost-round failure mode it exists to prevent.

Cross-platform: Linux, macOS, Windows (the CI asset is Linux-only, but
`cargo install` works everywhere).
"""

from __future__ import annotations

import hashlib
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
# SHA-256 of the uncompressed `cargo-shear` binary inside that asset. The
# release prints `Version: dev`, so this digest is the identity check used when
# the version string cannot distinguish the pinned build.
CARGO_SHEAR_PINNED_BINARY_SHA256 = (
    "de161437f2a04272e191b593e46453acca33d9e408371107b7b2790077d1359b"
)
# Explicit opt-in for a binary that reports `dev` but cannot be identified
# (for example a local source build). Without it, an unidentifiable `dev`
# binary fails closed.
CARGO_SHEAR_UNVERIFIED_ENV = "CARGO_SHEAR_UNVERIFIED"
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


def version_is_pinned(version: str) -> bool:
    """Return True when the version string identifies the pinned release."""
    return version == CARGO_SHEAR_PINNED_VERSION


def sha256_file(path: Path) -> str | None:
    """Return the file's SHA-256 hex digest, or None when it cannot be read."""
    digest = hashlib.sha256()
    try:
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
    except OSError:
        return None
    return digest.hexdigest()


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
    if not version_is_pinned(version):
        if version != CARGO_SHEAR_DEV_VERSION:
            print(
                f"[fail] cargo-shear {version} at {executable} does not match the "
                f"CI pin {CARGO_SHEAR_PINNED_VERSION}. Running a different release "
                f"locally makes a green result meaningless. "
                f"{install_hint(executable, explicit_override=override_value)}",
                file=sys.stderr,
            )
            return 1
        # The published 1.13.3 asset reports `Version: dev`; the only identity
        # it exposes is the binary digest. Accept the CI asset exactly, or an
        # explicit opt-in for a local build that cannot match the asset.
        digest = sha256_file(executable)
        if digest != CARGO_SHEAR_PINNED_BINARY_SHA256:
            if os.environ.get(CARGO_SHEAR_UNVERIFIED_ENV) == "1":
                print(
                    f"[warn] {CARGO_SHEAR_UNVERIFIED_ENV}=1 trusts the "
                    f"unidentified cargo-shear build at {executable} (SHA-256 "
                    f"{digest or 'unreadable'}); the CI asset is "
                    f"{CARGO_SHEAR_PINNED_BINARY_SHA256}.",
                    file=sys.stderr,
                )
            else:
                print(
                    f"[fail] cargo-shear at {executable} reports the upstream "
                    f"placeholder `Version: {CARGO_SHEAR_DEV_VERSION}` and its "
                    f"SHA-256 {digest or 'could not be read'} does not match the "
                    f"CI-pinned 1.13.3 asset "
                    f"{CARGO_SHEAR_PINNED_BINARY_SHA256}. Install the pinned "
                    f"asset, or set {CARGO_SHEAR_UNVERIFIED_ENV}=1 to trust a "
                    f"local build explicitly. "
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
