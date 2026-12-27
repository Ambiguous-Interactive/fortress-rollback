#!/usr/bin/env python3
"""Structural contracts for bounded, fail-closed mutation CI."""

from __future__ import annotations

import json
import os
import re
import subprocess
import textwrap
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python <3.11 compatibility
    import tomli as tomllib

REPO_ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-mutation.yml"
MUTANTS_CONFIG = REPO_ROOT / ".cargo" / "mutants.toml"


def workflow_text() -> str:
    return WORKFLOW.read_text(encoding="utf-8")


def named_step(text: str, name: str) -> str:
    marker = f"      - name: {name}\n"
    start = text.index(marker)
    next_step = text.find("\n      - name: ", start + len(marker))
    next_job_match = re.search(
        r"(?m)^  [a-zA-Z0-9_-]+:\s*$", text[start + len(marker) :]
    )
    next_job = (
        start + len(marker) + next_job_match.start()
        if next_job_match is not None
        else -1
    )
    ends = [end for end in (next_step, next_job) if end != -1]
    return text[start : min(ends) if ends else len(text)]


def mutation_list_fragment(step: str, count_variable: str) -> str:
    """Extract the producer and normalization fragment from a workflow step."""
    lines = step.splitlines()
    start = next(
        index
        for index, line in enumerate(lines)
        if "cargo mutants --list --json" in line
    )
    end = next(
        index
        for index, line in enumerate(lines[start:], start=start)
        if line.strip() == "' mutation-list.json)\""
    )
    fragment = textwrap.dedent("\n".join(lines[start : end + 1]))
    return (
        "set -euo pipefail\n"
        "filter_args=()\n"
        'shard="0/1"\n'
        f"{fragment}\n"
        f'printf "count=%s\\n" "${{{count_variable}}}"\n'
    )


def test_workflow_pins_tool_and_runs_linux_only() -> None:
    text = workflow_text()

    assert text.count("version: 27.1.0") == 2
    assert "runs-on: ubuntu-latest" in text
    assert "macos-latest" not in text
    assert "windows-latest" not in text
    assert "continue-on-error" not in text


def test_workflow_uses_exact_head_diff_and_bounded_dynamic_shards() -> None:
    text = workflow_text()

    assert text.count("fetch-depth: 0") == 2
    expected_ref = (
        "github.event.merge_group.head_sha || "
        "github.event.pull_request.head.sha || github.sha"
    )
    assert text.count(expected_ref) == 3
    assert "git diff --binary --unified=0" in text
    assert "--in-diff mutation-scope.diff" in text
    assert "(expected_mutants + 49) / 50" in text
    assert "max_shards=192" in text
    assert 'corpus_ceiling="$((max_shards * 50))"' in text
    assert 'corpus_warning_at="$((corpus_ceiling * 4 / 5))"' in text
    assert 'shard_count" -gt "$max_shards"' in text
    assert "[range(0; $count)]" in text
    assert "max-parallel: 16" in text


def plan_step_script() -> str:
    """Extract the executable body of the full-corpus planning step."""
    step = named_step(workflow_text(), "Plan exact mutation corpus")
    match = re.search(r"(?m)^        run: \|\n", step)
    assert match is not None
    lines: list[str] = []
    for line in step[match.end() :].splitlines():
        if line.strip() and not line.startswith("          "):
            break
        lines.append(line)
    return textwrap.dedent("\n".join(lines))


