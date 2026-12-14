#!/usr/bin/env python3
"""Fail on tracing macros in `src/` outside the telemetry sink (#1065).

The library reports conditions through structured telemetry that consumers can
act on: `SessionMetrics`/`PeerMetrics` counters, `FortressEvent`s and
`report_violation!` (see docs/telemetry.md). #1047 bans the tracing level
macros (`trace!` through `error!`) with clippy's `disallowed-macros`, but
clippy cannot ban `tracing::event!`: the default `TracingObserver` sink in
`src/telemetry.rs` calls it, and clippy ignores a scoped `#[allow]` on tracing
expansions. This check closes the gap. A file in `src/` may not contain:

- a tracing macro invocation (`event!`, `span!`, `*_span!`, `enabled!`, ...),
  wherever `tracing` sits in the path (`crate::tracing::event!`,
  `$crate::__private::tracing::span!`);
- a `use` that imports a tracing macro, globs the tracing crate root, or
  renames the crate;
- an `extern crate tracing` (its `#[macro_use]` or rename reaches the macros);
- an `#[instrument]` attribute (also inside `cfg_attr`).

The root `Cargo.toml` may not rename the tracing dependency in any dependency
table (`trace_api = { package = "tracing" }`), which would hide calls behind
another crate name. The manifest is parsed as TOML, so quoted keys, dotted keys
and escaped values are read as Cargo reads them. Selection is by the path as
given, and the whole-tree scan follows directory symlinks (once per real
directory, by its real path when that lies under `src/`), so a file linked under `src/` is scanned
wherever it lives; an unreadable directory fails the check. Pre-commit passes
only changed `.rs` files, so a new directory symlink is caught by the
whole-tree run in CI.

Out of scope: a local wrapper crate that re-exports tracing
(`pub use tracing::*;`) would let `wrapper::event!` through. Adding one is a
new path or workspace dependency in `Cargo.toml`, which review sees.

The sink, `src/telemetry.rs`, may call `tracing::event!` and nothing else.
Types such as `tracing::Level` or `tracing::Subscriber` stay allowed: tests
use them to capture the sink's output. Comments, string and char literals are
ignored.

Usage, from the repository root: check-no-tracing-macros.py [FILE ...]
With no FILE it scans every `src/**/*.rs`; given files outside `src/` are
skipped. Run elsewhere, it fails rather than scan nothing.
"""

from __future__ import annotations

import os
import re
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import Optional

try:
    import tomllib  # type: ignore[import-not-found]
except ImportError:  # Python < 3.11
    import tomli as tomllib

EVENT_CALL = "a `tracing::event!` call"
# The default TracingObserver sink is the one place a tracing macro may run.
ALLOWED_IN = {"src/telemetry.rs": frozenset({EVENT_CALL})}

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

# `tracing` at any position in a macro path, so a `crate::`, `super::` or
# `$crate::` prefix cannot hide it; `my_tracing::` and `tracing_subscriber::`
# are other names. Raw identifiers (`r#event`) are matched too.
# Identifiers may be Unicode: `[^\W\d]` is a letter or underscore.
MACRO_PATH = re.compile(
    r"(?<!\w)tracing\s*::\s*(?:(?:r#)?[^\W\d]\w*\s*::\s*)*(?:r#)?([^\W\d]\w*)\s*!(?!=)"
)
USE_DECL = re.compile(r"(?<![\w$])use\s+([^;]*);")
USE_TOKEN = re.compile(r"\s*(r#[^\W\d]\w*|\$?[^\W\d]\w*|::|[{},*])")
ATTRIBUTE_PATH = re.compile(
    r"\s*((?:::\s*)?(?:r#)?[^\W\d]\w*(?:\s*::\s*(?:r#)?[^\W\d]\w*)*)"
)
DEPENDENCY_TABLES = (
    "dependencies",
    "dev-dependencies",
    "dev_dependencies",
    "build-dependencies",
    "build_dependencies",
)
EXTERN_CRATE = re.compile(r"(?<!\w)extern\s+crate\s+(?:r#)?tracing\b")
ATTRIBUTE_OPEN = re.compile(r"#\s*!?\s*\[")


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
        elif text[cursor] == "x":
            cursor += 2  # `\xNN`: the `x` and the first of two hex digits.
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


def _closing(text: str, start: int) -> int:
    """Return the index just past the bracket that closes `text[start - 1]`."""
    depth = 1
    cursor = start
    while cursor < len(text) and depth > 0:
        if text[cursor] in "([{":
            depth += 1
        elif text[cursor] in ")]}":
            depth -= 1
        cursor += 1
    return cursor


def _split_top_level(text: str) -> list[str]:
    """Split `text` at the commas outside any brackets."""
    parts: list[str] = []
    depth = 0
    start = 0
    for index, ch in enumerate(text):
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        elif ch == "," and depth == 0:
            parts.append(text[start:index])
            start = index + 1
    parts.append(text[start:])
    return parts


