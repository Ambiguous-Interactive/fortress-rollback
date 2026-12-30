#!/usr/bin/env python3
"""Check that the nightly lanes are green on the code that a release would ship (#1311).

A lane is green if its newest finished run on a commit with the same `src/` succeeded.
Every run tests new seeds, so a later failure on the same `src/` counts, and an older
success does not hide it. On most days `src/` changed after the nightly runs, so
`--start-missing` starts the lanes that have not tested it, and `--wait-minutes` waits.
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
# A cancelled or skipped run says nothing about the code.
VERDICTS = {"success", "failure", "timed_out", "startup_failure"}


class NightlyGateError(RuntimeError):
    """The state of the lanes cannot be read."""


@dataclass(frozen=True)
class Run:
    """One run of a lane on the default branch. Its conclusion is empty until it ends."""

    head_sha: str
    conclusion: str
    created_at: str
    url: str


@dataclass(frozen=True)
class Verdict:
    """Why the release must wait, by lane."""

    red: dict[str, str]
    untested: dict[str, str]
    """Lanes without a finished run on this `src/`."""
    idle: list[str]
    """Those of them that are not running on it now."""

    def problems(self) -> list[str]:
        return [f"{lane}: {why}" for lane, why in {**self.red, **self.untested}.items()]


def judge(
    lanes: dict[str, list[Run]], tree: str, tree_of: Callable[[str], str | None]
) -> Verdict:
    """Compare the runs of each lane with the `src/` that a release would ship."""
    verdict = Verdict(red={}, untested={}, idle=[])
    for lane, runs in lanes.items():
        same = [run for run in runs if tree_of(run.head_sha) == tree]
        finished = [run for run in same if run.conclusion in VERDICTS]
        newest = max(finished, key=lambda run: run.created_at, default=None)
        if newest is None:
            verdict.untested[lane] = "no finished run on this src/ yet"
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
    """Start the idle lanes once, then look every minute until all have a verdict."""
    verdict = look()
    if verdict.red:
        return verdict
    if start is not None:
        for lane in verdict.idle:
            start(lane)
    failed = 0
    for _ in range(minutes):
        if verdict.red or not verdict.untested:
            break
        sleep(60)
        try:
            verdict = look()
            failed = 0
        except NightlyGateError:
            # One failed request must not waste the lanes that run now.
            failed += 1
            if failed == 5:
                raise
    return verdict


def _output(args: list[str]) -> str:
    result = subprocess.run(  # noqa: S603 - fixed commands
        args, check=False, capture_output=True, text=True
    )
    if result.returncode != 0:
        raise NightlyGateError(f"{' '.join(args[:3])} failed: {result.stderr.strip()}")
    return result.stdout


def source_tree(commit: str) -> str | None:
    """The Git tree of `src/` at `commit`, or `None` if this clone does not have it."""
    result = subprocess.run(  # noqa: S603 - Git only resolves the name
        ["git", "rev-parse", "--verify", "--quiet", f"{commit}:src"],  # noqa: S607
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout.strip() or None


def tree_on_github(repository: str, commit: str) -> str | None:
    """The Git tree of `src/` at a `commit` that was merged after this clone was made."""
    path = f"repos/{repository}/git/trees/{commit}"
    entries = json.loads(_output(["gh", "api", path])).get("tree", [])
    return next((it["sha"] for it in entries if it["path"] == "src"), None)


def newest_runs(repository: str, branch: str, lane: str) -> list[Run]:
    """The newest runs of `lane` on `branch`."""
    query = f"branch={branch}&per_page=50"
    path = f"repos/{repository}/actions/workflows/{lane}/runs?{query}"
    runs = json.loads(_output(["gh", "api", path])).get("workflow_runs")
    if not isinstance(runs, list):
        raise NightlyGateError(f"{lane}: GitHub returned no list of runs")
    return [
        Run(
            head_sha=run["head_sha"],
            conclusion=run["conclusion"] or "",
            created_at=run["created_at"],
            url=run["html_url"],
        )
        for run in runs
    ]


def start_lane(repository: str, branch: str, lane: str) -> None:
    """Start `lane` on the head of `branch`."""
    path = f"repos/{repository}/actions/workflows/{lane}/dispatches"
    _output(["gh", "api", "--method", "POST", path, "-f", f"ref={branch}"])
    print(f"Started {lane} on {branch}.")


def problems_for(args: argparse.Namespace) -> list[str]:
    """Return why a release of `args.commit` must wait, after the wait that was asked for."""
    tree = source_tree(args.commit)
    if tree is None:
        raise NightlyGateError(f"{args.commit} has no src/ in this clone")

    trees: dict[str, str | None] = {}

    def tree_of(commit: str) -> str | None:
        if commit not in trees:
            local = source_tree(commit)
            trees[commit] = local or tree_on_github(args.repository, commit)
        return trees[commit]

    def look() -> Verdict:
        runs = {
            lane: newest_runs(args.repository, args.branch, lane) for lane in LANES
        }
        return judge(runs, tree, tree_of)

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
        print("Every nightly lane is green on this src/.")
    if args.github_output is None:
        return 1 if problems else 0
    with args.github_output.open("a", encoding="utf-8") as output:
        output.write(f"green={str(not problems).lower()}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
