#!/usr/bin/env python3
"""Contracts for fail-closed mutation-result aggregation."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
AGGREGATOR = REPO_ROOT / "scripts" / "ci" / "aggregate_mutation_results.py"


SLOW = "crate::simulation lies::slow"
FAST = "crate module::fast"
# As nextest 0.9 prints it, with colors.
SUMMARY = "\x1b[31;1m     Summary\x1b[0m [   6.523s] 14/45 tests run: 12 passed, 2 failed\n"


def nextest_line(status: str, test: str, seconds: float = 0.5) -> str:
    return f"\x1b[31;1m{status:>12}\x1b[0m [{seconds:>8.3f}s] (14/45) \x1b[35;1m{test}\x1b[0m\n"


FAILED_LOG = nextest_line("PASS", SLOW) + SUMMARY + nextest_line("FAIL", FAST)


def write_shard(
    root: Path,
    index: int,
    shard_count: int,
    *,
    caught: int = 0,
    missed: int = 0,
    timeout: int = 0,
    unviable: int = 0,
    command_status: int | None = None,
    logs: dict[str, str | None] | None = None,
) -> None:
    """`logs` holds the log of each caught mutant by name, or `None` if it is missing."""
    if logs is None:
        logs = {f"src/a.rs:{line}:1: mutant": FAILED_LOG for line in range(caught)}
    caught = caught or len(logs)
    selected = caught + missed + timeout + unviable
    if command_status is None:
        command_status = 3 if timeout else (2 if missed else 0)
    shard = root / f"mutation-report-{index}-of-{shard_count}"
    outcomes = shard / "mutants-out" / "mutants.out"
    (outcomes / "log").mkdir(parents=True)
    listed: list[dict[str, object]] = [
        {"scenario": "Baseline", "summary": "Success", "log_path": "log/baseline.log"}
    ]
    for number, (name, log) in enumerate(logs.items()):
        log_path = f"log/{number}.log"
        if log is not None:
            (outcomes / log_path).write_text(log, encoding="utf-8")
        listed.append(
            {
                "scenario": {"Mutant": {"name": name}},
                "summary": "CaughtMutant",
                "log_path": log_path,
            }
        )
    (shard / "mutation-status.json").write_text(
        json.dumps(
            {
                "shard_index": index,
                "shard_count": shard_count,
                "selected_mutants": selected,
                "command_status": command_status,
            }
        ),
        encoding="utf-8",
    )
    (outcomes / "outcomes.json").write_text(
        json.dumps(
            {
                "total_mutants": selected,
                "caught": caught,
                "missed": missed,
                "timeout": timeout,
                "unviable": unviable,
                "outcomes": listed,
            }
        ),
        encoding="utf-8",
    )


def run_aggregator(
    artifacts: Path, expected_shards: int, expected_mutants: int, scope: str, *more: str
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            sys.executable,
            str(AGGREGATOR),
            str(artifacts),
            "--expected-shards",
            str(expected_shards),
            "--expected-mutants",
            str(expected_mutants),
            "--scope",
            scope,
            *more,
        ],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )


def test_complete_diff_without_survivors_passes(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 2, caught=3, unviable=1)
    write_shard(tmp_path, 1, 2, caught=2)

    result = run_aggregator(tmp_path, 2, 6, "diff")

    assert result.returncode == 0, result.stderr
    assert "| Caught | 5 |" in result.stdout
    assert "100.00%" in result.stdout


@pytest.mark.parametrize(
    ("outcomes", "message"),
    [
        ({"caught": 1, "missed": 1}, "missed"),
        ({"caught": 1, "timeout": 1}, "timed-out"),
    ],
)
def test_diff_survivor_or_timeout_fails(
    tmp_path: Path, outcomes: dict[str, int], message: str
) -> None:
    write_shard(tmp_path, 0, 1, **outcomes)

    result = run_aggregator(tmp_path, 1, 2, "diff")

    assert result.returncode != 0
    assert message in result.stderr


def test_full_scope_enforces_global_score_across_shards(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 2, caught=4, missed=1)
    write_shard(tmp_path, 1, 2, caught=3, missed=2)

    result = run_aggregator(tmp_path, 2, 10, "full")

    assert result.returncode != 0
    assert "70.00% is below 80.00%" in result.stderr


def test_full_scope_rejects_timeout_even_with_passing_score(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 1, caught=9, timeout=1)

    result = run_aggregator(tmp_path, 1, 10, "full")

    assert result.returncode != 0
    assert "1 timed-out mutants" in result.stderr


def test_missing_shard_fails(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 2, caught=1)

    result = run_aggregator(tmp_path, 2, 1, "full")

    assert result.returncode != 0
    assert "expected 2 shard status files, found 1" in result.stderr


def test_unexpected_cargo_mutants_status_fails(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 1, caught=1, command_status=70)

    result = run_aggregator(tmp_path, 1, 1, "full")

    assert result.returncode != 0
    assert "failed with status 70" in result.stderr


def test_count_mismatch_fails(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 1, caught=1)

    result = run_aggregator(tmp_path, 1, 2, "full")

    assert result.returncode != 0
    assert "planned/selected/classified mutant counts disagree" in result.stderr


def test_only_a_catch_by_nothing_but_slow_tests_is_listed(tmp_path: Path) -> None:
    """nextest stops a slow test at 60 s, so that alone does not prove a catch (#1341)."""
    slow = nextest_line("TIMEOUT", SLOW, 60.008)
    logs = {
        "src/a.rs:1:1: replace | with &": FAILED_LOG,
        "src/a.rs:2:2: replace + with -": nextest_line("FAIL", FAST) + SUMMARY + slow,
        "src/a.rs:3:3: delete !": SUMMARY + slow + nextest_line("FAIL", FAST),
        "src/a.rs:4:4: abort": SUMMARY + nextest_line("SIGABRT", FAST) + slow,
    }
    write_shard(tmp_path, 0, 1, logs=logs, missed=1)
    baseline = tmp_path / "baseline-tests.log"
    baseline.write_text(
        "2026-12-31T06:38:29.8559233Z " + nextest_line("PASS", SLOW, 36.47), encoding="utf-8"
    )
    summary = tmp_path / "summary.md"

    result = run_aggregator(
        tmp_path, 1, 5, "diff", "--baseline-log", str(baseline), "--summary", str(summary)
    )

    assert result.returncode == 1, "a mutant was missed"
    listed = [line for line in result.stdout.splitlines() if line.startswith("- ")]
    assert listed == [
        f"- `src/a.rs:2:2: replace + with -`: `{SLOW}` (36.5 s without the mutant)"
    ]
    assert "| Caught | 3 |" in result.stdout
    assert "| Caught only by a test that ran out of time | 1 |" in result.stdout
    assert "| Mutation score | 75.00% |" in result.stdout
    assert summary.read_text(encoding="utf-8").strip() == result.stdout.strip()


@pytest.mark.parametrize(
    ("log", "why"),
    [
        (None, "is missing"),
        ("the runner stopped\n", "has no summary of the tests"),
        (SUMMARY, "names no failed test"),
        (SUMMARY + nextest_line("NEWSTATUS", FAST), "names no failed test"),
    ],
)
def test_a_catch_without_a_readable_log_is_reported(
    tmp_path: Path, log: str | None, why: str
) -> None:
    write_shard(tmp_path, 0, 1, logs={"src/a.rs:1:1: one": log, "src/a.rs:2:2: two": FAILED_LOG})

    result = run_aggregator(tmp_path, 1, 2, "diff")

    assert result.returncode == 0, result.stderr
    assert f"- `src/a.rs:1:1: one`: `log/0.log` {why}" in result.stdout
    assert "| Caught | 1 |" in result.stdout
    assert "| Caught, but the log does not show by which test | 1 |" in result.stdout


def test_an_unknown_normal_time_is_said(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 1, logs={"src/a.rs:1:1: one": SUMMARY + nextest_line("TIMEOUT", SLOW)})

    result = run_aggregator(
        tmp_path, 1, 1, "diff", "--baseline-log", str(tmp_path / "none.log")
    )

    assert result.returncode == 0, result.stderr
    assert f"`{SLOW}` (normal time unknown)" in result.stdout
    assert "| Mutation score | N/A |" in result.stdout


def test_a_caught_mutant_without_an_entry_fails(tmp_path: Path) -> None:
    write_shard(tmp_path, 0, 1, caught=3, logs={"src/a.rs:1:1: one": FAILED_LOG})

    result = run_aggregator(tmp_path, 1, 3, "diff")

    assert result.returncode == 1
    assert "lists 1 caught mutants, but counts 3" in result.stderr


def test_a_long_list_is_cut_only_in_the_step_summary(tmp_path: Path) -> None:
    log = SUMMARY + nextest_line("TIMEOUT", SLOW)
    write_shard(tmp_path, 0, 1, logs={f"src/a.rs:{line}:1: x": log for line in range(503)})
    summary = tmp_path / "summary.md"

    result = run_aggregator(tmp_path, 1, 503, "diff", "--summary", str(summary))

    assert result.returncode == 0, result.stderr
    assert result.stdout.count("\n- `src/a.rs:") == 503
    text = summary.read_text(encoding="utf-8")
    assert text.count("\n- `src/a.rs:") == 500
    assert "\n- and 3 more: see the log of this job\n" in text
