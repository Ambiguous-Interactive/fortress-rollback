#!/usr/bin/env python3
"""Fail when the committed wiki/ mirror drifts from the docs/ source.

This mirrors the CI ``Script Tests & Wiki Dry-Run`` job locally:

1. Regenerate the wiki into a temporary directory with ``sync-wiki.py``.
2. Validate the generated output with ``validate-wiki-output.py``.
3. Compare the generated tree with the committed ``wiki/`` byte for byte.

The CI job does the same steps with ``diff -rq``; this script stays portable
(no ``diff`` binary) so the agent preflight can run it on Windows as well.

Usage:
    python scripts/docs/check-wiki-sync.py
    python scripts/docs/check-wiki-sync.py --docs-dir docs --wiki-dir wiki
"""

from __future__ import annotations

import argparse
import difflib
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

# Keep diagnostics bounded: CI prints the first 240 diff lines, and the agent
# preflight captures this output in its own report.
MAX_DIFF_LINES = 240
MAX_DIFF_FILES = 5
# Cap each missing/stale/unexpected path list so a large drift stays readable.
MAX_LISTED_PATHS = 20
# Generator/validator logs can be long; show only the tail on failure.
MAX_CAPTURED_LINES = 40

SYNC_REMEDY = (
    "Committed wiki/ is out of sync with docs/. "
    "Run 'python scripts/docs/sync-wiki.py' and commit the regenerated wiki/."
)


@dataclass(frozen=True)
class TreeDiff:
    """Relative paths that differ between the committed and generated trees."""

    missing: tuple[str, ...]
    extra: tuple[str, ...]
    stale: tuple[str, ...]

    @property
    def has_drift(self) -> bool:
        """Return True when any file path or content differs."""
        return bool(self.missing or self.extra or self.stale)

    @property
    def count(self) -> int:
        """Return the number of differing files."""
        return len(self.missing) + len(self.extra) + len(self.stale)


def repo_root_from_script() -> Path:
    """Return the repository root based on this script location."""
    return Path(__file__).resolve().parents[2]


def relative_files(root: Path) -> set[str]:
    """Return POSIX-relative file paths under ``root``, ignoring .git."""
    if not root.is_dir():
        return set()
    return {
        path.relative_to(root).as_posix()
        for path in root.rglob("*")
        if path.is_file() and ".git" not in path.relative_to(root).parts
    }


def read_bytes(path: Path) -> bytes | None:
    """Read file bytes, returning None when the file cannot be read."""
    try:
        return path.read_bytes()
    except OSError:
        return None


def compare_trees(committed: Path, generated: Path) -> TreeDiff:
    """Return path- and content-level differences between two trees.

    A file that cannot be read in either tree counts as stale: an unreadable
    mirror must never be reported as in sync.
    """
    committed_files = relative_files(committed)
    generated_files = relative_files(generated)
    missing = sorted(generated_files - committed_files)
    extra = sorted(committed_files - generated_files)
    stale: list[str] = []
    for path in sorted(committed_files & generated_files):
        before = read_bytes(committed / path)
        after = read_bytes(generated / path)
        if before is None or after is None or before != after:
            stale.append(path)
    return TreeDiff(missing=tuple(missing), extra=tuple(extra), stale=tuple(stale))


def _decode(data: bytes) -> list[str]:
    return data.decode("utf-8", errors="replace").splitlines(keepends=True)


def _append_path_list(lines: list[str], label: str, paths: tuple[str, ...]) -> None:
    for path in paths[:MAX_LISTED_PATHS]:
        lines.append(f"  {label}: wiki/{path}")
    remaining = len(paths) - MAX_LISTED_PATHS
    if remaining > 0:
        lines.append(f"  ... and {remaining} more {label}")


def format_diff(committed: Path, generated: Path, diff: TreeDiff) -> str:
    """Render a bounded, human-readable report of a tree difference."""
    lines: list[str] = [
        "Wiki mirror drift detected "
        f"({len(diff.stale)} stale, {len(diff.missing)} missing, "
        f"{len(diff.extra)} unexpected):"
    ]
    _append_path_list(lines, "stale", diff.stale)
    _append_path_list(lines, "missing", diff.missing)
    _append_path_list(lines, "unexpected", diff.extra)

    remaining = MAX_DIFF_LINES
    truncated = len(diff.stale) > MAX_DIFF_FILES
    for path in diff.stale[:MAX_DIFF_FILES]:
        before = read_bytes(committed / path)
        after = read_bytes(generated / path)
        if before is None or after is None:
            lines.append(f"  cannot read wiki/{path} or its generated counterpart")
            continue
        if remaining <= 0:
            truncated = True
            break
        chunk = list(
            difflib.unified_diff(
                _decode(before),
                _decode(after),
                fromfile=f"wiki/{path}",
                tofile=f"generated/{path}",
                n=2,
            )
        )
        if len(chunk) > remaining:
            truncated = True
        lines.extend(line.rstrip("\n") for line in chunk[:remaining])
        remaining -= min(len(chunk), remaining)

    if truncated:
        lines.append("  (diff truncated; rerun the sync command for the full change)")
    return "\n".join(lines)


