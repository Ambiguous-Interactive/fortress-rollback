#!/usr/bin/env python3
"""Derive bounds check for Fortress Rollback.

Flags `#[derive(Eq)]` on a public generic struct or enum whose generic bounds
do not require `Eq`. Deriving `Eq` adds an implicit `Eq` bound on every type
parameter, which can be stricter than the type needs and rules out types that
implement `PartialEq` but not `Eq`.

This is a single-process port of the former `check-derive-bounds.sh` (#889),
with the same detection rules:
- a derive starts on any line containing `#[derive(`. When that line has no
  `)`, the following lines are joined on until one has a `)`;
- the joined derive must contain `Eq` as a standalone token once every
  `PartialEq` is removed, and must not carry `derive-bounds:ok`;
- the type is the first `pub struct`/`pub enum` with `<` in the 5 lines after
  the derive;
- the bounds are the 15 lines after the derive, flattened onto one line. They
  pass with `Eq` inside a `<...>` group, with a `where` and an `Eq` token
  anywhere in the window, or with a `<name>: Config` bound.

A differential run against the bash script matched its output and exit code
before the script was removed. The port differs from the script only on unusual
input:
- it prints source text literally, where `echo -e` interpreted backslash
  escapes in it;
- identifier and whitespace classes are ASCII, as in the C locale;
- files are ordered by byte value rather than by the locale's collation;
- a `src` that is a symlink, and files grep treated as binary (a NUL byte), are
  checked rather than skipped;
- an unreadable entry, including a directory named `*.rs`, is reported as its
  own failure and the run continues, where the script stopped.

Usage:
    python3 scripts/ci/check-derive-bounds.py            # Check all Rust files
    python3 scripts/ci/check-derive-bounds.py --verbose  # Show all types checked
    python3 scripts/ci/check-derive-bounds.py --help     # Show help

Exit codes:
    0 - No issues found
    1 - Overly-strict derive bounds detected
"""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parents[2]

RED = "\x1b[0;31m"
GREEN = "\x1b[0;32m"
YELLOW = "\x1b[1;33m"
BLUE = "\x1b[0;34m"
NC = "\x1b[0m"

# POSIX `[[:space:]]` in the C locale, and ASCII `[[:alnum:]_]`: the bash
# checker matched with these classes, which Python's Unicode-aware `\s`/`\w`
# widen.
_SPACE_CHARS = " \t\n\v\f\r"
_SPACE = r"[ \t\n\v\f\r]"
_WORD = r"[A-Za-z0-9_]"

DERIVE_START = "#[derive("
SUPPRESSION = "derive-bounds:ok"
EQ_TOKEN_RE = re.compile(rf"(?<!{_WORD})Eq(?!{_WORD})")
PUB_GENERIC_TYPE_RE = re.compile(
    rf"{_SPACE}*pub{_SPACE}+(?:struct|enum){_SPACE}+({_WORD}+){_SPACE}*<"
)
INLINE_GENERICS_RE = re.compile(r"<[^>]*>")
WHERE_RE = re.compile(rf"(?:^|{_SPACE})where{_SPACE}")
CONFIG_BOUND_RE = re.compile(
    rf"(?:^|[^A-Za-z0-9_]){_WORD}+{_SPACE}*:{_SPACE}*Config(?:[^A-Za-z0-9_]|$)"
)
SPACE_RUN_RE = re.compile(rf"{_SPACE}+")

TYPE_WINDOW = 5
BOUNDS_WINDOW = 15
ANALYZED_BYTES = 200


def emit(text: str = "") -> None:
    """Write one output line, passing undecodable source bytes through."""
    sys.stdout.buffer.write(text.encode("utf-8", "surrogateescape") + b"\n")


def print_usage(program: str) -> None:
    """Print the help text."""
    for line in (
        f"Usage: {program} [options]",
        "",
        "Options:",
        "  --verbose  Show all types checked",
        "  --help     Show this help message",
        "",
        "Detects overly-strict derive bounds on generic types.",
        "Flags #[derive(Eq)] on public generic types whose bounds",
        "don't require Eq.",
    ):
        emit(line)


def source_lines(text: str) -> list[str]:
    """Split like grep and sed: on `\\n` only, keeping an unterminated last line."""
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()
    return lines


def sed_range(lines: list[str], first: int, last: int) -> list[str]:
    """Return what `sed -n 'first,lastp'` prints, with 1-based line numbers.

    Like sed, a range whose end is at or before its start prints the first
    line alone.
    """
    if first > len(lines):
        return []
    if last <= first:
        return [lines[first - 1]]
    return lines[first - 1 : last]


def captured(lines: list[str]) -> str:
    """Join lines the way `$(...)` captures them: trailing newlines dropped."""
    return "\n".join(lines).rstrip("\n")


def has_eq_token(text: str) -> bool:
    """Report whether `Eq` appears as a standalone token."""
    return EQ_TOKEN_RE.search(text) is not None


def collect_derives(lines: list[str], total_lines: int) -> list[tuple[int, int, str]]:
    """Return `(start, end, joined text)` for each derive with a standalone `Eq`."""
    derives: list[tuple[int, int, str]] = []
    for index, start_text in enumerate(lines):
        if DERIVE_START not in start_text:
            continue
        start = index + 1
        end = start
        text = start_text
        if ")" not in start_text:
            # Join following lines until one closes the derive. `wc -l` bounds
            # the scan, so an unterminated last line is never joined, and a
            # derive that never closes keeps its start line as its end.
            scan = start + 1
            while scan <= total_lines:
                next_line = lines[scan - 1]
                text = f"{text} {next_line}"
                if ")" in next_line:
                    end = scan
                    break
                scan += 1
        if has_eq_token(text.replace("PartialEq", "")):
            derives.append((start, end, text))
    return derives


