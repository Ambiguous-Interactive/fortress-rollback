#!/usr/bin/env python3
"""Fail-closed aggregation for sharded cargo-mutants CI results."""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any


ANSI = re.compile(r"\x1b\[[0-9;]*m")
# One line of nextest about one test: `TIMEOUT [  60.008s] (4237/4597) crate::binary module::test`.
# The log of a GitHub job has the time before it.
TEST_LINE = re.compile(
    r"^(?:\S+Z )? *(?P<status>[A-Z]\S*(?: \S+)*) +\[ *(?P<seconds>[0-9.]+)s\]"
    r" +\([^)]*\) +(?P<test>\S+ \S+)"
)
SUMMARY_LINE = re.compile(r"^ *Summary \[", re.MULTILINE)
RAN_OUT_OF_TIME = re.compile(r"TIMEOUT|TMT")
FAILED = re.compile(r"FAIL|ABORT|SIG|TIMEOUT|TMT")
# A step summary holds 1 MiB, and GitHub drops one that is longer.
LISTED_IN_SUMMARY = 500


class AggregateError(Exception):
    """Raised when mutation artifacts are incomplete or violate policy."""


@dataclass(frozen=True)
class Totals:
    """Classified cargo-mutants outcomes across all shards."""

    caught: int = 0
    missed: int = 0
    timeout: int = 0
    unviable: int = 0

    def __add__(self, other: Totals) -> Totals:
        return Totals(
            caught=self.caught + other.caught,
            missed=self.missed + other.missed,
            timeout=self.timeout + other.timeout,
            unviable=self.unviable + other.unviable,
        )

    @property
    def classified(self) -> int:
        return self.caught + self.missed + self.timeout + self.unviable


@dataclass
class Doubtful:
    """Mutants that count as caught although no test is known to have noticed them."""

    timed_out: dict[str, list[str]] = field(default_factory=dict)
    """Only tests that ran out of time failed: the mutant and these tests."""
    unclear: dict[str, str] = field(default_factory=dict)
    """The log does not say which test failed: the mutant and the reason."""

    def __len__(self) -> int:
        return len(self.timed_out) + len(self.unclear)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path)
    parser.add_argument("--expected-shards", type=int, required=True)
    parser.add_argument("--expected-mutants", type=int, required=True)
    parser.add_argument("--scope", choices=("diff", "filtered", "full"), required=True)
    parser.add_argument("--minimum-score", type=float, default=80.0)
    parser.add_argument("--summary", type=Path)
    parser.add_argument(
        "--baseline-log",
        type=Path,
        help="output of nextest without a mutant, to show how long a test takes normally",
    )
    args = parser.parse_args(argv)
    if args.expected_shards < 1:
        parser.error("--expected-shards must be positive")
    if args.expected_mutants < 0:
        parser.error("--expected-mutants cannot be negative")
    if not 0.0 <= args.minimum_score <= 100.0:
        parser.error("--minimum-score must be between 0 and 100")
    return args


def load_object(path: Path) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as err:
        raise AggregateError(f"cannot read valid JSON from {path}: {err}") from err
    if not isinstance(value, dict):
        raise AggregateError(f"expected a JSON object in {path}")
    return value


def integer_field(data: dict[str, Any], key: str, path: Path) -> int:
    value = data.get(key)
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        raise AggregateError(f"{path}: {key} must be a non-negative integer")
    return value


def shard_totals(outcomes: dict[str, Any], path: Path) -> Totals:
    return Totals(
        caught=integer_field(outcomes, "caught", path),
        missed=integer_field(outcomes, "missed", path),
        timeout=integer_field(outcomes, "timeout", path),
        unviable=integer_field(outcomes, "unviable", path),
    )


def test_lines(text: str) -> list[tuple[str, float, str]]:
    """The status, seconds and name of each test that nextest reports in `text`."""
    lines = (TEST_LINE.match(line) for line in text.splitlines())
    return [(it["status"], float(it["seconds"]), it["test"]) for it in lines if it]


def failed_tests(log: str) -> dict[str, str] | None:
    """The tests that the summary at the end of `log` lists, with their status."""
    log = ANSI.sub("", log)
    summaries = list(SUMMARY_LINE.finditer(log))
    if not summaries:
        return None
    lines = test_lines(log[summaries[-1].start() :])
    return {test: status for status, _, test in lines if FAILED.search(status)}


