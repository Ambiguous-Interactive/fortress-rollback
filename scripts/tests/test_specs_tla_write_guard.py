#!/usr/bin/env python3
"""Self-tests for the conftest guard that keeps tests out of ``specs/tla`` (#1129).

Every probe below targets a name that does not exist in ``specs/tla``, and the
``no_probe_leftovers`` fixture (or a ``finally`` block, for a nested path)
deletes anything a regressed guard lets through, so a failing probe leaves no
file behind in the checked-in directory.
"""

from __future__ import annotations

import contextlib
import os
import tempfile
from collections.abc import Iterator
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from conftest import SpecsTlaWriteGuard

ROOT = Path(__file__).resolve().parents[2]
SPECS_TLA = ROOT / "specs" / "tla"
PROBE_PREFIX = "GeneratedGuardProbe_"


def _probe_leftovers() -> list[Path]:
    return sorted(SPECS_TLA.glob(f"{PROBE_PREFIX}*"))


@pytest.fixture()
def no_probe_leftovers() -> Iterator[None]:
    assert _probe_leftovers() == [], "a previous probe left a file in specs/tla"
    yield
    leftovers = _probe_leftovers()
    for leftover in leftovers:
        leftover.unlink(missing_ok=True)
    assert leftovers == [], "the guard let a probe write into specs/tla"


def test_guard_targets_the_real_specs_tla(forbid_specs_tla_writes: SpecsTlaWriteGuard) -> None:
    assert forbid_specs_tla_writes.root == SPECS_TLA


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
def test_guard_refuses_a_nested_directory(forbid_specs_tla_writes: SpecsTlaWriteGuard) -> None:
    nested = SPECS_TLA / "traces" / f"{PROBE_PREFIX}nested.ndjson"
    try:
        with pytest.raises(AssertionError, match="must not write into"):
            nested.write_text("{}\n", encoding="utf-8")
    finally:
        nested.unlink(missing_ok=True)

    assert forbid_specs_tla_writes.take() == [str(nested)]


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
