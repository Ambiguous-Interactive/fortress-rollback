"""A planned breaking change passes the semver job, and an unplanned one does not (#1302)."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts" / "ci"))

import semver_plan  # noqa: E402

RELEASED = "\n## [0.2.0] - 2026-01-01\n\n### Changed\n\n- **Breaking:** old.\n"


def changelog(*entries: str) -> str:
    lines = "".join(f"- {entry}\n" for entry in entries)
    return f"# Changelog\n\n## [Unreleased]\n\n### Changed\n\n{lines}{RELEASED}"


def manifest(version: str = "0.2.0") -> str:
    return f'[package]\nname = "x"\nversion = "{version}"\nedition = "2021"\n'


@pytest.mark.parametrize(
    ("base", "head", "planned"),
    [
        ((), ("**Breaking:** a.",), True),
        (("**Breaking:** a.",), ("**Breaking:** a.", "**Breaking:** b."), True),
        # The entry of an earlier change does not cover this one.
        (("**Breaking:** a.",), ("**Breaking:** a.",), False),
        # An author may merge entries, or change one whose API was never released.
        (("**Breaking:** a.",), ("**Breaking:** other words.",), True),
        (("**Breaking:** a.\n  b",), ("**Breaking:** a.\n  c",), True),
        (("**Breaking:** a.", "**Breaking:** b."), ("**Breaking:** a.",), False),
    ],
)
def test_a_new_or_changed_breaking_entry_is_a_plan(
    base: tuple[str, ...], head: tuple[str, ...], planned: bool
) -> None:
    sides = [(changelog(*entries), manifest()) for entries in (base, head)]
    assert semver_plan.is_planned(*sides) is planned


@pytest.mark.parametrize(
    ("base", "head", "version"),
    [
        # No entry at all: an earlier, unplanned break stays red until someone plans it.
        ((), (), "0.2.0"),
        ((), ("Mentions **Breaking:** later.",), "0.2.0"),
        # A release cannot ship a break that its version does not allow.
        ((), (), "0.2.1"),
        (("**Breaking:** a.",), ("**Breaking:** a.", "**Breaking:** b."), "0.2.1"),
    ],
)
def test_some_breaks_are_never_planned(
    base: tuple[str, ...], head: tuple[str, ...], version: str
) -> None:
    with pytest.raises(semver_plan.UnplannedBreak):
        semver_plan.is_planned(
            (changelog(*base), manifest()), (changelog(*head), manifest(version))
        )


def test_a_removal_needs_no_breaking_prefix() -> None:
    """The changelog rules accept it, and the release makes it a minor version."""
    base = changelog()
    head = base.replace(RELEASED, f"\n### Removed\n\n- `old()`.\n{RELEASED}")
    assert semver_plan.is_planned((base, manifest()), (head, manifest())) is True
    assert semver_plan.is_planned((head, manifest()), (head, manifest())) is False
    other = base.replace(RELEASED, f"\n### Fixed\n\n- `old()`.\n{RELEASED}")
    with pytest.raises(semver_plan.UnplannedBreak):
        semver_plan.is_planned((base, manifest()), (other, manifest()))


def test_command_compares_with_the_base_commit(tmp_path: Path) -> None:
    def git(*args: str) -> str:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        command = ["git", *identity, "-c", "commit.gpgsign=false", *args]
        return subprocess.run(
            command, cwd=tmp_path, check=True, capture_output=True, text=True
        ).stdout.strip()

    log = tmp_path / "CHANGELOG.md"
    git("init", "-q")
    log.write_text(changelog("**Breaking:** a."), encoding="utf-8")
    (tmp_path / "Cargo.toml").write_text(manifest(), encoding="utf-8")
    git("add", ".")
    git("commit", "-qm", "base")
    base = git("rev-parse", "HEAD")
    output = tmp_path / "output"
    script = REPO_ROOT / "scripts" / "ci" / "semver_plan.py"
    command = [sys.executable, str(script), "--github-output", str(output), "--base"]
    subprocess.run([*command, base], cwd=tmp_path, check=True)
    both = changelog("**Breaking:** a.", "**Breaking:** b.")
    log.write_text(both, encoding="utf-8")
    subprocess.run([*command, base], cwd=tmp_path, check=True)
    assert output.read_text(encoding="utf-8") == "planned=false\nplanned=true\n"
    for missing in ("0" * 40, "1" * 40):
        no_base = subprocess.run(
            [*command, missing], cwd=tmp_path, check=False, capture_output=True
        )
        assert no_base.returncode == 1
        assert no_base.stderr.startswith(b"::error::")
    log.write_bytes(b"\xff")
    unreadable = subprocess.run(
        [*command, base], cwd=tmp_path, check=False, capture_output=True
    )
    assert unreadable.returncode == 1
    assert unreadable.stderr.startswith(b"::error::")


def test_job_compares_with_the_base_only_without_a_plan() -> None:
    text = (REPO_ROOT / ".github/workflows/ci-rust.yml").read_text(encoding="utf-8")
    job = yaml.safe_load(text)["jobs"]["semver-checks"]
    assert job["if"] == "github.event_name == 'merge_group' || github.event_name == 'push'"
    steps = job["steps"]
    assert steps[0]["with"]["fetch-depth"] == 0
    by_id = {step["id"]: step for step in steps if "id" in step}
    assert by_id["release"]["continue-on-error"] is True
    assert by_id["plan"]["if"] == "steps.release.outcome == 'failure'"
    assert "continue-on-error" not in by_id["plan"]
    last = by_id["semver"]
    assert "continue-on-error" not in last
    assert last["if"] == (
        "steps.release.outcome == 'failure' && steps.plan.outputs.planned == 'false'"
    )
    assert last["with"]["baseline-rev"] == by_id["plan"]["env"]["BASE_SHA"]
