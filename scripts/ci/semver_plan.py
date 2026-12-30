#!/usr/bin/env python3
"""Decide whether a breaking change against the last release was planned (#1302).

The caller runs this if the API breaks with the last release. Main may hold such breaks
until the next release, if an entry under `[Unreleased]` names them: a `**Breaking:**`
entry, or any entry under `### Removed`. So:

- A release, which changes the version, must fit its version. Its break is an error.
- Without any such entry, the break is not planned.
- A change that adds or rewrites such an entry plans its break.
- Any other change must not break the API of its own base, and the caller compares them.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

UNRELEASED = re.compile(r"^## \[Unreleased\]\s*$(.*?)(?=^## \[|\Z)", re.M | re.S)
REMOVED = re.compile(r"^### Removed[ \t]*$(.*?)(?=^### |\Z)", re.M | re.S)
ENTRY = re.compile(r"^- .*(?:\n[ \t]+\S.*)*", re.M)
BREAKING = re.compile(r"^- \*\*Breaking:\*\*.*(?:\n[ \t]+\S.*)*", re.M)
VERSION = re.compile(r'^version = "([^"]+)"', re.M)
NO_COMMIT = "0" * 40


class UnplannedBreak(Exception):
    """The API break is an error, whatever the base of this change looks like."""


def breaking_entries(changelog: str) -> set[str]:
    """The planned breaking changes since the last release."""
    section = UNRELEASED.search(changelog)
    if section is None:
        raise ValueError("CHANGELOG.md has no [Unreleased] section")
    text = section.group(1)
    removed = "".join(REMOVED.findall(text))
    return {*BREAKING.findall(text), *ENTRY.findall(removed)}


def version(manifest: str) -> str:
    """The version of the package in `manifest`."""
    found = VERSION.search(manifest)
    if found is None:
        raise ValueError("Cargo.toml has no version")
    return found.group(1)


def is_planned(base: tuple[str, str], head: tuple[str, str]) -> bool:
    """Whether a change plans its break. Each side is its changelog and its `Cargo.toml`."""
    if version(base[1]) != version(head[1]):
        raise UnplannedBreak("The new version does not allow this API break.")
    entries = breaking_entries(head[0])
    if not entries:
        raise UnplannedBreak(
            "The API breaks, but [Unreleased] has no **Breaking:** entry."
        )
    return bool(entries - breaking_entries(base[0]))


def file_at(commit: str, path: str) -> str:
    """The text of `path` at `commit`."""
    result = subprocess.run(  # noqa: S603 - the commit is a checked SHA
        ["git", "show", f"{commit}:{path}"],  # noqa: S607
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise UnplannedBreak(f"Cannot read {path} at {commit}: {result.stderr.strip()}")
    return result.stdout


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="commit before this change")
    parser.add_argument("--github-output", type=Path, required=True)
    args = parser.parse_args()
    if args.base == NO_COMMIT or not re.fullmatch(r"[0-9a-f]{40}", args.base):
        print(f"::error::No commit to compare with: {args.base!r}", file=sys.stderr)
        return 1
    log, manifest = "CHANGELOG.md", "Cargo.toml"
    try:
        base = (file_at(args.base, log), file_at(args.base, manifest))
        head = (
            Path(log).read_text(encoding="utf-8"),
            Path(manifest).read_text(encoding="utf-8"),
        )
        planned = is_planned(base, head)
    except (UnplannedBreak, OSError, UnicodeDecodeError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    with args.github_output.open("a", encoding="utf-8") as output:
        output.write(f"planned={str(planned).lower()}\n")
    if planned:
        print("This change adds or rewrites a **Breaking:** entry, so its break is planned.")
    else:
        print(f"No new or rewritten **Breaking:** entry. Comparing the API with {args.base}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
