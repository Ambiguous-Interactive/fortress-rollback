#!/usr/bin/env python3
"""Fail on tracing macros in `src/` outside the telemetry sink (#1065).

The library reports conditions through structured telemetry that consumers can
act on: `SessionMetrics`/`PeerMetrics` counters, `FortressEvent`s and
`report_violation!` (see docs/telemetry.md). #1047 bans the tracing level
macros (`trace!` through `error!`) with clippy's `disallowed-macros`, but
clippy cannot ban `tracing::event!`: the default `TracingObserver` sink in
`src/telemetry.rs` calls it, and clippy ignores a scoped `#[allow]` on tracing
expansions. This check closes the gap. Outside `src/telemetry.rs`, a file in
`src/` may not contain:

- a `tracing::NAME!` invocation (`event!`, `span!`, `*_span!`, `enabled!`, ...);
- a `use` that imports a tracing macro, globs `tracing::*`, or renames the
  crate or `self`;
- an `extern crate tracing` (its `#[macro_use]` or rename reaches the macros);
- an `#[instrument]` attribute.

Types such as `tracing::Level` or `tracing::Subscriber` stay allowed: tests
use them to capture the sink's output. Comments and string literals are
ignored.

Usage, from the repository root: check-no-tracing-macros.py [FILE ...]
With no FILE it scans every `src/**/*.rs`; given files outside `src/`, or the
sink itself, are skipped.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

EXEMPT = frozenset({"src/telemetry.rs"})

# Leaf names that resolve to a tracing macro when imported.
MACRO_NAMES = frozenset(
    {
        "event",
        "span",
        "trace",
        "debug",
        "info",
        "warn",
        "error",
        "trace_span",
        "debug_span",
        "info_span",
        "warn_span",
        "error_span",
        "enabled",
        "event_enabled",
        "span_enabled",
        "instrument",
    }
)

MACRO_PATH = re.compile(
    r"(?<![\w:])(?:::\s*)?tracing\s*::\s*(?:[A-Za-z_]\w*\s*::\s*)*([A-Za-z_]\w*)\s*!(?!=)"
)
USE_DECL = re.compile(r"(?<![\w:])use\s+(?:::\s*)?tracing\b([^;]*);")
EXTERN_CRATE = re.compile(r"(?<![\w:])extern\s+crate\s+tracing\b")
ATTRIBUTE_OPEN = re.compile(r"#\s*!?\s*\[")
IDENTIFIER = re.compile(r"[A-Za-z_]\w*")


def _blank(ch: str) -> str:
    return "\n" if ch == "\n" else " "


def _raw_string_opener(text: str, offset: int) -> tuple[int, str] | None:
    if offset > 0 and (text[offset - 1].isalnum() or text[offset - 1] == "_"):
        return None
    if text.startswith("r", offset):
        prefix_len = 1
    elif text.startswith(("br", "cr"), offset):
        prefix_len = 2
    else:
        return None
    cursor = offset + prefix_len
    while cursor < len(text) and text[cursor] == "#":
        cursor += 1
    if cursor >= len(text) or text[cursor] != '"':
        return None
    hashes = cursor - offset - prefix_len
    return cursor - offset + 1, '"' + ("#" * hashes)


def _char_literal_end(text: str, offset: int) -> int | None:
    """Return the end of a char literal opening at `offset`, or None.

    A lifetime or label (`'a`, `'static`) has no closing quote after one
    character, so it is not a char literal.
    """
    cursor = offset + 1
    if cursor >= len(text) or text[cursor] in "\r\n":
        return None
    if text[cursor] == "\\":
        cursor += 1
        if cursor >= len(text) or text[cursor] in "\r\n":
            return None
        if text[cursor] == "u" and cursor + 1 < len(text) and text[cursor + 1] == "{":
            cursor += 2
            while cursor < len(text) and text[cursor] not in "}\r\n":
                cursor += 1
            if cursor >= len(text) or text[cursor] != "}":
                return None
        cursor += 1
    else:
        cursor += 1
    if cursor < len(text) and text[cursor] == "'":
        return cursor + 1
    return None


def blank_comments_and_strings(text: str) -> str:
    """Blank Rust comments, string and char literals, preserving offsets."""
    out: list[str] = []
    cursor = 0
    text_len = len(text)

    def copy_blanked(end: int) -> None:
        nonlocal cursor
        while cursor < end:
            out.append(_blank(text[cursor]))
            cursor += 1

    while cursor < text_len:
        ch = text[cursor]
        next_ch = text[cursor + 1] if cursor + 1 < text_len else ""

        if ch == "/" and next_ch == "/":
            end = text.find("\n", cursor)
            copy_blanked(text_len if end == -1 else end)
            continue

        if ch == "/" and next_ch == "*":
            depth = 0
            while cursor < text_len:
                if text.startswith("/*", cursor):
                    depth += 1
                    copy_blanked(cursor + 2)
                elif text.startswith("*/", cursor):
                    depth -= 1
                    copy_blanked(cursor + 2)
                    if depth == 0:
                        break
                else:
                    copy_blanked(cursor + 1)
            continue

        if ch == "b" and next_ch == "'":
            end_or_none = _char_literal_end(text, cursor + 1)
            if end_or_none is not None:
                copy_blanked(end_or_none)
                continue

        if ch == "'":
            end_or_none = _char_literal_end(text, cursor)
            if end_or_none is not None:
                copy_blanked(end_or_none)
                continue

        raw_opener = _raw_string_opener(text, cursor)
        if raw_opener is not None:
            opener_len, closer = raw_opener
            copy_blanked(cursor + opener_len)
            end = text.find(closer, cursor)
            copy_blanked(text_len if end == -1 else end + len(closer))
            continue

        if ch in ("b", "c") and next_ch == '"':
            copy_blanked(cursor + 1)
            ch = '"'

        if ch == '"':
            copy_blanked(cursor + 1)
            while cursor < text_len and text[cursor] != '"':
                copy_blanked(min(cursor + (2 if text[cursor] == "\\" else 1), text_len))
            copy_blanked(min(cursor + 1, text_len))
            continue

        out.append(ch)
        cursor += 1

    return "".join(out)


def _attribute_body(masked: str, open_end: int) -> str:
    """Return the text of an attribute from just past its `[` to its `]`."""
    depth = 1
    cursor = open_end
    while cursor < len(masked) and depth > 0:
        if masked[cursor] == "[":
            depth += 1
        elif masked[cursor] == "]":
            depth -= 1
        cursor += 1
    return masked[open_end:cursor]


def _use_reaches_a_macro(tree: str) -> str | None:
    """Describe how a `use tracing...` tree reaches a macro, or return None."""
    if "*" in tree:
        return "a glob import from tracing"
    if re.match(r"\s*as\b", tree) or re.search(r"\bself\s+as\b", tree):
        return "a rename of the tracing crate"
    for match in IDENTIFIER.finditer(tree):
        name = match.group(0)
        if name not in MACRO_NAMES:
            continue
        before = tree[: match.start()].rstrip()
        after = tree[match.end() :].lstrip()
        if re.search(r"\bas$", before) or after.startswith("::"):
            continue  # An alias, or a module on the path to other items.
        return f"an import of the tracing macro `{name}!`"
    return None


def find_violations(text: str) -> list[tuple[int, str]]:
    """Return `(line, message)` for each tracing macro use in Rust source."""
    masked = blank_comments_and_strings(text)
    found: list[tuple[int, str]] = []

    def line_of(offset: int) -> int:
        return masked.count("\n", 0, offset) + 1

    for match in MACRO_PATH.finditer(masked):
        found.append((match.start(), f"a `tracing::{match.group(1)}!` call"))
    for match in USE_DECL.finditer(masked):
        reason = _use_reaches_a_macro(match.group(1))
        if reason is not None:
            found.append((match.start(), reason))
    for match in EXTERN_CRATE.finditer(masked):
        found.append((match.start(), "`extern crate tracing`"))
    for match in ATTRIBUTE_OPEN.finditer(masked):
        if re.search(r"\binstrument\b", _attribute_body(masked, match.end())):
            found.append((match.start(), "an `#[instrument]` attribute"))

    found.sort()
    return [(line_of(offset), message) for offset, message in found]


def _relative(path: Path, repo_root: Path) -> str | None:
    try:
        return path.resolve().relative_to(repo_root.resolve()).as_posix()
    except (OSError, ValueError):
        return None


def _selected(relative: str | None) -> bool:
    return (
        relative is not None
        and relative.startswith("src/")
        and relative.endswith(".rs")
        and relative not in EXEMPT
    )


def select_paths(argv: list[str], repo_root: Path) -> list[Path]:
    """Return the `src/**/*.rs` files to scan, without the exempt sink."""
    if not argv:
        candidates = sorted((repo_root / "src").rglob("*.rs"))
    else:
        candidates = [
            path if path.is_absolute() else repo_root / path for path in map(Path, argv)
        ]
    selected: list[Path] = []
    for path in candidates:
        relative = _relative(path, repo_root)
        if relative is not None and _selected(relative) and path.is_file():
            selected.append(repo_root / relative)
    return selected


def main(argv: list[str] | None = None) -> int:
    """Scan the selected files and report every tracing macro use."""
    repo_root = Path.cwd()
    errors: list[str] = []
    for path in select_paths(sys.argv[1:] if argv is None else argv, repo_root):
        relative = path.relative_to(repo_root).as_posix()
        for line, message in find_violations(path.read_text(encoding="utf-8")):
            errors.append(f"{relative}:{line}: {message}")

    if errors:
        print(
            "ERROR: tracing macros are banned in src/ outside src/telemetry.rs "
            "(#1047, #1065). Emit a SessionMetrics/PeerMetrics counter, a "
            "FortressEvent or report_violation! instead:",
            file=sys.stderr,
        )
        for error in errors:
            print(f"  {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
