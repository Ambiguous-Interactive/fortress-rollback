#!/usr/bin/env python3
"""Report what the published crate costs, and prove that a comment change left the code alone.

Usage:
  crate_size.py report [--base REF] [--top N]
  crate_size.py same-tokens OLD NEW
  crate_size.py same-tokens --base REF [FILE ...]

`report` packs the working tree and prints the packed size and the files with the most comments.
It only reports: there is no limit. `same-tokens` fails when two versions of a Rust file differ in
more than comments and whitespace. A doc comment counts as a comment, so run the doctests as well.
"""

from __future__ import annotations

import argparse
import io
import re
import subprocess
import sys
import tarfile
import tempfile
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]

_LEXEME = re.compile(
    r"""
    (?P<line_comment>//[^\n]*)
  | (?P<block_comment>/\*)
  | (?P<raw>(?:b|c)?r(?P<hashes>\#*)".*?"(?P=hashes)\w*)
  | (?P<open_raw>(?:b|c)?r\#*")
  | (?P<string>(?:b|c)?"(?:\\.|[^"\\])*"\w*)
  | (?P<char>b?'(?:\\(?:x..|u\{[^}]*\}|.)|[^'\\])'\w*)
  | (?P<lifetime>'\w+)
  | (?P<number>\d\w*(?:\.\d\w*|\.(?![\w.]))?(?:(?<=[eE])[-+]\d\w*)?)
  | (?P<word>r\#\w+|\w+)
  | (?P<space>\s+)
  | (?P<punctuation>(?:(?!//|/\*)[-+*/%^&|<>=!~?@\#$:;,.])+)
  | (?P<other>[^"])
    """,
    re.DOTALL | re.VERBOSE,
)
_BLOCK_EDGE = re.compile(r"/\*|\*/")


class LexError(ValueError):
    """The text is not Rust that this lexer can split."""


def _block_comment_end(source: str, start: int) -> int:
    depth = 0
    for edge in _BLOCK_EDGE.finditer(source, start):
        depth += 1 if edge.group() == "/*" else -1
        if depth == 0:
            return edge.end()
    raise LexError(f"unterminated block comment at offset {start}")


def split(source: str) -> tuple[list[str], list[str]]:
    """Split Rust source into its code tokens and its comments."""
    tokens: list[str] = []
    comments: list[str] = []
    position = 0
    while position < len(source):
        match = _LEXEME.match(source, position)
        if match is None or match["open_raw"]:
            raise LexError(f"unterminated string at offset {position}")
        end = match.end()
        if match["block_comment"]:
            end = _block_comment_end(source, position)
            comments.append(source[position:end])
        elif match["line_comment"]:
            comments.append(match.group())
        elif not match["space"]:
            tokens.append(match.group())
        position = end
    return tokens, comments


def first_difference(old: str, new: str) -> str | None:
    """Describe the first code token that differs, or return None."""
    before, after = split(old)[0], split(new)[0]
    if before == after:
        return None
    index = next(
        (i for i, (a, b) in enumerate(zip(before, after)) if a != b),
        min(len(before), len(after)),
    )
    window = slice(max(index - 4, 0), index + 5)
    return f"token {index}: {' '.join(before[window])!r} became {' '.join(after[window])!r}"


@dataclass(frozen=True)
class CrateSize:
    """Measured size of one packed crate."""

    packed: int
    unpacked: int
    files: int
    comments: dict[str, int]


def measure_archive(archive: bytes) -> CrateSize:
    """Measure a `.crate` archive, so that only shipped files count."""
    unpacked = files = 0
    comments: dict[str, int] = {}
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as crate:
        for member in crate:
            stream = crate.extractfile(member)
            if stream is None:
                continue
            data = stream.read()
            unpacked += len(data)
            files += 1
            if member.name.endswith(".rs"):
                path = member.name.partition("/")[2]
                texts = split(data.decode("utf-8"))[1]
                comments[path] = sum(len(text.encode("utf-8")) for text in texts)
    return CrateSize(len(archive), unpacked, files, comments)