def doubtful_catches(outcomes: dict[str, Any], path: Path, caught: int) -> Doubtful:
    """nextest stops a slow test at its own limit, and that alone is no proof (#1341)."""
    doubtful = Doubtful()
    seen = 0
    for outcome in outcomes.get("outcomes", []):
        if outcome.get("summary") != "CaughtMutant":
            continue
        seen += 1
        name = outcome["scenario"]["Mutant"]["name"]
        log_path = outcome.get("log_path")
        if not log_path:
            doubtful.unclear[name] = "no log is named"
            continue
        try:
            log = (path.parent / log_path).read_text(encoding="utf-8", errors="replace")
        except OSError:
            doubtful.unclear[name] = f"`{log_path}` is missing"
            continue
        failed = failed_tests(log)
        if failed is None:
            doubtful.unclear[name] = f"`{log_path}` has no summary of the tests"
        elif not failed:
            doubtful.unclear[name] = f"`{log_path}` names no failed test"
        elif all(RAN_OUT_OF_TIME.search(status) for status in failed.values()):
            doubtful.timed_out[name] = sorted(failed)
    if seen != caught:
        raise AggregateError(f"{path}: lists {seen} caught mutants, but counts {caught}")
    return doubtful


def validate_command_status(status: int, totals: Totals, path: Path) -> None:
    if status == 0:
        if totals.missed or totals.timeout:
            raise AggregateError(f"{path}: status 0 contradicts missed/timeout outcomes")
    elif status == 2:
        if totals.missed == 0 or totals.timeout:
            raise AggregateError(f"{path}: status 2 requires missed and no timeout outcomes")
    elif status == 3:
        if totals.timeout == 0:
            raise AggregateError(f"{path}: status 3 requires timeout outcomes")
    else:
        raise AggregateError(f"{path}: cargo-mutants failed with status {status}")


def collect(
    artifacts: Path, expected_shards: int, expected_mutants: int
) -> tuple[Totals, Doubtful]:
    """Adds up all shards. Raises if one is missing or contradicts itself."""
    status_paths = sorted(artifacts.rglob("mutation-status.json"))
    if len(status_paths) != expected_shards:
        raise AggregateError(
            f"expected {expected_shards} shard status files, found {len(status_paths)}"
        )

    seen: set[int] = set()
    selected_total = 0
    totals = Totals()
    doubtful = Doubtful()
    for status_path in status_paths:
        status = load_object(status_path)
        shard_index = integer_field(status, "shard_index", status_path)
        shard_count = integer_field(status, "shard_count", status_path)
        selected = integer_field(status, "selected_mutants", status_path)
        command_status = integer_field(status, "command_status", status_path)
        if shard_count != expected_shards:
            raise AggregateError(
                f"{status_path}: shard_count {shard_count} != {expected_shards}"
            )
        if shard_index >= expected_shards or shard_index in seen:
            raise AggregateError(f"{status_path}: duplicate/out-of-range shard {shard_index}")
        seen.add(shard_index)
        selected_total += selected

        outcomes_path = status_path.parent / "mutants-out" / "mutants.out" / "outcomes.json"
        outcomes = load_object(outcomes_path)
        outcome_total = integer_field(outcomes, "total_mutants", outcomes_path)
        current = shard_totals(outcomes, outcomes_path)
        if outcome_total != selected or current.classified != outcome_total:
            raise AggregateError(
                f"{outcomes_path}: selected/classified/total counts disagree "
                f"({selected}/{current.classified}/{outcome_total})"
            )
        validate_command_status(command_status, current, status_path)
        totals += current
        found = doubtful_catches(outcomes, outcomes_path, current.caught)
        doubtful.timed_out.update(found.timed_out)
        doubtful.unclear.update(found.unclear)

    if seen != set(range(expected_shards)):
        raise AggregateError("shard index set is incomplete")
    if selected_total != expected_mutants or totals.classified != expected_mutants:
        raise AggregateError(
            "planned/selected/classified mutant counts disagree "
            f"({expected_mutants}/{selected_total}/{totals.classified})"
        )

    return totals, doubtful


