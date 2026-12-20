#!/usr/bin/env python3
"""Shared pytest fixtures: the ``specs/tla`` write guard and verify-kani.sh.

Every test runs under :func:`forbid_specs_tla_writes`: test code must not
open a file under the real ``specs/tla`` for writing (#1129). The trace
verifiers write their generated TLC modules there, and
``check-tla-config-consistency.py`` reads every module there, so a test that
reached ``run_tlc`` without redirecting ``TLA_DIR`` raced that check in
another pytest-xdist worker.

The verify-kani.sh fixtures build the temp repo + fake-cargo shim used by both
``test_verify_kani_script.py`` (exit-code classification) and
``test_verify_kani_partition.py`` (partition-layout introspection /
end-to-end run path).

Two fixtures are exposed:

* :func:`fake_cargo_repo_factory` -- a factory function ``(tmp_path,
  *, success_summary=None) -> (repo, script_path, fake_bin)`` so tests
  can customise the fake cargo's "Complete - ..." summary line for the
  end-to-end run-path tests while sharing one builder.
* :func:`verify_kani_runner` -- a callable that invokes verify-kani.sh
  inside the fake repo with ``KANI_TIMEOUT`` and ``FAKE_KANI_EXIT``
  wired up.

The factory pattern (rather than a single ``fake_cargo_repo`` fixture)
keeps test setup self-documenting at the call site -- each test states
its own success-summary string.
"""

from __future__ import annotations

import os
import shlex
import shutil
import subprocess
import sys
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
VERIFY_KANI_SOURCE = REPO_ROOT / "scripts" / "verification" / "verify-kani.sh"

#: The checked-in TLA+ directory no test may write into.
SPECS_TLA_DIR = REPO_ROOT / "specs" / "tla"

_SPECS_TLA_ROOTS: tuple[str, ...] = tuple(
    sorted({os.path.abspath(SPECS_TLA_DIR), os.path.realpath(SPECS_TLA_DIR)})
)
_WRITE_FLAGS = os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_APPEND | os.O_TRUNC


class SpecsTlaWriteError(AssertionError):
    """A test opened a file under the real ``specs/tla`` for writing.

    Not an ``OSError``: code under test that handles ``OSError`` must not
    swallow it, and ``tempfile.mkstemp`` must not retry it as a name clash.
    """


#: Paths the audit hook refused, in order; each test's guard drains its own.
_refused_specs_tla_writes: list[str] = []


def _opens_for_writing(mode: object, flags: object) -> bool:
    # ``open()`` reports its mode string; ``os.open`` (``tempfile.mkstemp``)
    # reports ``None`` and its flags.
    if isinstance(mode, str):
        return any(character in mode for character in "wax+")
    return isinstance(flags, int) and bool(flags & _WRITE_FLAGS)


def _is_under_specs_tla(path: str) -> bool:
    absolute = os.path.abspath(path)
    for candidate in {absolute, os.path.realpath(absolute)}:
        for root in _SPECS_TLA_ROOTS:
            if candidate == root or candidate.startswith(root + os.sep):
                return True
    return False


def _refuse_specs_tla_writes(event: str, args: tuple[object, ...]) -> None:
    """Audit hook: refuse an in-process open-for-write under ``specs/tla``.

    It sees every ``open`` in this interpreter, so it catches a transient
    module that is created and deleted inside one test, which a before/after
    listing of the directory would miss. Child processes are not covered.
    """
    if event != "open" or len(args) != 3:
        return
    target, mode, flags = args
    if not _opens_for_writing(mode, flags):
        return
    try:
        path = os.fsdecode(os.fspath(target))  # type: ignore[arg-type]
    except TypeError:
        return  # a file descriptor, not a path
    if not _is_under_specs_tla(path):
        return
    _refused_specs_tla_writes.append(path)
    raise SpecsTlaWriteError(
        f"test opened {path} for writing; tests must not write into "
        f"{SPECS_TLA_DIR} (redirect the verifier's TLA_DIR to tmp_path, #1129)"
    )


