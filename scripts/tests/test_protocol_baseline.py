#!/usr/bin/env python3
"""Tests for the released wire-protocol baseline resolver."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

SCRIPTS = Path(__file__).parent.parent
sys.path.insert(0, str(SCRIPTS / "release"))

import protocol_baseline as baseline  # noqa: E402


def _git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


def _write(repo: Path, path: str, text: str) -> None:
    destination = repo / path
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(text, encoding="utf-8")


def _commit(repo: Path, message: str = "fixture") -> None:
    _git(repo, "add", ".")
    _git(repo, "commit", "-qm", message)


@pytest.fixture()
def repo(tmp_path: Path) -> Path:
    _git(tmp_path, "init", "-q")
    _git(tmp_path, "config", "user.email", "release@example.invalid")
    _git(tmp_path, "config", "user.name", "Release Test")
    _write(tmp_path, "src/lib.rs", "pub const PROTOCOL_VERSION: u8 = 1;\n")
    _commit(tmp_path)
    return tmp_path


def _tag_with_protocol(repo: Path, tag: str, version: int) -> None:
    _write(repo, "src/lib.rs", f"pub const PROTOCOL_VERSION: u8 = {version};\n")
    _write(repo, f"src/tag-{tag}.txt", f"{tag}\n")
    _commit(repo, tag)
    _git(repo, "tag", "-a", tag, "-m", tag)


def test_no_release_tag_has_no_baseline(repo: Path) -> None:
    assert baseline.resolve(repo) is None
    with pytest.raises(baseline.ProtocolBaselineError, match="no stable"):
        baseline.validate_candidate(repo, 1)


def test_latest_semver_tag_wins_over_lexicographic_order(repo: Path) -> None:
    _tag_with_protocol(repo, "v0.9.0", 1)
    _tag_with_protocol(repo, "v0.13.0", 2)
    _tag_with_protocol(repo, "v0.10.0", 3)

    resolved = baseline.resolve(repo)

    assert resolved is not None
    assert resolved.tag == "v0.13.0"
    assert resolved.release_version == "0.13.0"
    assert resolved.protocol_version == 2
    assert resolved.maximum_protocol_version == 3


def test_prerelease_and_malformed_tags_are_ignored(repo: Path) -> None:
    _tag_with_protocol(repo, "v0.13.0", 2)
    _git(repo, "tag", "v0.14.0-rc.1")
    _git(repo, "tag", "nightly")
    _git(repo, "tag", "v01.2.3")

    resolved = baseline.resolve(repo)

    assert resolved is not None
    assert resolved.tag == "v0.13.0"


@pytest.mark.parametrize("current", [2, 3])
def test_released_or_one_step_ahead_is_allowed(repo: Path, current: int) -> None:
    _tag_with_protocol(repo, "v0.13.0", 2)
    resolved = baseline.validate_candidate(repo, current)
    assert resolved.protocol_version == 2


@pytest.mark.parametrize("current", [0, 1, 4, 6])
def test_older_or_more_than_one_step_ahead_is_rejected(
    repo: Path, current: int
) -> None:
    _tag_with_protocol(repo, "v0.13.0", 2)
    with pytest.raises(baseline.ProtocolBaselineError):
        baseline.validate_candidate(repo, current)


def test_protocol_at_tag_requires_exactly_one_literal(repo: Path) -> None:
    _write(
        repo,
        "src/lib.rs",
        "pub const PROTOCOL_VERSION: u8 = 2;\npub const PROTOCOL_VERSION: u8 = 3;\n",
    )
    _commit(repo, "duplicate declaration")
    _git(repo, "tag", "-a", "v0.13.0", "-m", "v0.13.0")

    with pytest.raises(baseline.ProtocolBaselineError, match="exactly one"):
        baseline.protocol_at_tag(repo, "v0.13.0")


def test_protocol_at_tag_rejects_missing_declaration(repo: Path) -> None:
    _write(repo, "src/lib.rs", "// no declaration\n")
    _commit(repo, "remove declaration")
    _git(repo, "tag", "-a", "v0.13.0", "-m", "v0.13.0")

    with pytest.raises(baseline.ProtocolBaselineError, match="exactly one"):
        baseline.protocol_at_tag(repo, "v0.13.0")


def test_cli_reports_current_baseline(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _tag_with_protocol(repo, "v0.13.0", 2)
    _write(repo, "src/lib.rs", "pub const PROTOCOL_VERSION: u8 = 3;\n")

    original = sys.argv
    try:
        sys.argv = ["protocol_baseline.py", "--repo-root", str(repo)]
        assert baseline.main() == 0
    finally:
        sys.argv = original
    output = capsys.readouterr().out
    assert "release_tag=v0.13.0" in output
    assert "released_protocol_version=2" in output
    assert "maximum_protocol_version=3" in output
    assert "current_protocol_version=3" in output
