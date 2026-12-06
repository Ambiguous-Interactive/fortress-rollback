#!/usr/bin/env python3
"""Table-driven tests for the weekly release decision state machine."""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "release" / "weekly_release.py"
sys.path.insert(0, str(SCRIPT.parent))
SPEC = importlib.util.spec_from_file_location("weekly_release", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
weekly_release = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = weekly_release
SPEC.loader.exec_module(weekly_release)

HEAD = "a" * 40
OLD_HEAD = "b" * 40
APP = "bot-auto-commit[bot]"


def _snapshot(**overrides: object) -> weekly_release.ReleaseSnapshot:
    values: dict[str, object] = {
        "automation_enabled": True,
        "head_sha": HEAD,
        "current_version": "0.13.0",
        "latest_tag": "v0.13.0",
        "latest_tag_version": "0.13.0",
        "latest_tag_annotated": True,
        "required_bump": "minor",
        "unreleased_entries": 1,
        "target_section_has_notes": False,
        "crate_exists": True,
        "github_release_exists": True,
        "release_state_target": None,
        "open_pr": None,
        "expected_app_login": APP,
    }
    values.update(overrides)
    return weekly_release.ReleaseSnapshot(**values)  # type: ignore[arg-type]


def _pr(**overrides: object) -> weekly_release.OpenReleasePr:
    values: dict[str, object] = {
        "number": 42,
        "branch": "release/v0.14.0",
        "head_sha": "c" * 40,
        "base_sha": HEAD,
        "author": APP,
        "draft": False,
    }
    values.update(overrides)
    return weekly_release.OpenReleasePr(**values)  # type: ignore[arg-type]


def test_disabled_automation_skips() -> None:
    decision = weekly_release.decide(_snapshot(automation_enabled=False))
    assert decision.action == "skip"
    assert "disabled" in decision.reason


def test_missing_or_lightweight_baseline_blocks() -> None:
    assert weekly_release.decide(_snapshot(latest_tag=None)).action == "blocked"
    assert (
        weekly_release.decide(_snapshot(latest_tag_annotated=False)).action == "blocked"
    )


def test_older_manifest_version_blocks() -> None:
    decision = weekly_release.decide(_snapshot(current_version="0.12.0"))
    assert decision.action == "blocked"
    assert "older" in decision.reason


def test_complete_release_with_no_notes_skips() -> None:
    decision = weekly_release.decide(
        _snapshot(unreleased_entries=0, target_section_has_notes=False)
    )
    assert decision.action == "skip"


def test_completed_release_with_target_notes_resolves_bump_without_error() -> None:
    changelog = """## [Unreleased]

## [0.14.0] - 2026-12-06

### Added

- A feature.

## [0.13.0] - 2026-08-25

### Fixed

- An old fix.
"""

    assert (
        weekly_release._required_bump_from_state(
            changelog,
            current="0.14.0",
            previous="0.13.0",
            unreleased_entries=0,
            target_notes=True,
        )
        == "minor"
    )
    assert (
        weekly_release._required_bump_from_state(
            changelog,
            current="0.14.0",
            previous="0.14.0",
            unreleased_entries=0,
            target_notes=True,
        )
        == "minor"
    )


def test_prebumped_boundary_without_notes_uses_patch_floor() -> None:
    changelog = """## [Unreleased]

## [0.14.0] - 2026-12-06

### Added

- A previous feature.

## [0.13.0] - 2026-08-25

### Fixed

- An old fix.
"""

    assert (
        weekly_release._required_bump_from_state(
            changelog,
            current="0.15.0",
            previous="0.14.0",
            unreleased_entries=0,
            target_notes=False,
        )
        == "patch"
    )


def test_new_unreleased_fix_ignores_completed_target_notes() -> None:
    changelog = """## [Unreleased]

### Fixed

- A small new fix.

## [0.14.0] - 2026-12-06

### Added

- A previous feature.

## [0.13.0] - 2026-08-25

### Fixed

- An old fix.
"""

    assert (
        weekly_release._required_bump_from_state(
            changelog,
            current="0.14.0",
            previous="0.14.0",
            unreleased_entries=1,
            target_notes=True,
        )
        == "patch"
    )


def test_no_unreleased_or_target_notes_uses_patch_floor() -> None:
    changelog = """## [Unreleased]

## [0.14.0] - 2026-12-06

### Added

- A feature.

## [0.13.0] - 2026-08-25

### Fixed

- An old fix.
"""

    assert (
        weekly_release._required_bump_from_state(
            changelog,
            current="0.14.0",
            previous="0.14.0",
            unreleased_entries=0,
            target_notes=False,
        )
        == "patch"
    )


def test_completed_release_with_target_notes_decides_skip() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            latest_tag="v0.14.0",
            latest_tag_version="0.14.0",
            required_bump="minor",
            unreleased_entries=0,
            target_section_has_notes=True,
        )
    )

    assert decision.action == "skip"
    assert "no unreleased" in decision.reason


