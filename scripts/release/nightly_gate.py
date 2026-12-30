#!/usr/bin/env python3
"""Check that the nightly lanes are green on the code that a release would ship (#1311).

A lane is green if its newest finished run on a commit with the same code succeeded: the
same `src/`, dependencies and Rust version. Every run tests new seeds, so a later failure
on the same code counts, and an older success does not hide it. On most days the code
changed after the nightly runs, so `--start-missing` starts the lanes that have not tested
it, and `--wait-minutes` waits.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

LANES = (
    "ci-network-nightly.yml",
    "ci-simulation-nightly.yml",
    "ci-fuzz-nightly.yml",
)
# What decides how the released code behaves.
CODE = ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", "src")
# A cancelled or skipped run says nothing about the code.
VERDICTS = {"success", "failure", "timed_out", "startup_failure"}


class NightlyGateError(RuntimeError):
    """The state of the lanes cannot be read."""


@dataclass(frozen=True)
class Run:
    """One run of a lane on the default branch. Its conclusion is empty until it ends."""

    head_sha: str
    conclusion: str
    started_at: str
    """When its newest attempt began. Somebody may start an old run again."""
    url: str
    attempt: int = 1


@dataclass(frozen=True)
class Verdict:
    """Why the release must wait, by lane."""

    red: dict[str, str]
    untested: dict[str, str]
    """Lanes without a finished run on this code."""
    idle: list[str]
    """Those of them that are not running on it now."""

    def problems(self) -> list[str]:
        return [f"{lane}: {why}" for lane, why in {**self.red, **self.untested}.items()]


def judge(
    lanes: dict[str, list[Run]], code: str, code_of: Callable[[str], str | None]
) -> Verdict:
    """Compare the runs of each lane with the code that a release would ship."""
    verdict = Verdict(red={}, untested={}, idle=[])
    for lane, runs in lanes.items():
        same = [run for run in runs if code_of(run.head_sha) == code]
        finished = [run for run in same if run.conclusion in VERDICTS]
        newest = max(finished, key=lambda run: run.started_at, default=None)
        if any(run.attempt > 1 and not run.conclusion for run in same):
            # Until it ends, GitHub does not show how the earlier attempt ended.
            verdict.untested[lane] = "somebody started an old run again, and it still runs"
        elif newest is None or any(
            # GitHub hides how the attempt before the cancelled one ended.
            run.attempt > 1 and run.started_at > newest.started_at
            for run in same
            if run not in finished
        ):
            verdict.untested[lane] = "no finished run on this code yet"
            if all(run.conclusion for run in same):
                verdict.idle.append(lane)
        elif newest.conclusion != "success":
            verdict.red[lane] = f"{newest.conclusion}, {newest.url}"
    return verdict


def wait_for(
    look: Callable[[], Verdict],
    start: Callable[[str], None] | None,
    minutes: int,
    sleep: Callable[[float], None] = time.sleep,
) -> Verdict:
    """Start each idle lane once, and look every minute until all have a verdict."""
    started: set[str] = set()

    def start_idle(verdict: Verdict) -> None:
        if start is None or verdict.red:
            return
        # GitHub may list a new run late, so a lane that was started can still look idle.
        for lane in verdict.idle:
            if lane not in started:
                start(lane)
                started.add(lane)

    verdict: Verdict | None = None
    failed = 0
    for minute in range(minutes + 1):
        if minute > 0:
            sleep(60)
        try:
            verdict = look()
            # Somebody may have cancelled a run that this waited for.
            start_idle(verdict)
            failed = 0
        except NightlyGateError:
            # One failed request must not waste the lanes that run now.
            failed += 1
            if failed == 5 or minute == minutes:
                raise
            continue
        if verdict.red or not verdict.untested:
            break
    if verdict is None:
        raise NightlyGateError("the wait must not be negative")
    return verdict


def _output(args: list[str]) -> str:
    result = subprocess.run(  # noqa: S603 - fixed commands
        args, check=False, capture_output=True, text=True
    )
    if result.returncode != 0:
        raise NightlyGateError(f"{' '.join(args[:3])} failed: {result.stderr.strip()}")
    return result.stdout


def _code(objects: dict[str, str]) -> str | None:
    """One name for the Git objects of `CODE`, or `None` if one is missing."""
    if not all(path in objects for path in CODE):
        return None
    return " ".join(objects[path] for path in CODE)


def code_at(commit: str) -> str | None:
    """The code at `commit`, or `None` if this clone does not have it."""
    result = subprocess.run(  # noqa: S603 - Git only resolves the name
        ["git", "ls-tree", "--format=%(path) %(objectname)", commit, "--", *CODE],  # noqa: S607
        check=False,
        capture_output=True,
        text=True,
    )
    return _code(dict(line.split() for line in result.stdout.splitlines()))


def code_on_github(repository: str, commit: str) -> str | None:
    """The code at a `commit` that was merged after this clone was made."""
    path = f"repos/{repository}/git/trees/{commit}"
    entries = json.loads(_output(["gh", "api", path])).get("tree", [])
    return _code({it["path"]: it["sha"] for it in entries})


def newest_runs(repository: str, branch: str, lane: str) -> list[Run]:
    """The newest runs of `lane` on `branch`.

    A pull request of a fork can come from a branch with the same name, and it tests a merge
    with other code. So only the events that belong to this repository count.
    """
    query = f"branch={branch}&per_page=50"
    path = f"repos/{repository}/actions/workflows/{lane}/runs?{query}"
    runs = json.loads(_output(["gh", "api", path])).get("workflow_runs")
    if not isinstance(runs, list):
        raise NightlyGateError(f"{lane}: GitHub returned no list of runs")
    return [
        Run(
            head_sha=run["head_sha"],
            conclusion=run["conclusion"] or "",
            started_at=run["run_started_at"],
            url=run["html_url"],
            attempt=run["run_attempt"],
        )
        for run in runs
        if run["event"] in ("schedule", "workflow_dispatch")
    ]


def start_lane(repository: str, branch: str, lane: str) -> None:
    """Start `lane` on the head of `branch`."""
    path = f"repos/{repository}/actions/workflows/{lane}/dispatches"
    _output(["gh", "api", "--method", "POST", path, "-f", f"ref={branch}"])
    print(f"Started {lane} on {branch}.")


def problems_for(args: argparse.Namespace) -> list[str]:
    """Return why a release of `args.commit` must wait, after the wait that was asked for."""
    code = code_at(args.commit)
    if code is None:
        raise NightlyGateError(f"{args.commit} has no code in this clone")

    codes: dict[str, str | None] = {}

    def code_of(commit: str) -> str | None:
        if commit not in codes:
            local = code_at(commit)
            codes[commit] = local or code_on_github(args.repository, commit)
        return codes[commit]

    def look() -> Verdict:
        runs = {
            lane: newest_runs(args.repository, args.branch, lane) for lane in LANES
        }
        return judge(runs, code, code_of)

    def start(lane: str) -> None:
        start_lane(args.repository, args.branch, lane)

    starter = start if args.start_missing else None
    return wait_for(look, starter, args.wait_minutes).problems()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--branch", required=True)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument("--start-missing", action="store_true")
    parser.add_argument("--wait-minutes", type=int, default=0)
    parser.add_argument(
        "--github-output",
        type=Path,
        help="write green=true or false here, and do not fail if the release must wait",
    )
    args = parser.parse_args()
    try:
        problems = problems_for(args)
    except NightlyGateError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    for problem in problems:
        print(f"::warning::The release waits. {problem}")
    if not problems:
        print("Every nightly lane is green on this code.")
    if args.github_output is None:
        return 1 if problems else 0
    with args.github_output.open("a", encoding="utf-8") as output:
        output.write(f"green={str(not problems).lower()}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
