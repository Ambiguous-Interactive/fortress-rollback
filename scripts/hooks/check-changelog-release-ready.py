#!/usr/bin/env python3
"""Check that [Unreleased] is a concise, structurally valid release delta."""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

_SCRIPT_ROOT = Path(__file__).resolve().parent.parent
if str(_SCRIPT_ROOT / "release") not in sys.path:
    sys.path.insert(0, str(_SCRIPT_ROOT / "release"))

import release_policy  # noqa: E402

try:
    import tomllib  # type: ignore[import-not-found]
except ImportError:  # Python < 3.11
    import tomli as tomllib

_UNRELEASED = re.compile(r"(?ms)^## \[Unreleased\]\s*\n(?P<body>.*?)(?=^## \[)")
_SUBSECTION = re.compile(r"(?m)^### (?P<name>[^\n]+)\s*$")
_ENTRY = re.compile(r"(?m)^- (?P<text>.*)$")
_WORD = re.compile(r"\S+")

DEFAULT_MAX_ENTRIES = 24
DEFAULT_MAX_WORDS = 1_500
DEFAULT_MAX_ENTRY_CHARS = 280


@dataclass(frozen=True)
class ChangelogMetrics:
    """Measured size of the release delta."""

    entries: int
    words: int
    max_entry_chars: int


class ChangelogReadyError(ValueError):
    """The Unreleased section is not a release-ready delta."""


def _unreleased_body(changelog: str) -> str:
    match = _UNRELEASED.search(changelog)
    if match is None:
        raise ChangelogReadyError(
            "CHANGELOG.md must contain one bounded [Unreleased] section"
        )
    return match.group("body")


def _entries(body: str) -> list[str]:
    entries: list[str] = []
    current: list[str] | None = None
    in_section = False
    for line in body.splitlines():
        subsection = _SUBSECTION.fullmatch(line)
        if subsection is not None:
            if current is not None:
                entries.append("\n".join(current))
                current = None
            in_section = True
            continue
        if not in_section:
            continue
        entry = _ENTRY.fullmatch(line)
        if entry is not None:
            if current is not None:
                entries.append("\n".join(current))
            current = [entry.group("text").strip()]
            continue
        if current is not None and line.startswith("  "):
            current.append(line.strip())
        elif current is not None and line.strip():
            # release_policy rejects this shape before metrics are calculated.
            current.append(line.strip())
    if current is not None:
        entries.append("\n".join(current))
    return entries


def measure(changelog: str) -> ChangelogMetrics:
    """Measure entries, words, and the longest entry in [Unreleased]."""
    body = _unreleased_body(changelog)
    entries = _entries(body)
    words = sum(len(_WORD.findall(entry)) for entry in entries)
    longest = max((len(entry) for entry in entries), default=0)
    return ChangelogMetrics(entries=len(entries), words=words, max_entry_chars=longest)


def check(
    changelog: str,
    current_version: str,
    *,
    max_entries: int = DEFAULT_MAX_ENTRIES,
    max_words: int = DEFAULT_MAX_WORDS,
    max_entry_chars: int = DEFAULT_MAX_ENTRY_CHARS,
) -> ChangelogMetrics:
    """Validate structure and enforce the release-note budget."""
    release_policy.minimum_bump(changelog, current_version)
    metrics = measure(changelog)
    problems: list[str] = []
    if metrics.entries > max_entries:
        problems.append(
            f"{metrics.entries} entries exceeds the release budget of {max_entries}"
        )
    if metrics.words > max_words:
        problems.append(
            f"{metrics.words} words exceeds the release budget of {max_words}"
        )
    if metrics.max_entry_chars > max_entry_chars:
        problems.append(
            f"the longest entry is {metrics.max_entry_chars} characters, "
            f"above the {max_entry_chars}-character budget"
        )
    if problems:
        raise ChangelogReadyError(
            "CHANGELOG.md [Unreleased] is not release-ready: " + "; ".join(problems)
        )
    return metrics


def main() -> int:
    """CLI entry point for preflight and release preparation."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--changelog", type=Path, default=_SCRIPT_ROOT.parent / "CHANGELOG.md"
    )
    parser.add_argument("--current-version")
    parser.add_argument("--max-entries", type=int, default=DEFAULT_MAX_ENTRIES)
    parser.add_argument("--max-words", type=int, default=DEFAULT_MAX_WORDS)
    parser.add_argument("--max-entry-chars", type=int, default=DEFAULT_MAX_ENTRY_CHARS)
    args = parser.parse_args()
    try:
        current_version = args.current_version
        if current_version is None:
            manifest = tomllib.loads(
                (_SCRIPT_ROOT.parent / "Cargo.toml").read_text(encoding="utf-8")
            )
            current_version = manifest["package"]["version"]
        changelog = args.changelog.read_text(encoding="utf-8")
        metrics = check(
            changelog,
            current_version,
            max_entries=args.max_entries,
            max_words=args.max_words,
            max_entry_chars=args.max_entry_chars,
        )
    except (
        OSError,
        UnicodeError,
        ValueError,
        release_policy.ReleasePolicyError,
        ChangelogReadyError,
    ) as error:
        print(f"changelog-release-ready: error: {error}", file=sys.stderr)
        return 1
    print(f"entries={metrics.entries}")
    print(f"words={metrics.words}")
    print(f"max_entry_chars={metrics.max_entry_chars}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