def mutation_score(totals: Totals, doubtful: Doubtful) -> float | None:
    """A doubtful catch counts neither as caught nor as missed."""
    caught = totals.caught - len(doubtful)
    scored = caught + totals.missed
    return 100.0 * caught / scored if scored > 0 else None


def enforce_policy(
    totals: Totals,
    score: float | None,
    expected_mutants: int,
    scope: str,
    minimum_score: float,
) -> None:
    if totals.timeout:
        raise AggregateError(f"scope has {totals.timeout} timed-out mutants")
    if scope in {"diff", "filtered"}:
        if totals.missed:
            raise AggregateError(
                f"{scope} scope has {totals.missed} missed mutants"
            )
    elif expected_mutants > 0:
        if score is None:
            raise AggregateError("full scope produced no viable scored mutants")
        if score < minimum_score:
            raise AggregateError(
                f"full-scope mutation score {score:.2f}% is below {minimum_score:.2f}%"
            )


def bullets(entries: list[str], limit: int | None) -> list[str]:
    shown = entries if limit is None else entries[:limit]
    lines = [f"- {entry}" for entry in shown]
    if len(shown) < len(entries):
        lines.append(f"- and {len(entries) - len(shown)} more: see the log of this job")
    return lines


def doubtful_sections(
    doubtful: Doubtful, baseline: dict[str, float], limit: int | None
) -> list[str]:
    lines: list[str] = []
    if doubtful.timed_out:
        entries = []
        for mutant, tests in sorted(doubtful.timed_out.items()):
            times = (
                f"`{test}` ({baseline[test]:.1f} s without the mutant)"
                if test in baseline
                else f"`{test}` (normal time unknown)"
                for test in tests
            )
            entries.append(f"`{mutant}`: {', '.join(times)}")
        lines += [
            "### Caught only by a test that ran out of time",
            "",
            "Check each by hand. A test that is normally fast hangs with the mutant, so that is a real",
            "catch. A test that is normally slow may only have met a slow runner.",
            "",
            *bullets(entries, limit),
            "",
        ]
    if doubtful.unclear:
        entries = [f"`{name}`: {why}" for name, why in sorted(doubtful.unclear.items())]
        lines += [
            "### Caught, but the log does not show by which test",
            "",
            *bullets(entries, limit),
            "",
        ]
    return lines


def markdown(
    totals: Totals,
    score: float | None,
    scope: str,
    doubtful: Doubtful,
    baseline: dict[str, float],
    limit: int | None = None,
) -> str:
    score_text = "N/A" if score is None else f"{score:.2f}%"
    return "\n".join(
        (
            "## Mutation Testing Summary",
            "",
            f"Scope: `{scope}`",
            "",
            "| Outcome | Count |",
            "| --- | ---: |",
            f"| Caught | {totals.caught - len(doubtful)} |",
            f"| Caught only by a test that ran out of time | {len(doubtful.timed_out)} |",
            f"| Caught, but the log does not show by which test | {len(doubtful.unclear)} |",
            f"| Missed | {totals.missed} |",
            f"| Timeout | {totals.timeout} |",
            f"| Unviable | {totals.unviable} |",
            f"| Mutation score | {score_text} |",
            "",
            *doubtful_sections(doubtful, baseline, limit),
        )
    )


def baseline_times(path: Path | None) -> dict[str, float]:
    """How long each test took without a mutant. Empty if that was not recorded."""
    try:
        text = "" if path is None else path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return {}
    lines = test_lines(ANSI.sub("", text))
    return {test: seconds for status, seconds, test in lines if not FAILED.search(status)}


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        totals, doubtful = collect(
            args.artifacts, args.expected_shards, args.expected_mutants
        )
        score = mutation_score(totals, doubtful)
        baseline = baseline_times(args.baseline_log)
        # Before the policy, because a run with missed mutants needs the report most.
        print(markdown(totals, score, args.scope, doubtful, baseline))
        if args.summary is not None:
            report = markdown(
                totals, score, args.scope, doubtful, baseline, LISTED_IN_SUMMARY
            )
            args.summary.write_text(report, encoding="utf-8")
        enforce_policy(
            totals, score, args.expected_mutants, args.scope, args.minimum_score
        )
    except AggregateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