def eq_bound_reason(flat_block: str) -> str | None:
    """Return why the flattened definition requires `Eq`, or None."""
    if any(has_eq_token(group) for group in INLINE_GENERICS_RE.findall(flat_block)):
        return "inline generic bound"
    if WHERE_RE.search(flat_block) and has_eq_token(flat_block):
        return "where-clause bound"
    if CONFIG_BOUND_RE.search(flat_block):
        return "Config trait bound"
    return None


def analyzed_bounds(flat_block: str) -> str:
    """Render the bounds the way `tr -s '[:space:]' ' ' | cut -c1-200` did."""
    squeezed = SPACE_RUN_RE.sub(" ", flat_block + "\n")
    raw = squeezed.encode("utf-8", "surrogateescape")[:ANALYZED_BYTES]
    return raw.decode("utf-8", "surrogateescape")


def check_file(path: Path, rel_path: str, verbose: bool) -> tuple[int, int]:
    """Check one Rust file and return `(issues, types checked)`."""
    text = path.read_bytes().decode("utf-8", "surrogateescape")
    lines = source_lines(text)
    total_lines = text.count("\n")
    issues = 0
    types_checked = 0
    for start, end, derive_text in collect_derives(lines, total_lines):
        if SUPPRESSION in derive_text:
            if verbose:
                emit(f"  {GREEN}SKIP{NC}: {rel_path}:{start} (suppressed via derive-bounds:ok)")
            continue

        following = sed_range(lines, end + 1, min(end + TYPE_WINDOW, total_lines))
        type_match = next(
            (match for match in map(PUB_GENERIC_TYPE_RE.match, following) if match), None
        )
        if type_match is None:
            if verbose:
                emit(f"  {GREEN}SKIP{NC}: {rel_path}:{start} (not a public generic type)")
            continue

        types_checked += 1
        type_line = type_match.string
        type_name = type_match.group(1)

        block = sed_range(lines, end + 1, min(end + BOUNDS_WINDOW, total_lines))
        flat_block = captured(block).replace("\n", " ") + " "
        reason = eq_bound_reason(flat_block)
        if reason is not None:
            if verbose:
                emit(
                    f"  {GREEN}OK{NC}: {rel_path}:{start} {type_name} "
                    f"(Eq bound present via {reason})"
                )
            continue

        issues += 1
        emit()
        emit(f"{RED}ERROR{NC}: {rel_path}:{start}")
        emit(f"  Type {YELLOW}{type_name}{NC} derives Eq but its generic bounds don't require Eq.")
        emit(f"  {BLUE}Derive line:{NC} {derive_text}")
        emit(f"  {BLUE}Type line:{NC}  {type_line.lstrip(_SPACE_CHARS)}")
        emit(f"  {BLUE}Analyzed bounds:{NC} {analyzed_bounds(flat_block)}")
        emit(f"  {BLUE}Fix:{NC} Remove Eq from the derive, or add Eq to the generic bounds.")
        emit("       Deriving Eq on a generic type adds an implicit Eq bound on all")
        emit("       type parameters, which may be stricter than necessary.")
    return issues, types_checked


def rust_files(root: Path) -> list[Path]:
    """List `src/**/*.rs` like `find src -name '*.rs' | sort` in the C locale.

    Like `find`, a directory whose name ends in `.rs` is listed too. Reading it
    fails, and the caller reports it.
    """
    src = root / "src"
    found: list[Path] = []
    for dirpath, dirnames, filenames in os.walk(src):
        for name in [*dirnames, *filenames]:
            if name.endswith(".rs"):
                found.append(Path(dirpath) / name)
    return sorted(found, key=lambda path: os.fsencode(path))


def main(argv: list[str]) -> int:
    """Run the check and return the exit code."""
    program = argv[0] if argv else "check-derive-bounds.py"
    verbose = False
    # Parse in order like the bash loop: `--help` exits at once, and an unknown
    # argument fails with status 1.
    for arg in argv[1:]:
        if arg == "--verbose":
            verbose = True
        elif arg == "--help":
            print_usage(program)
            return 0
        else:
            emit(f"Unknown argument: {arg}")
            print_usage(program)
            return 1

    emit("==========================================")
    emit(" Derive Bounds Check")
    emit("==========================================")
    emit()

    issues = 0
    unreadable = 0
    types_checked = 0
    for path in rust_files(PROJECT_ROOT):
        rel_path = path.relative_to(PROJECT_ROOT).as_posix()
        try:
            file_issues, file_types = check_file(path, rel_path, verbose)
        except OSError as error:
            # The bash script stopped with a failure when it could not read an
            # entry; report it and keep checking the rest.
            unreadable += 1
            emit()
            emit(f"{RED}ERROR{NC}: {rel_path}: cannot read: {error.strerror or error}")
            continue
        issues += file_issues
        types_checked += file_types

    emit()
    if issues == 0 and unreadable == 0:
        emit(f"{GREEN}SUCCESS: No overly-strict derive bounds found.{NC}")
        if types_checked > 0:
            emit(f"  ({types_checked} public generic type(s) with Eq checked)")
        return 0

    if issues > 0:
        emit(f"{RED}FAILED: {issues} type(s) have overly-strict derive bounds.{NC}")
        emit()
        emit("When a generic type derives Eq, it adds an implicit I: Eq bound.")
        emit("If the type's explicit bounds only require PartialEq, the Eq derive")
        emit("is overly strict and prevents use with PartialEq-only types.")
    if unreadable > 0:
        emit(f"{RED}FAILED: {unreadable} Rust source entry(ies) could not be read.{NC}")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
