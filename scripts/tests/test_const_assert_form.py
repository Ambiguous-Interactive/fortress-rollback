"""Compile-time assertions must not expand `assert!` in expression position.

Kani overrides `assert!`; its single-argument arm expands with a trailing
semicolon. Under Kani 0.68 the compiler reports that expansion in expression
position, as in `const _: () = assert!(..);` or a block tail such as
`const _: () = { assert!(..) };`, as
`semicolon_in_expressions_from_non_local_macros`, and the crate's
`#![deny(warnings)]` makes it a hard error, so every harness fails to compile
(#992). CI pins an older Kani, so this guard catches the form before a version
bump does. Use the statement form instead:

    const _: () = {
        assert!(CONDITION);
    };

Known gaps: the same expansion in a closure body (`|x| assert!(x)`), a match
arm (`=> assert!(..)`), or a function's tail expression trips the lint too,
but this guard checks only the initializers of `const` and `static` items of
type `()`, the only place `src/` has used the form.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SRC_ROOT = REPO_ROOT / "src"

UNIT_ITEM = re.compile(
    r"\b(?:const|static)\s+[A-Za-z_][A-Za-z0-9_]*\s*:\s*\(\s*\)\s*=\s*"
)
ASSERT_CALL = re.compile(r"(?:::)?(?:core::|std::)?assert!\s*([(\[{])")
RAW_STRING_START = re.compile(r'b?r(#*)"')
CLOSERS = {"(": ")", "[": "]", "{": "}"}


def mask_rust_source(text: str) -> str:
    """Blank comments, string literals and char literals, keeping offsets.

    Newlines are kept so line numbers stay exact. A quote that does not start
    a char literal (`'a'`, `'\\n'`, `'\\u{..}'`) is a lifetime or a label and
    is left alone.
    """
    out = list(text)
    length = len(text)

    def blank(start: int, end: int) -> None:
        for index in range(start, min(end, length)):
            if out[index] != "\n":
                out[index] = " "

    index = 0
    while index < length:
        current = text[index]
        following = text[index + 1] if index + 1 < length else ""
        if current == "/" and following == "/":
            end = text.find("\n", index)
            end = length if end == -1 else end
            blank(index, end)
            index = end
            continue
        if current == "/" and following == "*":
            depth, end = 1, index + 2
            while end < length and depth:
                if text.startswith("/*", end):
                    depth, end = depth + 1, end + 2
                elif text.startswith("*/", end):
                    depth, end = depth - 1, end + 2
                else:
                    end += 1
            blank(index, end)
            index = end
            continue
        raw = RAW_STRING_START.match(text, index)
        if raw and (
            index == 0 or not (text[index - 1].isalnum() or text[index - 1] == "_")
        ):
            closing = '"' + raw.group(1)
            end = text.find(closing, raw.end())
            end = length if end == -1 else end + len(closing)
            blank(index, end)
            index = end
            continue
        if current == '"':
            end = index + 1
            while end < length and text[end] != '"':
                end += 2 if text[end] == "\\" else 1
            blank(index, end + 1)
            index = end + 1
            continue
        if current == "'":
            if following == "\\":
                end = index + 3
                while end < length and text[end] != "'":
                    end += 1
                blank(index, end + 1)
                index = end + 1
                continue
            if index + 2 < length and text[index + 2] == "'":
                blank(index, index + 3)
                index += 3
                continue
        index += 1
    return "".join(out)


def _matching_close(text: str, open_index: int) -> int:
    """Index of the delimiter closing the one at `open_index`, or -1."""
    opener = text[open_index]
    closer = CLOSERS[opener]
    depth = 0
    for index in range(open_index, len(text)):
        if text[index] == opener:
            depth += 1
        elif text[index] == closer:
            depth -= 1
            if depth == 0:
                return index
    return -1


def _expression_position_asserts(masked: str, start: int) -> list[int]:
    """Offsets of `assert!` calls in expression position in one initializer."""
    direct = ASSERT_CALL.match(masked, start)
    if direct:
        return [start]
    if not masked.startswith("{", start):
        return []
    block_end = _matching_close(masked, start)
    if block_end == -1:
        return []
    hits = []
    for call in ASSERT_CALL.finditer(masked, start + 1, block_end):
        close = _matching_close(masked, call.start(1))
        if close == -1:
            continue
        rest = masked[close + 1 : block_end + 1].lstrip()
        if rest.startswith("}"):
            hits.append(call.start())
    return hits


def find_expression_position_const_asserts_in(text: str) -> list[int]:
    """Line numbers of `()` const/static initializers that are `assert!` tails."""
    masked = mask_rust_source(text)
    lines = []
    for item in UNIT_ITEM.finditer(masked):
        for offset in _expression_position_asserts(masked, item.end()):
            lines.append(masked.count("\n", 0, offset) + 1)
    return lines


def find_expression_position_const_asserts(root: Path) -> list[str]:
    """Return `path:line` for every expression-position const assert under `root`."""
    hits = []
    for path in sorted(root.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        for line in find_expression_position_const_asserts_in(text):
            hits.append(f"{path.relative_to(REPO_ROOT)}:{line}")
    return hits


def test_rejected_forms_are_found() -> None:
    rejected = (
        "const _: () = assert!(N >= 2);",
        "const _CHECK: () = assert!(N >= 2);",
        "pub(crate) const _X : ( ) = core::assert!(N >= 2);",
        "const _: () = ::std::assert!(N >= 2);",
        "const _: ()\n    = assert!(N >= 2);",
        "static _S: () = assert!(N >= 2);",
        "const _: () = assert![N >= 2];",
        "const _: () = assert! { N >= 2 };",
        "const _: () = { assert!(N >= 2) };",
        "const _: () = {\n    assert!(N >= 2);\n    assert!(N <= 9)\n};",
    )
    for source in rejected:
        assert find_expression_position_const_asserts_in(source), source


def test_accepted_forms_are_not_found() -> None:
    accepted = (
        "const _: () = {\n    assert!(N >= 2);\n};",
        "const _: () = {\n    assert!(N >= 2);\n    assert!(N <= 9);\n};",
        'const _: () = if N < 2 { panic!("N must be at least 2") };',
        "const N: usize = 3;",
        "debug_assert!(N >= 2);",
        'const DOC: &str = "const _: () = assert!(N >= 2);";',
        'const RAW: &str = r#"const _: () = assert!(N >= 2);"#;',
        "/* const _: () = assert!(N >= 2); */",
        "/// const _: () = assert!(N >= 2);",
        "fn f(_: &'_ str) {}\n// const _: () = assert!(true);",
        "fn g<'a>(_: &'a str) -> char { 'x' }\n// const _: () = assert!(true);",
    )
    for source in accepted:
        assert not find_expression_position_const_asserts_in(source), source


def test_masking_keeps_hits_after_strings_and_lifetimes() -> None:
    after_url = 'let _ = "http://x"; const _: () = assert!(N >= 2);'
    after_lifetime = "fn f(_: &'_ str) {}\nconst _: () = assert!(N >= 2);"
    after_escaped_quote = "let _ = '\\''; const _: () = assert!(N >= 2);"
    assert find_expression_position_const_asserts_in(after_url) == [1]
    assert find_expression_position_const_asserts_in(after_lifetime) == [2]
    assert find_expression_position_const_asserts_in(after_escaped_quote) == [1]


def test_no_expression_position_const_assert_in_src() -> None:
    hits = find_expression_position_const_asserts(SRC_ROOT)
    assert not hits, (
        "use the statement form `const _: () = { assert!(..); };` so Kani's "
        "assert! override compiles under #![deny(warnings)] (#992): " + ", ".join(hits)
    )
