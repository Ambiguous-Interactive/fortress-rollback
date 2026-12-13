"""Compile-time assertions must not expand `assert!` in expression position.

Kani replaces `assert!` with its own macro, whose expansion ends in a trailing
semicolon. In `const _: () = assert!(...);` that expansion sits in expression
position, which trips `semicolon_in_expressions_from_non_local_macros`; the
crate's `#![deny(warnings)]` makes it a hard error, so every Kani harness fails
to compile (#992). CI pins an older Kani, so this guard catches the form before
a version bump does. Use the statement form instead:

    const _: () = {
        assert!(CONDITION);
    };
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SRC_ROOT = REPO_ROOT / "src"

EXPRESSION_POSITION_CONST_ASSERT = re.compile(
    r"\bconst\s+[A-Za-z_][A-Za-z0-9_]*\s*:\s*\(\s*\)\s*=\s*(?:::)?(?:core::|std::)?assert!\s*\("
)


def _strip_line_comments(text: str) -> str:
    return re.sub(r"//[^\n]*", "", text)


def find_expression_position_const_asserts(root: Path) -> list[str]:
    """Return `path:line` for every `const _: () = assert!(..)` under `root`."""
    hits = []
    for path in sorted(root.rglob("*.rs")):
        text = _strip_line_comments(path.read_text(encoding="utf-8"))
        for match in EXPRESSION_POSITION_CONST_ASSERT.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            hits.append(f"{path.relative_to(REPO_ROOT)}:{line}")
    return hits


def test_pattern_matches_the_rejected_forms_only() -> None:
    rejected = (
        "const _: () = assert!(N >= 2);",
        "const _CHECK: () = assert!(N >= 2);",
        "pub(crate) const _X : ( ) = core::assert!(N >= 2);",
        "const _: () = ::std::assert!(N >= 2);",
    )
    accepted = (
        "const _: () = {\n    assert!(N >= 2);\n};",
        'const _: () = if N < 2 { panic!("N must be at least 2") };',
        "const N: usize = 3;",
        "debug_assert!(N >= 2);",
    )
    for source in rejected:
        assert EXPRESSION_POSITION_CONST_ASSERT.search(source), source
    for source in accepted:
        assert not EXPRESSION_POSITION_CONST_ASSERT.search(source), source


def test_no_expression_position_const_assert_in_src() -> None:
    hits = find_expression_position_const_asserts(SRC_ROOT)
    assert not hits, (
        "use the statement form `const _: () = { assert!(..); };` so Kani's "
        "assert! override compiles under #![deny(warnings)] (#992): " + ", ".join(hits)
    )
