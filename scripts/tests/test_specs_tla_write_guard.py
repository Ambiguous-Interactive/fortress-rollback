#!/usr/bin/env python3
"""Self-tests for the conftest guard that keeps tests out of ``specs/tla`` (#1129).

The in-process probes target names that do not exist in the real ``specs/tla``;
``no_probe_leftovers`` (or a ``finally`` block, for a nested path) deletes
anything a regressed guard lets through. The one probe on an existing file
opens ``README.md`` with ``r+b``, which neither truncates nor writes. The
session-level tests run pytest on a copy of the layout whose ``specs/tla`` is
a temporary directory, so they never touch the real one.
"""

from __future__ import annotations

import contextlib
import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from conftest import SpecsTlaWriteGuard

ROOT = Path(__file__).resolve().parents[2]
SPECS_TLA = ROOT / "specs" / "tla"
CONFTEST = Path(__file__).with_name("conftest.py")
PROBE_PREFIX = "GeneratedGuardProbe_"


def _probe_leftovers() -> list[Path]:
    return sorted(SPECS_TLA.glob(f"{PROBE_PREFIX}*"))


@pytest.fixture()
def no_probe_leftovers() -> Iterator[None]:
    assert _probe_leftovers() == [], "a previous probe left a file in specs/tla"
    yield
    leftovers = _probe_leftovers()
    for leftover in leftovers:
        if leftover.is_dir() and not leftover.is_symlink():
            shutil.rmtree(leftover)
        else:
            leftover.unlink(missing_ok=True)
    assert leftovers == [], "the guard let a probe write into specs/tla"


@pytest.mark.usefixtures("no_probe_leftovers")
def test_guard_refuses_a_generated_module_from_mkstemp(
    forbid_specs_tla_writes: SpecsTlaWriteGuard,
) -> None:
    with pytest.raises(AssertionError, match="must not write into") as refused:
        descriptor, _path = tempfile.mkstemp(
            prefix=f"{PROBE_PREFIX}SyncTrace_", suffix=".tla", dir=SPECS_TLA
        )
        os.close(descriptor)

    assert refused.typename == "SpecsTlaWriteError"
    [path] = forbid_specs_tla_writes.take()
    assert Path(path).parent == SPECS_TLA
    assert Path(path).name.startswith(f"{PROBE_PREFIX}SyncTrace_")


@pytest.mark.usefixtures("no_probe_leftovers")
@pytest.mark.parametrize("mode", ["w", "wb", "a", "x", "w+"])
def test_guard_refuses_every_creating_mode(
    forbid_specs_tla_writes: SpecsTlaWriteGuard, mode: str
) -> None:
    target = SPECS_TLA / f"{PROBE_PREFIX}mode.tla"
    with pytest.raises(AssertionError, match="must not write into"):
        with open(target, mode):
            pass

    assert forbid_specs_tla_writes.take() == [str(target)]


def test_guard_refuses_updating_an_existing_spec_without_touching_it(
    forbid_specs_tla_writes: SpecsTlaWriteGuard,
) -> None:
    readme = SPECS_TLA / "README.md"
    before = readme.read_bytes()

    with pytest.raises(AssertionError, match="must not write into"):
        with open(readme, "r+b"):
            pass

    assert forbid_specs_tla_writes.take() == [str(readme)]
    assert readme.read_bytes() == before


