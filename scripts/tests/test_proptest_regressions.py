"""Every committed proptest regression file must be replayed by a proptest (#593).

proptest's default `FileFailurePersistence::SourceParallel("proptest-regressions")`
derives the seed file from the test's `file!()`: `src/<rel>.rs` reads
`proptest-regressions/<rel>.txt`. Moving a test module to a child file changes
that path, and proptest then silently stops replaying the old seeds.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
REGRESSIONS = ROOT / "proptest-regressions"
SOURCE_ROOT = ROOT / "src"
SEED_LINE = re.compile(r"^cc [0-9a-f]{64}(?: #.*)?$")


def _regression_files() -> list[Path]:
    return sorted(REGRESSIONS.rglob("*.txt"))


def test_regression_files_are_present() -> None:
    # The mapping below assumes `src/` is the nearest ancestor holding lib.rs.
    assert (SOURCE_ROOT / "lib.rs").is_file()
    assert _regression_files(), "no proptest regression files found"


@pytest.mark.parametrize(
    "regression",
    _regression_files(),
    ids=lambda path: path.relative_to(REGRESSIONS).as_posix(),
)
def test_regression_file_is_replayed_by_its_source(regression: Path) -> None:
    source = SOURCE_ROOT / regression.relative_to(REGRESSIONS).with_suffix(".rs")
    display = regression.relative_to(ROOT).as_posix()

    assert source.is_file(), (
        f"{display} maps to {source.relative_to(ROOT).as_posix()}, which does not "
        "exist, so proptest never replays its seeds; move it to the path of the "
        "file that now holds the proptest"
    )
    assert "proptest!" in source.read_text(encoding="utf-8"), (
        f"{display} maps to {source.relative_to(ROOT).as_posix()}, which runs no "
        "proptest!, so its seeds are never replayed"
    )

    seeds = [
        line
        for line in regression.read_text(encoding="utf-8").splitlines()
        if line and not line.startswith("#")
    ]
    assert seeds, f"{display} holds no seeds"
    assert all(SEED_LINE.match(line) for line in seeds), display