# Audit hooks cannot be removed, so install this one once per interpreter.
if not getattr(sys, "_fortress_specs_tla_guard", False):
    sys.addaudithook(_refuse_specs_tla_writes)
    sys._fortress_specs_tla_guard = True  # type: ignore[attr-defined]


@dataclass
class SpecsTlaWriteGuard:
    """The writes the audit hook refused during the current test."""

    root: Path
    start: int

    def take(self) -> list[str]:
        """Return and clear the refused writes, so a test can expect them."""
        refused = _refused_specs_tla_writes[self.start :]
        del _refused_specs_tla_writes[self.start :]
        return refused

    def check(self) -> None:
        """Fail the test if any write was refused, even one it caught."""
        refused = self.take()
        if refused:
            pytest.fail(
                "test tried to write into the real specs/tla (#1129): "
                + ", ".join(refused),
                pytrace=False,
            )


@pytest.fixture(autouse=True)
def forbid_specs_tla_writes() -> Iterator[SpecsTlaWriteGuard]:
    """Fail any test that tried to write under the real ``specs/tla``.

    The audit hook already raises :class:`SpecsTlaWriteError` at the write;
    this teardown check also fails a test that caught that error.
    """
    guard = SpecsTlaWriteGuard(root=SPECS_TLA_DIR, start=len(_refused_specs_tla_writes))
    yield guard
    guard.check()


def _build_fake_cargo_script(success_summary: str | None) -> str:
    """Return the bash source for the fake ``cargo`` shim.

    The shim handles two concerns:

    1. ``cargo kani --version`` must succeed so verify-kani.sh's
       ``check_kani`` passes.
    2. Any other invocation echoes a fake "Checking harness ..." line,
       optionally a ``success_summary`` line that verify-kani.sh's
       parser scrapes for "Complete - N successfully verified ...", and
       a trailing diagnostic, then exits with ``$FAKE_KANI_EXIT``.

    All interpolated values are passed through :func:`shlex.quote` so
    apostrophes or other shell metacharacters in ``success_summary``
    don't break the shim source. Without quoting, a string like
    ``"can't parse"`` would close the surrounding single-quote and
    inject the rest as bash code.
    """
    summary_echo = ""
    if success_summary is not None:
        summary_echo = f"echo {shlex.quote(success_summary)}\n"
    return (
        "#!/bin/bash\n"
        "set -euo pipefail\n"
        'if [[ "${1:-}" == "kani" && "${2:-}" == "--version" ]]; then\n'
        "  echo 'cargo-kani 0.67.0'\n"
        "  exit 0\n"
        "fi\n"
        "echo 'Checking harness fake::proof_timeout_like_exit...'\n"
        + summary_echo
        + "echo 'last diagnostic line from fake Kani'\n"
        'exit "${FAKE_KANI_EXIT:-1}"\n'
    )


@pytest.fixture()
def fake_cargo_repo_factory(tmp_path: Path):
    """Factory that builds a temp repo with verify-kani.sh and fake cargo.

    Tests call ``factory(success_summary=...)`` to get
    ``(repo, script_path, fake_bin)``. Pass a Kani-style ``"Complete -
    N successfully verified harnesses, M failures, T total."`` string
    when the test needs verify-kani.sh's success-path parser to see a
    summary line; pass ``None`` (the default) when the test cares only
    about the failure path.
    """

    def _factory(*, success_summary: str | None = None) -> tuple[Path, Path, Path]:
        repo = tmp_path / "repo"
        script_path = repo / "scripts" / "verification" / "verify-kani.sh"
        script_path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(VERIFY_KANI_SOURCE, script_path)

        fake_bin = repo / "fake-bin"
        fake_bin.mkdir()
        cargo = fake_bin / "cargo"
        cargo.write_text(
            _build_fake_cargo_script(success_summary), encoding="utf-8"
        )
        cargo.chmod(0o755)

        # check_kani also looks for the ``cargo-kani`` subcommand binary.
        cargo_kani = fake_bin / "cargo-kani"
        cargo_kani.write_text("#!/bin/bash\nexit 0\n", encoding="utf-8")
        cargo_kani.chmod(0o755)

        return repo, script_path, fake_bin

    return _factory