@pytest.mark.usefixtures("no_probe_leftovers")
def test_guard_refuses_a_relative_path(
    forbid_specs_tla_writes: SpecsTlaWriteGuard, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.chdir(ROOT)
    relative = Path("specs") / "tla" / f"{PROBE_PREFIX}relative.tla"

    with pytest.raises(AssertionError, match="must not write into"):
        relative.write_text("---- MODULE x ----\n====\n", encoding="utf-8")

    assert forbid_specs_tla_writes.take() == [str(relative)]


@pytest.mark.usefixtures("no_probe_leftovers")
def test_guard_refuses_a_write_through_a_symlink(
    forbid_specs_tla_writes: SpecsTlaWriteGuard, tmp_path: Path
) -> None:
    link = tmp_path / "linked-specs"
    try:
        link.symlink_to(SPECS_TLA, target_is_directory=True)
    except OSError as error:
        pytest.skip(f"cannot create a directory symlink here: {error}")

    with pytest.raises(AssertionError, match="must not write into"):
        (link / f"{PROBE_PREFIX}linked.tla").write_text("x", encoding="utf-8")

    assert len(forbid_specs_tla_writes.take()) == 1


@pytest.mark.usefixtures("no_probe_leftovers")
def test_guard_refuses_a_parent_step_through_a_symlink(
    forbid_specs_tla_writes: SpecsTlaWriteGuard, tmp_path: Path
) -> None:
    # The kernel resolves ``link`` before ``..``, so ``link/../tla`` is the
    # real ``specs/tla``; collapsing ``..`` first would point into tmp_path.
    link = tmp_path / "linked-specs"
    try:
        link.symlink_to(SPECS_TLA, target_is_directory=True)
    except OSError as error:
        pytest.skip(f"cannot create a directory symlink here: {error}")
    target = link / ".." / "tla" / f"{PROBE_PREFIX}parent.tla"

    with pytest.raises(AssertionError, match="must not write into"):
        target.write_text("x", encoding="utf-8")

    assert forbid_specs_tla_writes.take() == [str(target)]


@pytest.mark.usefixtures("no_probe_leftovers")
def test_guard_refuses_a_nested_directory(forbid_specs_tla_writes: SpecsTlaWriteGuard) -> None:
    nested = SPECS_TLA / "traces" / f"{PROBE_PREFIX}nested.ndjson"
    try:
        with pytest.raises(AssertionError, match="must not write into"):
            nested.write_text("{}\n", encoding="utf-8")
    finally:
        nested.unlink(missing_ok=True)

    assert forbid_specs_tla_writes.take() == [str(nested)]


def _source_file(tmp_path: Path) -> Path:
    source = tmp_path / "source.tla"
    source.write_text("x", encoding="utf-8")
    return source


WRITES_OTHER_THAN_OPEN: dict[str, Callable[[Path], object]] = {
    "mkdir": lambda tmp: os.mkdir(SPECS_TLA / f"{PROBE_PREFIX}dir"),
    "mkdtemp": lambda tmp: tempfile.mkdtemp(prefix=PROBE_PREFIX, dir=SPECS_TLA),
    "replace": lambda tmp: os.replace(
        _source_file(tmp), SPECS_TLA / f"{PROBE_PREFIX}replaced.tla"
    ),
    "move": lambda tmp: shutil.move(_source_file(tmp), SPECS_TLA / f"{PROBE_PREFIX}moved.tla"),
    "symlink": lambda tmp: os.symlink(_source_file(tmp), SPECS_TLA / f"{PROBE_PREFIX}link.tla"),
    "hard-link": lambda tmp: os.link(_source_file(tmp), SPECS_TLA / f"{PROBE_PREFIX}hard.tla"),
    "truncate": lambda tmp: os.truncate(SPECS_TLA / f"{PROBE_PREFIX}absent.tla", 0),
}


@pytest.mark.usefixtures("no_probe_leftovers")
@pytest.mark.parametrize("write", WRITES_OTHER_THAN_OPEN.values(), ids=WRITES_OTHER_THAN_OPEN.keys())
def test_guard_refuses_writes_other_than_open(
    forbid_specs_tla_writes: SpecsTlaWriteGuard,
    tmp_path: Path,
    write: Callable[[Path], object],
) -> None:
    with pytest.raises(AssertionError, match="must not write into"):
        write(tmp_path)

    [path] = forbid_specs_tla_writes.take()
    assert Path(path).parent == SPECS_TLA
    assert Path(path).name.startswith(PROBE_PREFIX)


def test_guard_allows_reads_and_writes_outside_specs_tla(
    forbid_specs_tla_writes: SpecsTlaWriteGuard, tmp_path: Path
) -> None:
    assert "TLA" in (SPECS_TLA / "README.md").read_text(encoding="utf-8")
    sibling = tmp_path / "tla" / "Generated.tla"
    sibling.parent.mkdir()
    sibling.write_text("x", encoding="utf-8")
    descriptor, _path = tempfile.mkstemp(suffix=".tla", dir=tmp_path)
    os.close(descriptor)

    assert forbid_specs_tla_writes.take() == []


def test_guard_ignores_a_sibling_directory_sharing_the_prefix(
    forbid_specs_tla_writes: SpecsTlaWriteGuard,
) -> None:
    # ``specs/tla-scratch`` starts with the text ``specs/tla`` but is not in it.
    sibling = Path(str(SPECS_TLA) + "-scratch") / "x.tla"
    assert not sibling.parent.exists()

    with pytest.raises(FileNotFoundError):
        sibling.write_text("x", encoding="utf-8")

    assert forbid_specs_tla_writes.take() == []


@pytest.mark.usefixtures("no_probe_leftovers")
def test_a_swallowed_refusal_still_fails_the_test(
    forbid_specs_tla_writes: SpecsTlaWriteGuard,
) -> None:
    # Code under test that swallows every error.
    with contextlib.suppress(Exception):
        descriptor, _path = tempfile.mkstemp(prefix=PROBE_PREFIX, dir=SPECS_TLA)
        os.close(descriptor)

    # The same check the autouse fixture runs at teardown.
    with pytest.raises(pytest.fail.Exception, match="#1129"):
        forbid_specs_tla_writes.check()


def _copy_layout(tmp_path: Path) -> tuple[Path, Path]:
    """Lay out ``scripts/tests/conftest.py`` and an empty ``specs/tla`` in a temp repo."""
    repo = tmp_path / "repo"
    tests_dir = repo / "scripts" / "tests"
    specs = repo / "specs" / "tla"
    tests_dir.mkdir(parents=True)
    specs.mkdir(parents=True)
    shutil.copyfile(CONFTEST, tests_dir / "conftest.py")
    return repo, specs


def _run_session(repo: Path, test_source: str) -> tuple[int, str]:
    """Run one pytest session in ``repo`` and return its exit code and output."""
    tests_dir = repo / "scripts" / "tests"
    (tests_dir / "test_probe.py").write_text(textwrap.dedent(test_source), encoding="utf-8")
    env = {key: value for key, value in os.environ.items() if not key.startswith("PYTEST_")}
    result = subprocess.run(
        [
            sys.executable, "-m", "pytest", "-q", "-p", "no:cacheprovider",
            "--rootdir", str(repo), str(tests_dir),
        ],
        cwd=repo,
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    return result.returncode, result.stdout + result.stderr


INNER_SPECS = 'SPECS = Path(__file__).resolve().parents[2] / "specs" / "tla"'


def test_a_session_fails_a_test_that_swallowed_a_refusal(tmp_path: Path) -> None:
    repo, specs = _copy_layout(tmp_path)

    code, output = _run_session(
        repo,
        f"""
        import contextlib
        import tempfile
        from pathlib import Path

        {INNER_SPECS}

        def test_swallows_a_refusal():
            with contextlib.suppress(Exception):
                tempfile.mkstemp(prefix="GeneratedProbe_", suffix=".tla", dir=SPECS)
        """,
    )

    assert code == pytest.ExitCode.TESTS_FAILED, output
    assert "1 passed, 1 error" in output, output
    assert "test tried to write into the real specs/tla (#1129)" in output, output
    assert list(specs.iterdir()) == []


def test_a_session_fails_when_a_child_process_leaves_a_module(tmp_path: Path) -> None:
    repo, specs = _copy_layout(tmp_path)

    code, output = _run_session(
        repo,
        f"""
        import subprocess
        import sys
        from pathlib import Path

        {INNER_SPECS}

        def test_child_leaves_a_module():
            target = str(SPECS / "GeneratedLeftover_x.tla")
            subprocess.run([sys.executable, "-c", f"open({{target!r}}, 'w').close()"], check=True)
        """,
    )

    assert code == pytest.ExitCode.TESTS_FAILED, output
    assert "1 passed" in output, output
    assert "tests left generated modules in" in output, output
    assert "GeneratedLeftover_x.tla" in output, output
    assert [path.name for path in specs.iterdir()] == ["GeneratedLeftover_x.tla"]


def test_a_clean_session_passes_beside_a_module_that_predates_it(tmp_path: Path) -> None:
    repo, specs = _copy_layout(tmp_path)
    (specs / "GeneratedStale_x.tla").write_text("x", encoding="utf-8")

    code, output = _run_session(repo, "def test_nothing():\n    pass\n")

    assert code == pytest.ExitCode.OK, output
    assert "1 passed" in output, output