def pack(root: Path) -> CrateSize:
    """Pack the crate at `root` without building it, and measure the result."""
    with tempfile.TemporaryDirectory(prefix="crate-size-") as target:
        subprocess.run(  # noqa: S603 - fixed arguments, no shell
            ["cargo", "package", "--quiet", "--no-verify", "--allow-dirty"]
            + ["--target-dir", target],
            cwd=root,
            check=True,
        )
        (archive,) = Path(target, "package").glob("*.crate")
        return measure_archive(archive.read_bytes())


def _git(*args: str) -> str:
    return subprocess.run(  # noqa: S603 - fixed arguments, no shell
        ["git", *args],  # noqa: S607
        cwd=REPO_ROOT,
        check=True,
        capture_output=True,
    ).stdout.decode("utf-8")


def _read(path: Path) -> str:
    # Unlike read_text(), this keeps carriage returns, as _git() does.
    return path.read_bytes().decode("utf-8")


def pack_revision(revision: str) -> CrateSize:
    """Pack the crate as committed at `revision`."""
    with tempfile.TemporaryDirectory(prefix="crate-size-base-") as directory:
        tree = Path(directory, "tree")
        _git("worktree", "add", "--quiet", "--detach", str(tree), revision)
        try:
            return pack(tree)
        finally:
            _git("worktree", "remove", "--force", str(tree))


def report(base: str | None, top: int) -> int:
    """Print the size of the working tree, next to `base` when given."""
    now = pack(REPO_ROOT)
    before = pack_revision(base) if base else None

    def line(name: str, value: int, old: int | None) -> str:
        change = "" if old is None else f"  (was {old:,}, {value - old:+,})"
        return f"{name}={value:,}{change}"

    print(line("packed_bytes", now.packed, before.packed if before else None))
    print(line("unpacked_bytes", now.unpacked, before.unpacked if before else None))
    print(line("files", now.files, before.files if before else None))
    total = sum(now.comments.values())
    old_total = sum(before.comments.values()) if before else None
    print(line("comment_bytes", total, old_total))
    for path in sorted(now.comments, key=lambda name: (-now.comments[name], name))[:top]:
        old = before.comments.get(path, 0) if before else None
        print(line(f"  {path}", now.comments[path], old))
    return 0


def _changed_rust_files(base: str) -> list[str]:
    # With -z Git neither quotes nor escapes a path.
    diff = _git("diff", "-z", "--name-status", "--no-renames", base, "--", "*.rs")
    fields = diff.split("\0")
    changes = list(zip(fields[::2], fields[1::2]))
    untracked = _git("ls-files", "-z", "--others", "--exclude-standard", "--", "*.rs")
    moved = [name for status, name in changes if status != "M"]
    moved += [name for name in untracked.split("\0") if name]
    if moved:
        raise LexError(f"added, deleted or renamed since {base}: {', '.join(moved)}")
    return [name for _, name in changes]


def same_tokens(files: list[str], base: str | None) -> int:
    """Compare two files, or files of the working tree with `base`."""
    if base is None:
        old, new = files
        pairs = [(new, _read(Path(old)), _read(Path(new)))]
    else:
        names = files or _changed_rust_files(base)
        if not names:
            print(f"error: no Rust file differs from {base}", file=sys.stderr)
            return 2
        pairs = [
            (name, _git("show", f"{base}:{name}"), _read(REPO_ROOT / name))
            for name in names
        ]
    failed = False
    for name, old_text, new_text in pairs:
        difference = first_difference(old_text, new_text)
        failed |= difference is not None
        print(f"{name}: {difference or 'same code tokens'}")
    return int(failed)


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    commands = parser.add_subparsers(dest="command", required=True)
    size = commands.add_parser("report", help="print the packed size and most comments")
    size.add_argument("--base", metavar="REF", help="also pack REF and show the change")
    size.add_argument("--top", type=int, default=10, help="files to list (default 10)")
    tokens = commands.add_parser("same-tokens", help="compare code without comments")
    tokens.add_argument("--base", metavar="REF", help="compare the working tree with REF")
    tokens.add_argument("files", nargs="*", help="OLD NEW, or files to check with --base")
    args = parser.parse_args(argv)
    if args.command == "report":
        return report(args.base, args.top)
    if args.base is None and len(args.files) != 2:
        parser.error("same-tokens needs OLD and NEW, or --base REF")
    try:
        return same_tokens(args.files, args.base)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