#: Environment variables we explicitly pass through from the parent shell
#: into the verify-kani.sh subprocess. Anything outside this list is dropped
#: so a developer's ambient ``KANI_UNWIND``/``NO_COLOR``/``KANI_TIMEOUT``/etc.
#: cannot perturb the test run. We keep:
#:   * ``PATH``: required to find bash + the fake-cargo shim.
#:   * ``HOME``/``USER``: some tools (e.g. cargo) refuse to start without them.
#:   * ``LANG`` / all ``LC_*`` vars: locale must be inherited so subprocess
#:     output encoding (UTF-8 vs C locale) matches the parent's expectations.
#:     ``LC_ALL`` is intentionally NOT listed here -- the ``LC_*`` family
#:     loop in :func:`_build_minimal_env` already catches it (and every
#:     other ``LC_*`` variable like ``LC_CTYPE``, ``LC_COLLATE``, ...).
#:     Listing it twice would be dead duplication.
#:   * ``TZ``: keeps date-arithmetic deterministic if the script ever uses it.
#:   * ``TERM``: set to ``dumb`` regardless of inherited value (verify-kani.sh
#:     already forces ``TERM=dumb`` before invoking cargo kani; we set it
#:     here as well to keep the harness side ANSI-free).
_PASSTHROUGH_ENV_KEYS: frozenset[str] = frozenset(
    {"PATH", "HOME", "USER", "LANG", "TZ"}
)


def _build_minimal_env(fake_bin: Path) -> dict[str, str]:
    """Build the minimal env dict for the verify-kani.sh subprocess.

    We DON'T inherit ``os.environ`` wholesale: a developer's shell could
    have ``KANI_UNWIND``, ``KANI_TIMEOUT``, ``NO_COLOR``, ``TERM`` etc.
    exported, and any of those would silently change verify-kani.sh's
    behaviour and break the tests' assumptions. The env dict here is
    constructed explicitly: the fixture's caller adds ``KANI_TIMEOUT``,
    ``FAKE_KANI_EXIT``, and any test-specific overrides on top.
    """
    env: dict[str, str] = {
        # PATH is rewritten by the caller to put the fake-bin shim first.
        "PATH": f"{fake_bin}{os.pathsep}{os.environ.get('PATH', '/usr/bin:/bin')}",
        # Harness-side terminal must be dumb (no ANSI) to match the
        # inner verify-kani.sh's own NO_COLOR/TERM=dumb policy.
        "TERM": "dumb",
    }
    for key in _PASSTHROUGH_ENV_KEYS:
        if key == "PATH":
            # Already handled above.
            continue
        value = os.environ.get(key)
        if value is not None:
            env[key] = value
    # LC_* is a family rather than a single key. Pass through every LC_*
    # variable so e.g. LC_CTYPE/LC_COLLATE inherits without listing each.
    for key, value in os.environ.items():
        if key.startswith("LC_") and key not in env:
            env[key] = value
    return env


@pytest.fixture()
def verify_kani_runner():
    """Callable that runs verify-kani.sh inside a fake-cargo repo.

    Signature::

        runner(repo, script_path, fake_bin, *, args, fake_exit,
               kani_timeout="42", extra_env=None) -> CompletedProcess

    Centralising the env-var wiring (``PATH``, ``FAKE_KANI_EXIT``,
    ``KANI_TIMEOUT``) keeps tests focused on the assertions that matter.
    The env dict is built MINIMALLY (see :func:`_build_minimal_env`)
    rather than inheriting ``os.environ`` wholesale, so ambient
    ``KANI_UNWIND``/``NO_COLOR``/``TERM`` from the developer's shell
    cannot leak in and perturb the test.
    """

    def _run(
        repo: Path,
        script_path: Path,
        fake_bin: Path,
        *,
        args: list[str],
        fake_exit: int,
        kani_timeout: str = "42",
        extra_env: dict[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        env = _build_minimal_env(fake_bin)
        env["FAKE_KANI_EXIT"] = str(fake_exit)
        env["KANI_TIMEOUT"] = kani_timeout
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            ["bash", str(script_path), *args],
            cwd=repo,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    return _run
