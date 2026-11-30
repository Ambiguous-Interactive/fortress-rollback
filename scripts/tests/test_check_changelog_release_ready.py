#!/usr/bin/env python3
"""Tests for the release-ready changelog budget and structure gate."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "hooks" / "check-changelog-release-ready.py"
SPEC = importlib.util.spec_from_file_location("check_changelog_release_ready", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
CHECK = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = CHECK
SPEC.loader.exec_module(CHECK)


def _changelog(notes: str) -> str:
    return f"""# Changelog

## [Unreleased]

{notes}
## [0.13.0] - 2026-08-25

- Previous release.
"""


def test_concise_notes_are_release_ready() -> None:
    metrics = CHECK.check(
        _changelog("### Added\n\n- A user-facing API.\n"),
        "0.13.0",
    )
    assert metrics.entries == 1
    assert metrics.words == 3
    assert metrics.max_entry_chars == len("A user-facing API.")


def test_removed_breaking_marker_is_release_ready() -> None:
    metrics = CHECK.check(
        _changelog("### Removed\n\n- **Breaking:** Removed an old API.\n"),
        "0.13.0",
    )
    assert metrics.entries == 1


def test_duplicate_sections_are_rejected_by_the_structure_gate() -> None:
    with pytest.raises(Exception, match="appears more than once"):
        CHECK.check(
            _changelog("### Added\n\n- One API.\n\n### Added\n\n- Another API.\n"),
            "0.13.0",
        )


def test_misplaced_breaking_marker_is_rejected() -> None:
    with pytest.raises(Exception, match="Changed or Removed"):
        CHECK.check(
            _changelog("### Fixed\n\n- **Breaking:** Not a fix.\n"),
            "0.13.0",
        )


def test_entries_are_counted_across_subsection_boundaries() -> None:
    metrics = CHECK.check(
        _changelog("### Added\n\n- One API.\n\n### Fixed\n\n- One fix.\n"),
        "0.13.0",
    )
    assert metrics.entries == 2
    assert metrics.words == 4


def test_entry_budget_is_enforced() -> None:
    notes = "### Fixed\n\n" + "".join(f"- Fix {index}.\n" for index in range(5))
    with pytest.raises(CHECK.ChangelogReadyError, match="exceeds the release budget"):
        CHECK.check(_changelog(notes), "0.13.0", max_entries=4)


def test_word_budget_is_enforced() -> None:
    notes = "### Added\n\n- " + " ".join(["word"] * 20) + ".\n"
    with pytest.raises(CHECK.ChangelogReadyError, match="words exceeds"):
        CHECK.check(_changelog(notes), "0.13.0", max_words=10)


def test_entry_length_budget_is_enforced() -> None:
    notes = "### Added\n\n- " + "x" * 300 + "\n"
    with pytest.raises(CHECK.ChangelogReadyError, match="characters"):
        CHECK.check(_changelog(notes), "0.13.0", max_entry_chars=280)


def test_cli_reports_metrics(tmp_path: Path) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text(
        _changelog("### Fixed\n\n- A user-facing fix.\n"), encoding="utf-8"
    )

    result = subprocess.run(
        [
            "python3",
            str(SCRIPT),
            "--changelog",
            str(changelog),
            "--current-version",
            "0.13.0",
        ],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert "entries=1\n" in result.stdout
    assert "words=3\n" in result.stdout
    assert "max_entry_chars=18\n" in result.stdout


def test_cli_fails_with_one_actionable_line(tmp_path: Path) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text(_changelog(""), encoding="utf-8")

    result = subprocess.run(
        [
            "python3",
            str(SCRIPT),
            "--changelog",
            str(changelog),
            "--current-version",
            "0.13.0",
        ],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 1
    assert "changelog-release-ready: error:" in result.stderr
    assert "no release notes" in result.stderr
