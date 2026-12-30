#!/usr/bin/env python3
"""Check that the nightly lanes are green on the code that a release would ship (#1311).

A lane is green if its newest finished run on a commit with the same `src/` succeeded.
Every run tests new seeds, so a later failure on the same `src/` counts, and an older
success does not hide it.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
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
    """One finished run of a lane on the default branch."""

    head_sha: str
    conclusion: str
    created_at: str
    url: str


def judge(
    lanes: dict[str, list[Run]], tree: str, tree_of: Callable[[str], str | None]
) -> list[str]:
    """Return why the release must wait: one line for each lane that is not green."""
    problems = []
    for lane, runs in lanes.items():
        same = [
            run
            for run in runs
            if run.conclusion in VERDICTS and tree_of(run.head_sha) == tree
        ]
        newest = max(same, key=lambda run: run.created_at, default=None)
        if newest is None:
            problems.append(f"{lane}: no finished run on this src/ yet")
        elif newest.conclusion != "success":
            problems.append(f"{lane}: {newest.conclusion}, {newest.url}")
    return problems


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


def finished_runs(repository: str, branch: str, lane: str) -> list[Run]:
    """The newest finished runs of `lane` on `branch`."""
    query = f"branch={branch}&status=completed&per_page=50"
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


def problems_for(repository: str, branch: str, commit: str) -> list[str]:
    """Read the lanes, and return why a release of `commit` must wait."""
    tree = source_tree(commit)
    if tree is None:
        raise NightlyGateError(f"{commit} has no src/ in this clone")
    lanes = {lane: finished_runs(repository, branch, lane) for lane in LANES}
    return judge(lanes, tree, source_tree)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--branch", required=True)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument(
        "--github-output",
        type=Path,
        help="write green=true or false here, and do not fail if the release must wait",
    )
    args = parser.parse_args()
    try:
        problems = problems_for(args.repository, args.branch, args.commit)
    except NightlyGateError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    for problem in problems:
        print(f"::notice::The release waits. {problem}")
    if not problems:
        print("Every nightly lane is green on this src/.")
    if args.github_output is None:
        return 1 if problems else 0
    with args.github_output.open("a", encoding="utf-8") as output:
        output.write(f"green={str(not problems).lower()}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