def test_complete_release_with_notes_prepares_next_minor() -> None:
    decision = weekly_release.decide(_snapshot(required_bump="minor"))
    assert decision.action == "prepare"
    assert decision.previous_version == "0.13.0"
    assert decision.target_version == "0.14.0"
    assert decision.bump == "minor"


def test_incomplete_crate_or_release_publishes_instead_of_bumping() -> None:
    for overrides in (
        {"crate_exists": False},
        {"github_release_exists": False},
    ):
        decision = weekly_release.decide(_snapshot(**overrides))
        assert decision.action == "publish"
        assert decision.target_version == "0.13.0"


def test_manifest_ahead_with_notes_finalizes_current_version() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            required_bump="minor",
        )
    )
    assert decision.action == "prepare"
    assert decision.previous_version == "0.13.0"
    assert decision.target_version == "0.14.0"


def test_manifest_ahead_with_only_existing_target_notes_prepares() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            unreleased_entries=0,
            target_section_has_notes=True,
        )
    )
    assert decision.action == "prepare"
    assert decision.target_version == "0.14.0"


def test_manifest_ahead_without_notes_blocks() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            unreleased_entries=0,
            target_section_has_notes=False,
        )
    )
    assert decision.action == "blocked"
    assert "no release notes" in decision.reason


def test_manifest_version_gap_blocks() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.15.0",
            crate_exists=False,
            github_release_exists=False,
            required_bump="minor",
        )
    )
    assert decision.action == "blocked"
    assert "expected 0.14.0" in decision.reason


def test_merged_finalized_release_publishes_without_a_crate() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            release_state_target="0.14.0",
            unreleased_entries=0,
            target_section_has_notes=True,
        )
    )
    assert decision.action == "publish"
    assert "finalized" in decision.reason


def test_manifest_ahead_but_crate_present_publishes_checkpoint() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=True,
            github_release_exists=False,
        )
    )
    assert decision.action == "publish"
    assert decision.target_version == "0.14.0"


def test_fresh_release_pr_resumes() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            open_pr=_pr(),
        )
    )
    assert decision.action == "resume"
    assert decision.pr_number == 42


def test_open_release_pr_without_an_app_login_still_resumes() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            open_pr=_pr(author="github-actions[bot]"),
            expected_app_login="",
        )
    )
    assert decision.action == "resume"


def test_open_release_pr_rejects_an_unapproved_author_without_app_login() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            open_pr=_pr(author="mallory"),
            expected_app_login="",
        )
    )
    assert decision.action == "blocked"


def test_stale_release_pr_prepares_from_new_head() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0",
            crate_exists=False,
            github_release_exists=False,
            open_pr=_pr(base_sha=OLD_HEAD),
        )
    )
    assert decision.action == "prepare"
    assert decision.source_sha == HEAD


def test_release_pr_identity_must_match_bot_branch_and_draft_state() -> None:
    assert (
        weekly_release.decide(
            _snapshot(
                current_version="0.14.0",
                crate_exists=False,
                github_release_exists=False,
                open_pr=_pr(author="mallory"),
            )
        ).action
        == "blocked"
    )
    assert (
        weekly_release.decide(
            _snapshot(
                current_version="0.14.0",
                crate_exists=False,
                github_release_exists=False,
                open_pr=_pr(branch="release/v0.15.0"),
            )
        ).action
        == "blocked"
    )
    assert (
        weekly_release.decide(
            _snapshot(
                current_version="0.14.0",
                crate_exists=False,
                github_release_exists=False,
                open_pr=_pr(draft=True),
            )
        ).action
        == "blocked"
    )


def test_outputs_are_stable() -> None:
    decision = weekly_release.decide(
        _snapshot(
            current_version="0.14.0", crate_exists=False, github_release_exists=False
        )
    )
    outputs = decision.outputs()
    assert outputs["action"] == "prepare"
    assert outputs["previous_version"] == "0.13.0"
    assert outputs["target_version"] == "0.14.0"
    assert outputs["source_sha"] == HEAD