def _attribute_paths(meta: str) -> list[str]:
    """Return the paths an attribute applies, looking inside `cfg_attr`.

    `#[doc = stringify!(instrument)]` applies `doc`; only a path such as
    `instrument` or `tracing::instrument` applies the tracing attribute.
    """
    match = ATTRIBUTE_PATH.match(meta)
    if match is None:
        return []
    path = re.sub(r"\s+|r#", "", match.group(1)).lstrip(":")
    paths = [path]
    rest = meta[match.end() :].lstrip()
    if path == "cfg_attr" and rest.startswith("("):
        arguments = rest[1 : _closing(rest, 1) - 1]
        for attribute in _split_top_level(arguments)[1:]:
            paths.extend(_attribute_paths(attribute))
    return paths


UsePath = tuple[tuple[str, ...], Optional[str], bool]


def _use_paths(tree: str) -> list[UsePath]:
    """Flatten a `use` tree into `(segments, alias, is_glob)` paths.

    `use a::{b, c::{self as d, *}}` gives `(a, b)`, `(a, c, self)` aliased
    `d`, and the glob `(a, c)`. Raw identifiers lose their `r#`. Input that is
    not a valid tree yields what parsed before the first unexpected lexeme.
    """
    tokens: list[str] = []
    cursor = 0
    while cursor < len(tree):
        match = USE_TOKEN.match(tree, cursor)
        if match is None:
            if tree[cursor:].strip():
                cursor += 1
                continue
            break
        lexeme = match.group(1)
        tokens.append(lexeme[2:] if lexeme.startswith("r#") else lexeme)
        cursor = match.end()

    position = 0

    def peek() -> str:
        return tokens[position] if position < len(tokens) else ""

    def parse(prefix: tuple[str, ...]) -> list[UsePath]:
        nonlocal position
        segments = prefix
        while position < len(tokens):
            lexeme = peek()
            if lexeme == "::":
                position += 1
            elif lexeme == "*":
                position += 1
                return [(segments, None, True)]
            elif lexeme == "{":
                position += 1
                paths: list[UsePath] = []
                while position < len(tokens) and peek() != "}":
                    paths.extend(parse(segments))
                    if peek() != ",":
                        break
                    position += 1
                position += 1
                return paths
            elif lexeme in (",", "}"):
                break
            else:
                position += 1
                segments = (*segments, lexeme)
                if (
                    peek() == "as"
                    and position + 1 < len(tokens)
                    and USE_TOKEN.fullmatch(tokens[position + 1]) is not None
                    and tokens[position + 1] not in ("::", "{", "}", ",", "*")
                ):
                    position += 2
                    return [(segments, tokens[position - 1], False)]
        return [(segments, None, False)] if len(segments) > len(prefix) else []

    return parse(())


def _use_reaches_a_macro(tree: str) -> str | None:
    """Describe how a `use` tree reaches a tracing macro, or return None.

    Tracing's macros live at its crate root, so only a leaf directly under
    `tracing` (not `tracing::field::debug`, a function) can name one, and a
    `{self}` import takes only the module (`tracing::span::{self}`).
    """
    for segments, alias, is_glob in _use_paths(tree):
        if "tracing" not in segments:
            continue
        under_root = list(segments[segments.index("tracing") + 1 :])
        module_only = bool(under_root) and under_root[-1] == "self"
        if module_only:
            under_root.pop()
        if not under_root:
            if is_glob:
                return "a glob import from the tracing crate root"
            if alias not in (None, "_"):
                return "a rename of the tracing crate"
        elif (
            len(under_root) == 1
            and under_root[0] in MACRO_NAMES
            and not module_only
            and not is_glob
        ):
            return f"an import of the tracing macro `{under_root[0]}!`"
    return None


def find_violations(text: str) -> list[tuple[int, str]]:
    """Return `(line, message)` for each tracing macro use in Rust source."""
    masked = blank_comments_and_strings(text)
    found: list[tuple[int, str]] = []

    def line_of(offset: int) -> int:
        return masked.count("\n", 0, offset) + 1

    for match in MACRO_PATH.finditer(masked):
        name = match.group(1)
        found.append((match.start(), EVENT_CALL if name == "event" else f"a `tracing::{name}!` call"))
    for match in USE_DECL.finditer(masked):
        reason = _use_reaches_a_macro(match.group(1))
        if reason is not None:
            found.append((match.start(), reason))
    for match in EXTERN_CRATE.finditer(masked):
        found.append((match.start(), "`extern crate tracing`"))
    for match in ATTRIBUTE_OPEN.finditer(masked):
        meta = masked[match.end() : _closing(masked, match.end()) - 1]
        if any(path.split("::")[-1] == "instrument" for path in _attribute_paths(meta)):
            found.append((match.start(), "an `#[instrument]` attribute"))

    found.sort()
    return [(line_of(offset), message) for offset, message in found]