def run_full_sweep_plan(
    tmp_path: Path, mutant_count: int
) -> tuple[subprocess.CompletedProcess[str], dict[str, str]]:
    """Run the real planning script against a synthetic full corpus."""
    fake_cargo = tmp_path / "cargo"
    fake_cargo.write_text(
        """#!/usr/bin/env bash
set -euo pipefail
python3 - "$FAKE_MUTANT_COUNT" <<'PY'
import json
import sys

print(json.dumps([{} for _ in range(int(sys.argv[1]))]))
PY
""",
        encoding="utf-8",
    )
    fake_cargo.chmod(0o755)
    output = tmp_path / "github-output.txt"
    summary = tmp_path / "github-summary.txt"
    env = os.environ.copy()
    env.update(
        {
            "PATH": f"{tmp_path}{os.pathsep}{env['PATH']}",
            "EVENT_NAME": "schedule",
            "TEST_TIMEOUT_SECONDS": "180",
            "GITHUB_OUTPUT": str(output),
            "GITHUB_STEP_SUMMARY": str(summary),
            "FAKE_MUTANT_COUNT": str(mutant_count),
        }
    )
    result = subprocess.run(
        ["bash", "-c", plan_step_script()],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    outputs: dict[str, str] = {}
    if output.exists():
        for line in output.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            outputs[key] = value
    return result, outputs


def documented_shard_ceiling() -> int:
    match = re.search(r"(?m)^          max_shards=(\d+)$", workflow_text())
    assert match is not None
    return int(match.group(1))


def test_full_sweep_plan_admits_the_current_full_corpus(tmp_path: Path) -> None:
    """The December 2026 scheduled corpus (5,823 mutants) must plan 117 shards."""
    result, outputs = run_full_sweep_plan(tmp_path, 5_823)

    assert result.returncode == 0, result.stdout + result.stderr
    assert outputs["expected-mutants"] == "5823"
    assert outputs["scope"] == "full"
    assert outputs["shard-count"] == "117"
    assert json.loads(outputs["shard-indexes"]) == list(range(117))


def test_full_sweep_plan_accepts_the_documented_ceiling(tmp_path: Path) -> None:
    ceiling = documented_shard_ceiling()

    result, outputs = run_full_sweep_plan(tmp_path, ceiling * 50)

    assert result.returncode == 0, result.stdout + result.stderr
    assert outputs["shard-count"] == str(ceiling)
    assert json.loads(outputs["shard-indexes"]) == list(range(ceiling))


def test_full_sweep_plan_fails_closed_above_the_documented_ceiling(
    tmp_path: Path,
) -> None:
    ceiling = documented_shard_ceiling()

    result, outputs = run_full_sweep_plan(tmp_path, ceiling * 50 + 1)

    assert result.returncode != 0
    assert "shard-count" not in outputs
    assert f"maximum is {ceiling}" in result.stdout + result.stderr


def test_full_sweep_plan_warns_above_eighty_percent_of_the_ceiling(
    tmp_path: Path,
) -> None:
    ceiling = documented_shard_ceiling()
    warning_at = ceiling * 50 * 4 // 5

    at_threshold, _ = run_full_sweep_plan(tmp_path, warning_at)
    assert at_threshold.returncode == 0, at_threshold.stdout + at_threshold.stderr
    assert "::warning" not in at_threshold.stdout

    above_threshold, outputs = run_full_sweep_plan(tmp_path, warning_at + 1)
    assert above_threshold.returncode == 0, (
        above_threshold.stdout + above_threshold.stderr
    )
    assert outputs["expected-mutants"] == str(warning_at + 1)
    assert "::warning title=Mutation corpus shard headroom::" in above_threshold.stdout
    assert f"above 80% of the {ceiling * 50}-mutant/{ceiling}-shard ceiling" in (
        above_threshold.stdout
    )
    summary = (tmp_path / "github-summary.txt").read_text(encoding="utf-8")
    assert f"Shard headroom: {warning_at + 1}/{ceiling * 50} mutants" in summary


def test_mutation_oracle_keeps_bench_and_example_targets() -> None:
    """Benches and examples contain setup assertions and tests; keep them in."""
    config = tomllib.loads(MUTANTS_CONFIG.read_text(encoding="utf-8"))
    baseline = named_step(workflow_text(), "Run authoritative baseline")

    assert config["additional_cargo_test_args"] == ["--all-targets"]
    assert "--all-targets" in baseline
    assert "--features tokio,json,hot-join,violation-census" in baseline


def test_runtime_flags_are_reproducible_and_list_only_json() -> None:
    text = workflow_text()
    step = named_step(text, "Run bounded mutation shard")
    runtime = step[step.index("          set +e") :]

    for flag in (
        "--no-shuffle",
        "--sharding round-robin",
        "--shard",
        "--baseline=skip",
        "--timeout",
        "--in-place",
    ):
        assert flag in runtime
    assert "--timeout-multiplier" not in step
    assert "--json" not in runtime
    assert "mutants-out/mutants.out/outcomes.json" in step
    assert "mutants-out/mutants.json" not in step
    assert 'pipeline_status=("${PIPESTATUS[@]}")' in step
    assert 'command_status="${pipeline_status[0]}"' in step
    assert 'tee_status="${pipeline_status[1]}"' in step


def test_mutant_list_normalization_behavior(tmp_path: Path) -> None:
    fake_cargo = tmp_path / "cargo"
    fake_cargo.write_text(
        """#!/usr/bin/env bash
set -euo pipefail
case "${FAKE_MUTANT_LIST_MODE}" in
  zero) exit 0 ;;
  valid) printf '%s\\n' '[{}, {}]' ;;
  malformed) printf '%s\\n' '{' ;;
  non_array) printf '%s\\n' '{}' ;;
  producer_failure) exit 42 ;;
  *) exit 64 ;;
esac
""",
        encoding="utf-8",
    )
    fake_cargo.chmod(0o755)
    env = os.environ.copy()
    env["PATH"] = f"{tmp_path}{os.pathsep}{env['PATH']}"

    cases = (
        ("zero", 0, "count=0\n"),
        ("valid", 0, "count=2\n"),
        ("malformed", None, ""),
        ("non_array", None, ""),
        ("producer_failure", 42, ""),
    )
    steps = (
        ("Plan exact mutation corpus", "expected_mutants"),
        ("Run bounded mutation shard", "selected_mutants"),
    )
    for step_name, count_variable in steps:
        fragment = mutation_list_fragment(named_step(workflow_text(), step_name), count_variable)
        for mode, expected_status, expected_output in cases:
            env["FAKE_MUTANT_LIST_MODE"] = mode
            result = subprocess.run(
                ["bash", "-c", fragment],
                cwd=tmp_path,
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )

            context = f"{step_name}/{mode}: {result.stderr}"
            if expected_status is None:
                assert result.returncode != 0, context
            else:
                assert result.returncode == expected_status, context
            assert result.stdout == expected_output, context


def test_baseline_and_summary_are_fail_closed() -> None:
    text = workflow_text()
    baseline = named_step(text, "Run authoritative baseline")
    summary = named_step(text, "Aggregate mutation policy")
    terminal = named_step(text, "Require successful baseline and shard jobs")

    assert "--no-capture" not in baseline
    assert "aggregate_mutation_results.py" in summary
    assert "--expected-shards" in summary
    assert "--expected-mutants" in summary
    assert 'BASELINE_RESULT" != "success"' in terminal
    assert 'SHARD_RESULT" != "success"' in terminal


def test_baseline_features_match_mutation_profile() -> None:
    config = tomllib.loads(MUTANTS_CONFIG.read_text(encoding="utf-8"))
    baseline = named_step(workflow_text(), "Run authoritative baseline")
    feature_match = re.search(r"--features\s+([^\s]+)", baseline)

    assert feature_match is not None
    assert set(feature_match.group(1).split(",")) == set(config["features"])


def test_untrusted_dispatch_values_are_passed_via_env_and_arrays() -> None:
    text = workflow_text()

    run_blocks = "\n".join(re.findall(r"(?ms)^        run: \|\n(.*?)(?=^      - |^  [a-z])", text))
    assert "${{ github.event.inputs" not in run_blocks
    assert 'filter_args+=(--file "$FILE_FILTER")' in text
    assert '"${filter_args[@]}"' in text


def test_kani_only_corpus_is_owned_by_formal_verification() -> None:
    config = tomllib.loads(MUTANTS_CONFIG.read_text(encoding="utf-8"))
    assert "src/proof_vec.rs" in config["exclude_globs"]
    assert "src/**/kani_*.rs" in config["exclude_globs"]
    assert "kani.*proof" in config["exclude_re"]

    missing_markers: list[str] = []
    declaration = re.compile(
        r"#\[cfg\(kani\)\]\s*"
        r"(?:(?://[^\n]*\n)\s*)*"
        r"(?P<marker>#\[cfg_attr\(any\(\), mutants::skip\)\]\s*)?"
        r"mod kani(?:_[a-z_]+)?_proofs\s*\{"
    )
    for source in (REPO_ROOT / "src").rglob("*.rs"):
        for match in declaration.finditer(source.read_text(encoding="utf-8")):
            if match.group("marker") is None:
                missing_markers.append(str(source.relative_to(REPO_ROOT)))
    assert not missing_markers, f"Kani proof modules lack cargo-mutants markers: {missing_markers}"
