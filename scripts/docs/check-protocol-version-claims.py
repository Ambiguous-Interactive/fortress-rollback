#!/usr/bin/env python3
"""Fail when current-facing documentation names a non-current wire protocol version.

The wire protocol has one active version (`PROTOCOL_VERSION` in `src/lib.rs`).
Historical documents may describe older releases, but a current-tense claim such
as "Each protocol-v2 sync request ..." must always name the active version. The
patterns below intentionally match only those current-tense phrasings; the
migration guide's historical wording ("protocol-v1 prefix") is not matched and
stays valid.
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
# docs/ and wiki/; add a pattern when a new current-tense claim is introduced.
CLAIM_PATTERNS = (
    re.compile(r"\bEach protocol-v(?P<version>\d+) sync request and reply\b"),
    re.compile(r"\bProtocol-v(?P<version>\d+) framing rejects\b"),
    re.compile(r"\bprotocol-v(?P<version>\d+) prelude\b"),
    re.compile(r"\bpart of protocol-v(?P<version>\d+)'s\b"),
    re.compile(r"\bfixed protocol-v(?P<version>\d+) handshake\b"),
    re.compile(r"\bdeterministic protocol-v(?P<version>\d+) message format\b"),
    re.compile(r"\bThe protocol-v(?P<version>\d+) graceful-removal implementation\b"),
    re.compile(r"\bof every v(?P<version>\d+) build\b"),
    re.compile(r"\bV(?P<version>\d+) accepts exactly version (?P=version)\b"),
    re.compile(r"\bdeferred in protocol v(?P<version>\d+)\b"),
    re.compile(r"\bimplemented by protocol v(?P<version>\d+)\b"),
    re.compile(r"\bThe v(?P<version>\d+) handshake compares\b"),
    re.compile(r"\bnot part of v(?P<version>\d+)\.(?=\s|$)"),
    re.compile(r"\b[Pp]rotocol-v(?P<version>\d+) connection ID\b"),
)

SCAN_GLOBS = ("docs/**/*.md", "wiki/**/*.md", "README.md")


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
    """Yield tracked documentation files in stable order."""
    seen: set[Path] = set()
    for pattern in SCAN_GLOBS:
        for path in sorted(repo_root.glob(pattern)):
            if path.is_file() and path not in seen:
                seen.add(path)
                yield path


def find_claims(text: str, current_version: int) -> list[tuple[int, str, int]]:
    """Return `(line_number, line, claimed_version)` for stale current claims."""
    stale: list[tuple[int, str, int]] = []
    seen: set[tuple[int, int]] = set()
    for line_number, line in enumerate(text.splitlines(), start=1):
        for pattern in CLAIM_PATTERNS:
            for match in pattern.finditer(line):
                claimed = int(match.group("version"))
                key = (line_number, claimed)
                if claimed != current_version and key not in seen:
                    seen.add(key)
                    stale.append((line_number, line.strip(), claimed))
    return stale


def check(repo_root: Path) -> int:
    """Validate every current-facing claim, returning a process exit code."""
    current_version = read_protocol_version(repo_root)
    violations = 0
    for path in iter_doc_files(repo_root):
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as error:
            print(f"error: cannot read {path}: {error}", file=sys.stderr)
            return 2
        for line_number, line, claimed in find_claims(text, current_version):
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
        f"({len(list(iter_doc_files(repo_root)))} documentation file(s) checked)."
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
