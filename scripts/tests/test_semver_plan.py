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


@pytest.mark.parametrize(
    ("base", "head", "planned"),
    [
        ((), ("**Breaking:** a.",), True),
        (("**Breaking:** a.",), ("**Breaking:** a.", "**Breaking:** b."), True),
        # The entry of an earlier change does not cover this one.
        (("**Breaking:** a.",), ("**Breaking:** a.",), False),
        (("**Breaking:** a.",), ("**Breaking:** other words.",), False),
        ((), ("Mentions **Breaking:** later.",), False),
        ((), (), False),
    ],
)
def test_only_a_new_breaking_entry_is_a_plan(
    base: tuple[str, ...], head: tuple[str, ...], planned: bool
) -> None:
    assert semver_plan.is_planned(changelog(*base), changelog(*head)) is planned


def test_command_compares_with_the_base_commit(tmp_path: Path) -> None:
    def git(*args: str) -> str:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        command = ["git", *identity, "-c", "commit.gpgsign=false", *args]
        return subprocess.run(
            command, cwd=tmp_path, check=True, capture_output=True, text=True
        ).stdout.strip()

    git("init", "-q")
    (tmp_path / "CHANGELOG.md").write_text(changelog(), encoding="utf-8")
    git("add", ".")
    git("commit", "-qm", "base")
    base = git("rev-parse", "HEAD")
    output = tmp_path / "output"
    script = REPO_ROOT / "scripts" / "ci" / "semver_plan.py"
    command = [sys.executable, str(script), "--github-output", str(output), "--base"]
    subprocess.run([*command, base], cwd=tmp_path, check=True)
    text = changelog("**Breaking:** a.")
    (tmp_path / "CHANGELOG.md").write_text(text, encoding="utf-8")
    subprocess.run([*command, base], cwd=tmp_path, check=True)
    assert output.read_text(encoding="utf-8") == "planned=false\nplanned=true\n"
    no_base = subprocess.run([*command, "0" * 40], cwd=tmp_path, check=False)
    assert no_base.returncode == 1


def test_job_compares_with_the_base_only_without_a_plan() -> None:
    text = (REPO_ROOT / ".github/workflows/ci-rust.yml").read_text(encoding="utf-8")
    steps = yaml.safe_load(text)["jobs"]["semver-checks"]["steps"]
    by_id = {step["id"]: step for step in steps if "id" in step}
    assert by_id["release"]["continue-on-error"] is True
    assert by_id["plan"]["if"] == "steps.release.outcome == 'failure'"
    last = by_id["semver"]
    assert "continue-on-error" not in last
    assert last["if"] == (
        "steps.release.outcome == 'failure' && steps.plan.outputs.planned == 'false'"
    )
    assert last["with"]["baseline-rev"] == by_id["plan"]["env"]["BASE_SHA"]
