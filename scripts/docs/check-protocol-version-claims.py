#!/usr/bin/env python3
"""Fail when current-facing documentation names a non-current wire protocol version.

The wire protocol has one active version (`PROTOCOL_VERSION` in `src/lib.rs`).
Historical documents may describe older releases, but a current-tense claim such
as "Each protocol-v2 sync request ..." must always name the active version. The
patterns below intentionally match only those current-tense phrasings; the
migration guide's historical wording ("protocol-v1 prefix") is not matched and
stays valid. Released wire/serialization fixtures are excluded because their
module docs name the release they pin.
"""

from __future__ import annotations

import argparse
import re
import sys
from collections.abc import Iterable
from pathlib import Path

VERSION_RE = re.compile(r"(?m)^pub const PROTOCOL_VERSION: u8 = (?P<version>\d+);$")

# Each pattern captures every protocol version number that the sentence asserts
# as the live contract. Keep this list aligned with the current-facing claims in
# docs/; add a pattern when a new current-tense claim is introduced.
DIAGRAM_VERSION_PATTERN = re.compile(r"\bversion: u8<br/>\(exactly (?P<version>\d+)\)")

CLAIM_PATTERNS = (
    re.compile(r"\bEach protocol-v(?P<version>\d+) sync request and reply\b"),
    re.compile(r"\bProtocol-v(?P<version>\d+) framing rejects\b"),
    re.compile(r"\bprotocol-v(?P<version>\d+) prelude\b"),
    re.compile(r"\bpart of protocol-v(?P<version>\d+)'s\b"),
    re.compile(r"\bfixed protocol-v(?P<version>\d+) handshake\b"),
    re.compile(r"\bdeterministic protocol-v(?P<version>\d+) message format\b"),
    re.compile(r"\bThe protocol-v(?P<version>\d+) graceful-removal implementation\b"),
    re.compile(r"\bof every v(?P<version>\d+) build\b"),
    re.compile(r"\bV(?P<version>\d+) accepts exactly version (?P<accepted>\d+)\b"),
    re.compile(r"\bdeferred in protocol v(?P<version>\d+)\b"),
    re.compile(r"\bimplemented by protocol v(?P<version>\d+)\b"),
    re.compile(r"\bThe v(?P<version>\d+) handshake compares\b"),
    re.compile(r"\bnot part of v(?P<version>\d+)\b"),
    re.compile(r"\b[Pp]rotocol-v(?P<version>\d+) connection ID\b"),
    re.compile(r"\bconforming v(?P<version>\d+) sessions\b"),
    DIAGRAM_VERSION_PATTERN,
    re.compile(r"\bprotocol-v(?P<version>\d+) bytes\b"),
)

# Some claims are authoritative only on the page that describes the live wire
# contract. The message-diagram label is not a current claim on a historical
# page (for example a future migration example), so scanning it there would be
# a false positive.
PATTERN_SCOPES: dict[re.Pattern[str], frozenset[str]] = {
    DIAGRAM_VERSION_PATTERN: frozenset({"docs/architecture.md"}),
}

SCAN_GLOBS = ("docs/**/*.md", "src/**/*.rs", "README.md")

# Released wire and serialization fixtures are historical by definition; their
# module docs name the release they pin and must not be rewritten.
EXCLUDED_PATHS = {
    "src/network/wire_golden_v1.rs",
    "src/network/wire_golden_v2.rs",
    "src/network/wire_golden_v3.rs",
    "src/network/wire_golden_v4.rs",
    "src/network/wire_golden_v5.rs",
    "src/network/wire_golden_legacy_0_9.rs",
    "src/serialization_golden_bincode_2_0_1.rs",
}


def repo_root_from_script() -> Path:
    """Return the repository root for a script under scripts/docs/."""
    return Path(__file__).resolve().parents[2]


def read_protocol_version(repo_root: Path) -> int:
    """Read the single canonical `PROTOCOL_VERSION` declaration."""
    version_file = repo_root / "src" / "lib.rs"
    try:
        text = version_file.read_text(encoding="utf-8")
    except OSError as error:
        raise SystemExit(f"error: cannot read {version_file}: {error}") from error
    matches = VERSION_RE.findall(text)
    if len(matches) != 1:
        raise SystemExit(
            "error: src/lib.rs must contain exactly one literal "
            "`pub const PROTOCOL_VERSION: u8 = N;` declaration"
        )
    return int(matches[0])