def _dependency_tables(manifest: dict[str, object]) -> Iterator[tuple[str, object]]:
    """Yield `(name, table)` for every dependency table of a Cargo manifest."""
    for name in DEPENDENCY_TABLES:
        if name in manifest:
            yield name, manifest[name]
    targets = manifest.get("target")
    if isinstance(targets, dict):
        for cfg, target in targets.items():
            if isinstance(target, dict):
                for name in DEPENDENCY_TABLES:
                    if name in target:
                        yield f"target.{cfg}.{name}", target[name]
    workspace = manifest.get("workspace")
    if isinstance(workspace, dict) and "dependencies" in workspace:
        yield "workspace.dependencies", workspace["dependencies"]


def find_manifest_renames(text: str) -> list[str]:
    """Return `table.key` for each dependency that renames the tracing crate.

    Raises `tomllib.TOMLDecodeError` for a manifest that is not valid TOML.
    """
    manifest: dict[str, object] = tomllib.loads(text)
    renames: list[str] = []
    for table_name, table in _dependency_tables(manifest):
        if not isinstance(table, dict):
            continue
        for key, spec in table.items():
            if isinstance(spec, dict) and spec.get("package") == "tracing" and key != "tracing":
                renames.append(f"{table_name}.{key}")
    return renames


def _raise(error: OSError) -> None:
    raise error


def _iter_rust_files(src: Path) -> list[Path]:
    """Return every `.rs` file under `src`, following directory symlinks.

    The real tree is walked first, so a file reachable through a link is
    reported by its real path whenever that path lies under `src/`. A second
    walk follows links: it skips any alias of a directory in the real tree and
    visits each other real directory once, which also stops a symlink cycle.
    Raises `OSError` for a directory that cannot be read.
    """
    found: list[Path] = []
    real_tree: dict[str, str] = {}
    for directory, _subdirectories, files in os.walk(src, onerror=_raise):
        real_tree[os.path.realpath(directory)] = directory
        found.extend(Path(directory) / name for name in files if name.endswith(".rs"))

    visited: set[str] = set()
    for directory, subdirectories, files in os.walk(src, onerror=_raise, followlinks=True):
        real = os.path.realpath(directory)
        if real_tree.get(real, directory) != directory or real in visited:
            subdirectories[:] = []
            continue
        visited.add(real)
        subdirectories.sort()
        if real not in real_tree:
            found.extend(Path(directory) / name for name in files if name.endswith(".rs"))
    return sorted(found)


def _relative(path: Path, repo_root: Path) -> str | None:
    """Return `path` relative to the root, lexically and then resolved.

    The lexical form keeps a symlink under `src/` selected when its target
    lies elsewhere; the resolved form matches a path given through a link.
    """
    for candidate, root in (
        (os.path.normpath(path.absolute()), os.path.normpath(repo_root.absolute())),
        (os.path.realpath(path), os.path.realpath(repo_root)),
    ):
        try:
            return Path(candidate).relative_to(root).as_posix()
        except ValueError:
            continue
    return None


def _selected(relative: str | None) -> bool:
    return relative is not None and relative.startswith("src/") and relative.endswith(".rs")


def check_text(relative: str, text: str) -> list[tuple[int, str]]:
    """Return the findings for the file at `relative`, less its allowances."""
    allowed = ALLOWED_IN.get(relative, frozenset())
    return [(line, message) for line, message in find_violations(text) if message not in allowed]


def select_paths(argv: list[str], repo_root: Path) -> list[Path]:
    """Return the `src/**/*.rs` files to scan."""
    if not argv:
        candidates = _iter_rust_files(repo_root / "src")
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
    if not (repo_root / "src").is_dir():
        print(
            "ERROR: run check-no-tracing-macros.py from the repository root "
            f"(no src/ under {repo_root})",
            file=sys.stderr,
        )
        return 2
    errors: list[str] = []
    manifest = repo_root / "Cargo.toml"
    if manifest.is_file():
        try:
            renames = find_manifest_renames(manifest.read_text(encoding="utf-8"))
        except (tomllib.TOMLDecodeError, UnicodeDecodeError, OSError) as read_error:
            errors.append(f"Cargo.toml: not valid TOML ({read_error})")
        else:
            errors.extend(f"Cargo.toml: a renamed tracing dependency ({name})" for name in renames)
    try:
        paths = select_paths(sys.argv[1:] if argv is None else argv, repo_root)
    except OSError as walk_error:
        paths = []
        errors.append(f"src/: a directory cannot be read ({walk_error})")
    for path in paths:
        relative = path.relative_to(repo_root).as_posix()
        for line, message in check_text(relative, path.read_text(encoding="utf-8")):
            errors.append(f"{relative}:{line}: {message}")

    if errors:
        print(
            "ERROR: tracing macros are banned in src/; only the src/telemetry.rs "
            "sink may call tracing::event! (#1047, #1065). Emit a SessionMetrics/PeerMetrics counter, a "
            "FortressEvent or report_violation! instead:",
            file=sys.stderr,
        )
        for error in errors:
            print(f"  {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
