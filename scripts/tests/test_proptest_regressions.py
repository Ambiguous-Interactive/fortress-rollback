"""Every committed proptest regression file must be replayed by a proptest (#593).

proptest's default `FileFailurePersistence::SourceParallel("proptest-regressions")`
derives the seed file from the test's `file!()`: `src/<rel>.rs` reads
`proptest-regressions/<rel>.txt`. Moving a test module to a child file changes
that path, and proptest then silently stops replaying the old seeds.
"""

from __future__ import annotations

import importlib.util
import re
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location(
    "violation_sites", ROOT / "scripts" / "simulation" / "violation_sites.py"
)
assert _spec is not None and _spec.loader is not None
violation_sites = sys.modules.get(_spec.name) or importlib.util.module_from_spec(_spec)
if _spec.name not in sys.modules:
    sys.modules[_spec.name] = violation_sites
    _spec.loader.exec_module(violation_sites)

REGRESSIONS = ROOT / "proptest-regressions"
SOURCE_ROOT = ROOT / "src"
SEED_LINE = re.compile(r"^cc [0-9a-f]{64}(?: #.*)?$")
_PROPTEST_INVOCATION = re.compile(r"(?<![\w])proptest!\s*[({\[]")


def _regression_files() -> list[Path]:
    return sorted(REGRESSIONS.rglob("*.txt"))


def _runs_proptest(source: str) -> bool:
    """Whether `source` invokes `proptest!` outside comments and literals."""
    code = violation_sites.strip_comments(source)
    literals = violation_sites._literal_spans(code)
    return any(
        not violation_sites._inside(match.start(), literals)
        for match in _PROPTEST_INVOCATION.finditer(code)
    )


@pytest.mark.parametrize(
    ("source", "expected"),
    [
        ("proptest! {\n    #[test]\n    fn p(x in 0u8..) {}\n}\n", True),
        ("proptest::proptest! { }\n", True),
        ("// proptest! moved to a child module\nfn f() {}\n", False),
        ("/* proptest! { } */\nfn f() {}\n", False),
        ('const DOC: &str = "proptest! { }";\n', False),
        ("fn f() {}\n", False),
    ],
)
def test_runs_proptest_ignores_comments_and_literals(source: str, expected: bool) -> None:
    assert _runs_proptest(source) is expected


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
    assert _runs_proptest(source.read_text(encoding="utf-8")), (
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
