"""A release waits for green nightly lanes on the same src/ (#1311)."""

from __future__ import annotations

import sys
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts" / "release"))

import nightly_gate  # noqa: E402
from nightly_gate import Run  # noqa: E402

WORKFLOWS = REPO_ROOT / ".github" / "workflows"
# Commits `a` and `docs` have the same src/. `old` has another one.
TREES = {"a": "tree", "docs": "tree", "old": "other"}


def run(commit: str, conclusion: str, day: int) -> Run:
    created = f"2026-12-{day:02}T03:00:00Z"
    return Run(commit, conclusion, created, f"https://example.invalid/{commit}/{day}")


@pytest.mark.parametrize(
    ("runs", "green"),
    [
        ([run("a", "success", 2)], True),
        ([run("docs", "success", 2)], True),
        ([run("old", "success", 2)], False),
        ([run("unknown", "success", 2)], False),
        ([], False),
        ([run("a", "failure", 2)], False),
        ([run("a", "timed_out", 2)], False),
        # Other seeds found a failure on the same code.
        ([run("a", "failure", 3), run("a", "success", 2)], False),
        ([run("a", "success", 2), run("a", "failure", 3)], False),
        ([run("a", "success", 3), run("a", "failure", 2)], True),
        ([run("a", "cancelled", 3), run("a", "success", 2)], True),
        ([run("a", "cancelled", 3)], False),
        # A red run on other code says nothing about this code.
        ([run("old", "failure", 3), run("a", "success", 2)], True),
    ],
)
def test_newest_run_on_the_same_source_decides(runs: list[Run], green: bool) -> None:
    problems = nightly_gate.judge({"lane.yml": runs}, "tree", TREES.get)
    assert (problems == []) is green, problems


def test_one_red_lane_is_enough_to_wait() -> None:
    lanes = {"a.yml": [run("a", "success", 2)], "b.yml": [run("a", "failure", 2)]}
    problems = nightly_gate.judge(lanes, "tree", TREES.get)
    assert problems == ["b.yml: failure, https://example.invalid/a/2"]


def test_every_nightly_workflow_is_a_lane() -> None:
    files = {path.name for path in WORKFLOWS.glob("*nightly*.yml")}
    assert files == set(nightly_gate.LANES)


def test_command_waits_or_fails(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    output = tmp_path / "output"
    command = ["nightly_gate.py", "--repository", "o/r", "--branch", "main"]
    for problems in ([], ["lane.yml: failure"]):
        monkeypatch.setattr(nightly_gate, "problems_for", lambda *_args, it=problems: it)
        monkeypatch.setattr(sys, "argv", command)
        assert nightly_gate.main() == (1 if problems else 0)
        monkeypatch.setattr(sys, "argv", [*command, "--github-output", str(output)])
        assert nightly_gate.main() == 0
    assert output.read_text(encoding="utf-8") == "green=true\ngreen=false\n"


def test_both_release_workflows_ask_the_gate() -> None:
    weekly = yaml.safe_load((WORKFLOWS / "release-weekly.yml").read_text("utf-8"))
    decide = weekly["jobs"]["decide"]
    waits = "steps.nightly.outputs.green == 'false' && 'skip'"
    assert waits in decide["outputs"]["action"]
    steps = [step for step in decide["steps"] if step.get("id") == "nightly"]
    assert "nightly_gate.py" in steps[0]["run"]
    assert '--commit "${SOURCE_SHA}"' in steps[0]["run"]

    prepare = yaml.safe_load((WORKFLOWS / "release-prepare.yml").read_text("utf-8"))
    names = [str(step.get("name")) for step in prepare["jobs"]["prepare"]["steps"]]
    gate = names.index("Check the nightly lanes")
    assert gate < names.index("Plan release version")
