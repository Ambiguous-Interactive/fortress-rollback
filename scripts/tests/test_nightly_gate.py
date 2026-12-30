"""A release waits for green nightly lanes on the same src/ (#1311)."""

from __future__ import annotations

import argparse
import json
import shlex
import sys
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts" / "release"))

import nightly_gate  # noqa: E402
from nightly_gate import Run, Verdict  # noqa: E402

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
    verdict = nightly_gate.judge({"lane.yml": runs}, "tree", TREES.get)
    assert (verdict.problems() == []) is green, verdict


def test_one_red_lane_is_enough_to_wait() -> None:
    lanes = {"a.yml": [run("a", "success", 2)], "b.yml": [run("a", "failure", 2)]}
    verdict = nightly_gate.judge(lanes, "tree", TREES.get)
    assert verdict.problems() == ["b.yml: failure, https://example.invalid/a/2"]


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


def test_only_a_lane_that_is_not_running_is_started() -> None:
    lanes = {
        "none.yml": [],
        "old.yml": [run("old", "success", 2)],
        "cancelled.yml": [run("a", "cancelled", 2)],
        "running.yml": [run("a", "", 2)],
        "green.yml": [run("a", "", 3), run("a", "success", 2)],
    }
    verdict = nightly_gate.judge(lanes, "tree", TREES.get)
    assert verdict.idle == ["none.yml", "old.yml", "cancelled.yml"]
    assert set(verdict.untested) == {*verdict.idle, "running.yml"}


def waits(looks: list[Verdict], minutes: int) -> tuple[Verdict, list[str], int]:
    """Return the verdict, the lanes that were started, and the minutes waited."""
    started: list[str] = []
    slept: list[float] = []
    left = iter(looks)
    verdict = nightly_gate.wait_for(
        lambda: next(left), started.append, minutes, slept.append
    )
    assert set(slept) <= {60}
    return verdict, started, len(slept)


def test_missing_lanes_are_started_once_and_awaited() -> None:
    green = Verdict(red={}, untested={}, idle=[])
    red = Verdict(red={"a": "failure"}, untested={}, idle=[])
    idle = Verdict(red={}, untested={"a": "no run"}, idle=["a"])
    running = Verdict(red={}, untested={"a": "no run"}, idle=[])
    assert waits([green], 9) == (green, [], 0)
    assert waits([red], 9) == (red, [], 0)
    # GitHub may list the new run late: a second look must not start another one.
    assert waits([idle, idle, running, green], 9) == (green, ["a"], 3)
    assert waits([running, red], 9) == (red, [], 1)
    assert waits([idle, running, running], 2) == (running, ["a"], 2)


def test_a_few_failed_requests_do_not_end_the_wait() -> None:
    idle = Verdict(red={}, untested={"a": "no run"}, idle=["a"])
    green = Verdict(red={}, untested={}, idle=[])

    def wait(answers: list[Verdict | None]) -> Verdict:
        left = iter(answers)

        def look() -> Verdict:
            answer = next(left)
            if answer is None:
                raise nightly_gate.NightlyGateError("502")
            return answer

        return nightly_gate.wait_for(look, lambda _: None, 20, lambda _: None)

    assert wait([idle, *[None] * 4, idle, *[None] * 4, green]) == green
    with pytest.raises(nightly_gate.NightlyGateError):
        wait([idle, *[None] * 5, green])


@pytest.mark.parametrize("start", [True, False])
def test_command_starts_the_lanes_and_knows_newer_commits(
    monkeypatch: pytest.MonkeyPatch, start: bool
) -> None:
    """The lane runs on a commit that was merged after this clone was made."""
    started: list[str] = []

    def github(args: list[str]) -> str:
        path = next(arg for arg in args if arg.startswith("repos/"))
        if path.endswith("/dispatches"):
            assert args[-2:] == ["-f", "ref=main"]
            started.append(path.split("/")[-2])
            return ""
        if "/git/trees/" in path:
            return '{"tree": [{"path": "src", "sha": "tree"}]}'
        new = {
            "head_sha": "newer",
            "conclusion": "success",
            "created_at": "2026-12-02T03:00:00Z",
            "html_url": "https://example.invalid",
        }
        return json.dumps({"workflow_runs": [new] if len(started) == 3 else []})

    monkeypatch.setattr(nightly_gate, "_output", github)
    monkeypatch.setattr(nightly_gate, "source_tree", TREES.get)
    monkeypatch.setattr(nightly_gate.wait_for, "__defaults__", (lambda _: None,))
    options = argparse.Namespace(
        repository="o/r", branch="main", commit="a", start_missing=start, wait_minutes=1
    )
    assert (nightly_gate.problems_for(options) == []) is start
    assert started == (list(nightly_gate.LANES) if start else [])


def test_both_release_workflows_ask_the_gate() -> None:
    weekly = yaml.safe_load((WORKFLOWS / "release-weekly.yml").read_text("utf-8"))
    decide = weekly["jobs"]["decide"]
    waits = "steps.nightly.outputs.green == 'false' && 'blocked'"
    assert decide["outputs"]["action"].startswith(f"${{{{ {waits} || ")
    assert decide["permissions"]["actions"] == "write"
    step = next(step for step in decide["steps"] if step.get("id") == "nightly")
    assert "continue-on-error" not in step
    assert step["if"] == (
        "${{ steps.decide.outputs.action == 'prepare'"
        " || steps.decide.outputs.action == 'resume' }}"
    )
    command = shlex.split(step["run"].replace("\\\n", " "))
    assert command[:2] == ["python3", "scripts/release/nightly_gate.py"]
    options = {"--start-missing", "--github-output", "--commit", "${SOURCE_SHA}"}
    assert options <= set(command)
    minutes = int(command[command.index("--wait-minutes") + 1])
    # The slowest lane takes about 30 minutes.
    assert 60 <= minutes <= decide["timeout-minutes"] - 10
    report = str(weekly["jobs"]["report"]["steps"][-1]["if"])
    assert "needs.decide.outputs.action == 'blocked'" in report

    prepare = yaml.safe_load((WORKFLOWS / "release-prepare.yml").read_text("utf-8"))
    steps = prepare["jobs"]["prepare"]["steps"]
    names = [str(step.get("name")) for step in steps]
    gate = names.index("Check the nightly lanes")
    assert gate < names.index("Plan release version")
    assert steps[gate]["if"] == "${{ !inputs.automated }}"
    assert "continue-on-error" not in steps[gate]
    # Only a dry run may go on after a red lane.
    assert steps[gate]["run"].splitlines() == [
        "set -euo pipefail",
        'gate_args=(--repository "${GITHUB_REPOSITORY}" --branch "${DEFAULT_BRANCH}")',
        'if [ "${DRY_RUN}" = "true" ]; then',
        '  gate_args+=(--github-output "${RUNNER_TEMP}/nightly-gate.txt")',
        "fi",
        'python3 scripts/release/nightly_gate.py "${gate_args[@]}"',
    ]


def test_only_runs_of_the_default_branch_are_read(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    asked: list[str] = []
    monkeypatch.setattr(
        nightly_gate,
        "_output",
        lambda args: asked.append(args[-1]) or '{"workflow_runs": []}',
    )
    assert nightly_gate.newest_runs("o/r", "main", "lane.yml") == []
    assert "branch=main&" in asked[0]
