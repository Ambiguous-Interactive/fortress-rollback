"""Compile-time assertions must not expand `assert!` in expression position.

Kani overrides `assert!`; its single-argument arm expands with a trailing
semicolon. Under Kani 0.68 the compiler reports that expansion in expression
position, as in `const _: () = assert!(..);`, as
`semicolon_in_expressions_from_non_local_macros`, and the crate's
`#![deny(warnings)]` makes it a hard error, so every harness fails to compile
(#992). CI pins an older Kani, so this guard catches the form before a version
bump does. Use the statement form instead:

    const _: () = {
        assert!(CONDITION);
    };

Known gaps: the same expansion in a closure body (`|x| assert!(x)`) or a match
arm (`=> assert!(..)`) trips the lint too, but this guard checks only `const`
and `static` items, the only form `src/` has used.
"""

from __future__ import annotations

import importlib.util
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SRC_ROOT = REPO_ROOT / "src"

_spec = importlib.util.spec_from_file_location(
    "wire_endianness_helpers", Path(__file__).with_name("test_wire_endianness.py")
)
assert _spec is not None and _spec.loader is not None
_helpers = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_helpers)
strip_rust_comments = _helpers._strip_rust_comments

EXPRESSION_POSITION_CONST_ASSERT = re.compile(
    r"\b(?:const|static)\s+[A-Za-z_][A-Za-z0-9_]*\s*:\s*\(\s*\)\s*=\s*"
    r"(?:::)?(?:core::|std::)?assert!\s*\("
)


def find_expression_position_const_asserts(root: Path) -> list[str]:
    """Return `path:line` for every `const _: () = assert!(..)` under `root`."""
    hits = []
    for path in sorted(root.rglob("*.rs")):
        text = strip_rust_comments(path.read_text(encoding="utf-8"))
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
        "const _: ()\n    = assert!(N >= 2);",
        "static _S: () = assert!(N >= 2);",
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


def test_comments_neither_hide_nor_fake_a_hit() -> None:
    hidden_by_url = 'let _ = "http://x"; const _: () = assert!(N >= 2);'
    in_block_comment = "/* const _: () = assert!(N >= 2); */"
    in_doc_comment = "/// const _: () = assert!(N >= 2);"
    assert EXPRESSION_POSITION_CONST_ASSERT.search(strip_rust_comments(hidden_by_url))
    assert not EXPRESSION_POSITION_CONST_ASSERT.search(
        strip_rust_comments(in_block_comment)
    )
    assert not EXPRESSION_POSITION_CONST_ASSERT.search(
        strip_rust_comments(in_doc_comment)
    )


def test_no_expression_position_const_assert_in_src() -> None:
    hits = find_expression_position_const_asserts(SRC_ROOT)
    assert not hits, (
        "use the statement form `const _: () = { assert!(..); };` so Kani's "
        "assert! override compiles under #![deny(warnings)] (#992): " + ", ".join(hits)
    )