def iter_doc_files(repo_root: Path) -> Iterable[Path]:
    """Yield tracked documentation and source files in stable order."""
    seen: set[Path] = set()
    for pattern in SCAN_GLOBS:
        for path in sorted(repo_root.glob(pattern)):
            if not path.is_file() or path in seen:
                continue
            if path.relative_to(repo_root).as_posix() in EXCLUDED_PATHS:
                continue
            seen.add(path)
            yield path


def _join_paragraph(lines: list[str], start_line: int) -> tuple[str, list[int]]:
    """Join one paragraph with single spaces and map every character to a line."""
    parts: list[str] = []
    line_map: list[int] = []
    for offset, raw_line in enumerate(lines):
        line = raw_line.strip()
        if not line:
            continue
        if parts:
            parts.append(" ")
            line_map.append(start_line + offset)
        parts.append(line)
        line_map.extend([start_line + offset] * len(line))
    return "".join(parts), line_map


# A necessary condition for every claim pattern. Each one needs `v` or `V`
# directly before a digit, which cannot straddle a joined line break, or the
# diagram's `(exactly N`, whose space a join can create from a line break. A
# paragraph without either cannot match, so it is skipped before it is joined.
_CLAIM_PREFILTER = re.compile(r"[vV]\d|\(exactly\s+\d")


def _paragraphs(text: str) -> Iterable[tuple[list[str], int]]:
    """Yield `(lines, start_line)` for each non-empty Markdown paragraph."""
    lines = text.splitlines()
    current: list[str] = []
    start_line = 0
    for line_number, line in enumerate(lines, start=1):
        if line.strip():
            if not current:
                start_line = line_number
            current.append(line)
            continue
        if current:
            yield current, start_line
            current = []
    if current:
        yield current, start_line


def _paragraph_windows(text: str) -> Iterable[tuple[str, list[int]]]:
    """Yield `(joined_text, line_map)` for each non-empty Markdown paragraph.

    Markdown soft-wraps prose at arbitrary widths, so a claim can span two
    source lines. Joining only within a paragraph preserves blank-line
    boundaries, which avoids matching unrelated sentences across sections.
    """
    for lines, start_line in _paragraphs(text):
        yield _join_paragraph(lines, start_line)


def find_claims(
    text: str, current_version: int, rel_path: str = ""
) -> list[tuple[int, str, int]]:
    """Return `(line_number, line, claimed_version)` for stale current claims."""
    lines = text.splitlines()
    stale: list[tuple[int, str, int]] = []
    seen: set[tuple[int, int]] = set()
    for paragraph, start_line in _paragraphs(text):
        if _CLAIM_PREFILTER.search("\n".join(paragraph)) is None:
            continue
        joined, line_map = _join_paragraph(paragraph, start_line)
        for pattern in CLAIM_PATTERNS:
            scope = PATTERN_SCOPES.get(pattern)
            if scope is not None and rel_path not in scope:
                continue
            for match in pattern.finditer(joined):
                claimed_values = {
                    int(value)
                    for name, value in match.groupdict().items()
                    if name in {"version", "accepted"} and value is not None
                }
                for claimed in claimed_values:
                    line_number = line_map[match.start()] if line_map else 1
                    key = (line_number, claimed)
                    if claimed == current_version or key in seen:
                        continue
                    seen.add(key)
                    source_line = (
                        lines[line_number - 1].strip()
                        if 0 < line_number <= len(lines)
                        else joined.strip()
                    )
                    stale.append((line_number, source_line, claimed))
    return stale


def check(repo_root: Path) -> int:
    """Validate every current-facing claim, returning a process exit code."""
    current_version = read_protocol_version(repo_root)
    violations = 0
    files = list(iter_doc_files(repo_root))
    for path in files:
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as error:
            print(f"error: cannot read {path}: {error}", file=sys.stderr)
            return 2
        for line_number, line, claimed in find_claims(
            text, current_version, path.relative_to(repo_root).as_posix()
        ):
            rel_path = path.relative_to(repo_root)
            print(
                f"{rel_path}:{line_number}: current protocol is v{current_version}, "
                f"but the line claims v{claimed}"
            )
            print(f"  {line}")
            violations += 1

    if violations:
        print(
            f"\nFAILED: {violations} stale current-protocol claim(s). "
            "Update the sentence to the active wire version, or rewrite it as "
            "explicit release history.",
            file=sys.stderr,
        )
        return 1

    print(
        f"OK: current-facing protocol claims name v{current_version} "
        f"({len(files)} file(s) checked)."
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    """Run the checker."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=repo_root_from_script(),
        help="repository root (defaults to the checkout containing this script)",
    )
    args = parser.parse_args(argv)
    return check(args.repo_root.resolve())


if __name__ == "__main__":
    sys.exit(main())