def _tail(text: str) -> str:
    """Return a bounded tail of captured command output."""
    lines = text.strip().splitlines()
    if len(lines) <= MAX_CAPTURED_LINES:
        return "\n".join(lines)
    return "\n".join(["(output truncated)", *lines[-MAX_CAPTURED_LINES:]])


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    """Run one helper command and capture its output, never raising OSError."""
    try:
        return subprocess.run(  # noqa: S603 - fixed helper path, no shell
            command,
            cwd=cwd,
            check=False,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
        )
    except OSError as exc:
        return subprocess.CompletedProcess[str](
            args=command,
            returncode=1,
            stdout="",
            stderr=f"cannot run {command[0]}: {type(exc).__name__}",
        )


def check_wiki_sync(
    repo_root: Path,
    docs_dir: Path,
    wiki_dir: Path,
    assets_dir: Path,
    sync_script: Path,
    validator: Path,
) -> int:
    """Regenerate, validate, and compare the wiki mirror; return an exit code."""
    if not docs_dir.is_dir():
        print(f"Docs directory not found: {docs_dir}", file=sys.stderr)
        return 1
    if not sync_script.is_file():
        print(f"Wiki sync script not found: {sync_script}", file=sys.stderr)
        return 1
    if not validator.is_file():
        print(f"Wiki validator not found: {validator}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="fortress-wiki-sync-") as temporary:
        generated = Path(temporary) / "wiki"
        sync = run_command(
            [
                sys.executable,
                str(sync_script),
                "--source",
                str(docs_dir),
                "--dest",
                str(generated),
                "--assets",
                str(assets_dir),
            ],
            repo_root,
        )
        if sync.returncode != 0:
            print(
                "Wiki generation failed; sync-wiki.py exited "
                f"{sync.returncode}.",
                file=sys.stderr,
            )
            if sync.stdout.strip() or sync.stderr.strip():
                print(_tail(f"{sync.stdout}{sync.stderr}"), file=sys.stderr)
            print(
                "Fix the docs/ or generator error, then run "
                "'python scripts/docs/sync-wiki.py'.",
                file=sys.stderr,
            )
            return 1

        validate = run_command(
            [sys.executable, str(validator), "--wiki-dir", str(generated)],
            repo_root,
        )
        if validate.returncode != 0:
            print(
                "Generated wiki failed validation; "
                "validate-wiki-output.py exited "
                f"{validate.returncode}.",
                file=sys.stderr,
            )
            if validate.stdout.strip() or validate.stderr.strip():
                print(_tail(f"{validate.stdout}{validate.stderr}"), file=sys.stderr)
            print(
                "Fix the reported issue in docs/ or scripts/docs/sync-wiki.py, "
                "then run 'python scripts/docs/sync-wiki.py'.",
                file=sys.stderr,
            )
            return 1

        diff = compare_trees(wiki_dir, generated)
        if diff.has_drift:
            print(format_diff(wiki_dir, generated, diff), file=sys.stderr)
            print(SYNC_REMEDY, file=sys.stderr)
            return 1

        generated_count = len(relative_files(generated))
        print(
            f"Wiki mirror is in sync with docs/ ({generated_count} generated files)."
        )
        return 0


def resolve_path(repo_root: Path, value: Path) -> Path:
    """Resolve a CLI path against the repository root."""
    return value if value.is_absolute() else repo_root / value


def build_parser() -> argparse.ArgumentParser:
    """Build the argument parser."""
    parser = argparse.ArgumentParser(
        description=(
            "Fail when the committed wiki/ mirror differs from docs/ "
            "regenerated output."
        )
    )
    parser.add_argument(
        "--docs-dir",
        type=Path,
        default=Path("docs"),
        help="Docs source directory (default: docs)",
    )
    parser.add_argument(
        "--wiki-dir",
        type=Path,
        default=Path("wiki"),
        help="Committed wiki mirror directory (default: wiki)",
    )
    parser.add_argument(
        "--assets-dir",
        type=Path,
        default=Path("docs/assets"),
        help="Docs assets directory copied into the wiki (default: docs/assets)",
    )
    parser.add_argument(
        "--sync-script",
        type=Path,
        default=Path("scripts/docs/sync-wiki.py"),
        help="Wiki generator (default: scripts/docs/sync-wiki.py)",
    )
    parser.add_argument(
        "--validator",
        type=Path,
        default=Path("scripts/docs/validate-wiki-output.py"),
        help="Generated wiki validator (default: scripts/docs/validate-wiki-output.py)",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    """Entry point."""
    args = build_parser().parse_args(argv)
    repo_root = repo_root_from_script()
    return check_wiki_sync(
        repo_root=repo_root,
        docs_dir=resolve_path(repo_root, args.docs_dir),
        wiki_dir=resolve_path(repo_root, args.wiki_dir),
        assets_dir=resolve_path(repo_root, args.assets_dir),
        sync_script=resolve_path(repo_root, args.sync_script),
        validator=resolve_path(repo_root, args.validator),
    )


if __name__ == "__main__":
    sys.exit(main())
