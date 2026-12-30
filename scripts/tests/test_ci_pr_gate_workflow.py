#!/usr/bin/env python3
"""Contract tests for the fast PR gate and merge-queue tiering."""

from __future__ import annotations

import json
import os
import re
import subprocess
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = REPO_ROOT / ".github" / "workflows"
PR_GATE = WORKFLOWS / "ci-pr.yml"
RULESET = REPO_ROOT / ".github" / "rulesets" / "main-protection.json"
KANI_CHANGE_SCRIPT = REPO_ROOT / "scripts" / "ci" / "detect-kani-changes.sh"
WASM_RUNTIME_CHANGE_SCRIPT = (
    REPO_ROOT / "scripts" / "ci" / "detect-wasm-runtime-changes.sh"
)
WASM_RUNTIME_WORKFLOW = "./.github/workflows/ci-wasm-runtime.yml"
SCRIPT_TESTS_WORKFLOW = "./.github/workflows/ci-script-tests.yml"
MSRV_WORKFLOW = "./.github/workflows/ci-msrv.yml"
TLA_PIN_CHANGE_SCRIPT = REPO_ROOT / "scripts" / "ci" / "detect-tla-pin-changes.sh"
BROWSER_TARGET = "wasm32-unknown-unknown"
WASIP1_TARGET = "wasm32-wasip1"

DEEP_WORKFLOWS = (
    "ci-rust.yml",
    "ci-verification.yml",
    "ci-safety.yml",
    "ci-mutation.yml",
    "ci-coverage.yml",
    "ci-benchmarks.yml",
    "ci-codeql.yml",
)


def _load(path: Path) -> dict:
    return yaml.safe_load(path.read_text(encoding="utf-8"))


def _triggers(workflow: dict) -> dict:
    on_block = workflow.get("on")
    if on_block is None:
        on_block = workflow.get(True)
    assert isinstance(on_block, dict)
    return on_block


def _pull_request_field_accesses(value: object) -> set[str]:
    """Return the pull-request fields referenced by workflow expressions.

    Parsing YAML first drops comments, so a prose mention cannot trip the
    check. Dot and bracket access are both collected.
    """
    fields: set[str] = set()
    if isinstance(value, dict):
        for item in value.values():
            fields |= _pull_request_field_accesses(item)
    elif isinstance(value, list):
        for item in value:
            fields |= _pull_request_field_accesses(item)
    elif isinstance(value, str):
        fields.update(
            re.findall(
                r"github\.event(?:\.pull_request|"
                r"\[\s*['\"]pull_request['\"]\s*\])"
                r"(?:\.|\[\s*['\"])([A-Za-z_]+)",
                value,
            )
        )
    return fields


def _git(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *args],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )


def _run_change_classifier(
    tmp_path: Path,
    script: Path,
    output_key: str,
    changed_paths: tuple[str, ...],
    base_sha: str | None = None,
) -> str:
    """Run a change classifier script against a scratch repo and base branch."""
    remote = tmp_path / "remote.git"
    repo = tmp_path / "repo"
    subprocess.run(
        ["git", "init", "--bare", str(remote)], check=True, capture_output=True
    )
    subprocess.run(["git", "init", str(repo)], check=True, capture_output=True)
    _git(repo, "config", "user.email", "kani-gate@example.invalid")
    _git(repo, "config", "user.name", "Kani Gate Test")
    (repo / "README.md").write_text("base\n", encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-m", "base")
    base = _git(repo, "rev-parse", "HEAD").stdout.strip()
    _git(repo, "remote", "add", "origin", str(remote))
    _git(repo, "push", "-q", "origin", "HEAD:refs/heads/main")

    for relative in changed_paths:
        path = repo / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("change\n", encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-m", "change")

    output = tmp_path / "github-output"
    output.write_text("", encoding="utf-8")
    env = os.environ.copy()
    env["BASE_SHA"] = base if base_sha is None else base_sha
    env["GITHUB_OUTPUT"] = str(output)
    result = subprocess.run(
        ["bash", str(script)],
        cwd=repo,
        env=env,
        check=True,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0
    lines = [line for line in output.read_text(encoding="utf-8").splitlines()]
    assert len(lines) == 1, lines
    key, _, value = lines[0].partition("=")
    assert key == output_key
    return value


def _run_kani_change_classifier(
    tmp_path: Path, changed_paths: tuple[str, ...], base_sha: str | None = None
) -> str:
    return _run_change_classifier(
        tmp_path, KANI_CHANGE_SCRIPT, "kani", changed_paths, base_sha
    )


def _run_wasm_runtime_change_classifier(
    tmp_path: Path, changed_paths: tuple[str, ...], base_sha: str | None = None
) -> str:
    return _run_change_classifier(
        tmp_path,
        WASM_RUNTIME_CHANGE_SCRIPT,
        "wasm_runtime",
        changed_paths,
        base_sha,
    )


def _run_tla_pin_change_classifier(
    tmp_path: Path, changed_paths: tuple[str, ...], base_sha: str | None = None
) -> str:
    return _run_change_classifier(
        tmp_path,
        TLA_PIN_CHANGE_SCRIPT,
        "tla_pin",
        changed_paths,
        base_sha,
    )


def test_pr_gate_runs_on_pull_requests_and_merge_groups() -> None:
    triggers = _triggers(_load(PR_GATE))
    assert "pull_request" in triggers
    assert "merge_group" in triggers
    assert set(triggers["pull_request"]["types"]) == {
        "opened",
        "synchronize",
        "reopened",
    }


def test_pr_gate_ignores_pull_request_body_edits() -> None:
    """A title/body edit cannot change the tested commit and must not re-run.

    `edited` was added in #554 solely so the rolling session-budget gate could
    re-read PR metadata. That gate was removed by operator request on
    2026-11-26, and no remaining job reads the PR body or title. If a future
    job needs either, re-add `edited` deliberately with a recorded rationale.

    `edited` also covers base-branch retargeting. A retargeted PR emits no
    `CI Gate` on the new base, so it cannot enter the merge queue until a push
    or close/reopen produces one. That fails closed: `main` requires `CI Gate`.
    """
    workflow = _load(PR_GATE)
    assert _pull_request_field_accesses(workflow).isdisjoint({"body", "title"})

    triggers = _triggers(workflow)
    assert "edited" not in triggers["pull_request"]["types"]


@pytest.mark.parametrize(
    ("expression", "expected"),
    (
        ("${{ github.event.pull_request.body }}", {"body"}),
        ("${{ github.event.pull_request['body'] }}", {"body"}),
        ('${{ github.event.pull_request["title"] }}', {"title"}),
        ("${{ github.event['pull_request'].body }}", {"body"}),
        ('${{ github.event["pull_request"]["title"] }}', {"title"}),
        ("${{ github.event.pull_request.base.sha }}", {"base"}),
    ),
)
def test_pull_request_field_scan_recognizes_dot_and_bracket_access(
    expression: str, expected: set[str]
) -> None:
    """The metadata guard must see both supported expression forms."""
    assert _pull_request_field_accesses({"env": {"VALUE": expression}}) == expected


def test_pr_gate_has_one_aggregate_required_job() -> None:
    workflow = _load(PR_GATE)
    jobs = workflow["jobs"]
    gate = jobs["gate"]

    assert gate["name"] == "CI Gate"
    assert gate["if"] == "always()"
    assert set(gate["needs"]) == {
        "changes",
        "fast",
        "script-tests",
        "msrv-check",
        "api-census",
        "wasm-check",
        "wasm-runtime",
        "tla-tools-pin",
        "kani-compile",
    }

    step = gate["steps"][0]
    assert step["env"]["NEEDS_JSON"] == "${{ toJSON(needs) }}"
    assert "all(.[];" in step["run"]
    assert '.result == "success"' in step["run"]
    assert '.result == "skipped"' in step["run"]
    assert '.result == "neutral"' in step["run"]


def test_script_tests_gate_every_pull_request_and_merge_group() -> None:
    """A pull request that breaks the script tests must not merge (#1214).

    #1212 merged although two of them failed: they ran only in a workflow that
    no rule requires.
    """
    jobs = _load(PR_GATE)["jobs"]
    job = jobs["script-tests"]

    assert job["uses"] == SCRIPT_TESTS_WORKFLOW
    # The gate accepts a skipped job, so nothing may skip this one.
    assert "if" not in job
    assert "needs" not in job
    assert "script-tests" in jobs["gate"]["needs"]

    called = _load(WORKFLOWS / Path(SCRIPT_TESTS_WORKFLOW).name)
    assert set(_triggers(called)) == {"workflow_call"}
    assert list(called["jobs"]) == ["run"]
    assert "if" not in called["jobs"]["run"]
    for step in called["jobs"]["run"]["steps"]:
        assert "if" not in step, step
        assert "||" not in step.get("run", ""), step
        assert step.get("continue-on-error") is not True, step


def test_docs_workflow_does_not_repeat_the_gated_script_tests() -> None:
    job = _load(WORKFLOWS / "ci-docs.yml")["jobs"]["script-tests"]

    assert job["uses"] == SCRIPT_TESTS_WORKFLOW
    assert job["if"] == (
        "github.event_name != 'pull_request' && github.event_name != 'merge_group'"
    )


def test_msrv_check_gates_every_pull_request_and_merge_group() -> None:
    """A change that the oldest supported Rust cannot build must not merge (#1311).

    #1318 was green and turned main red, because the check ran only after the merge.
    """
    workflow = _load(PR_GATE)
    jobs = workflow["jobs"]
    job = jobs["msrv-check"]

    assert "merge_group" in _triggers(workflow)
    assert job["name"] == "MSRV Check"
    assert job["uses"] == MSRV_WORKFLOW
    # The gate accepts a skipped job, so nothing may skip this one.
    assert "if" not in job
    assert "needs" not in job
    assert "msrv-check" in jobs["gate"]["needs"]

    called = _load(WORKFLOWS / Path(MSRV_WORKFLOW).name)
    assert set(_triggers(called)) == {"workflow_call"}
    assert list(called["jobs"]) == ["run"]
    run = called["jobs"]["run"]
    assert "if" not in run
    assert run.get("continue-on-error") is not True
    for step in run["steps"]:
        assert "if" not in step, step
        assert "||" not in step.get("run", ""), step
        assert "; true" not in step.get("run", ""), step
        assert step.get("continue-on-error") is not True, step

    # Without the override, rust-toolchain.toml selects the newer pinned Rust.
    msrv = "${{ steps.cargo-msrv.outputs.msrv }}"
    builds = [step for step in run["steps"] if "cargo " in step.get("run", "")]
    assert [step["run"].strip() for step in builds] == [
        "cargo check --all-targets",
        "cargo check --workspace --all-targets --features tokio,json,hot-join",
    ]
    assert all(step["env"]["RUSTUP_TOOLCHAIN"] == msrv for step in builds)
    source = next(step for step in run["steps"] if step.get("id") == "cargo-msrv")
    assert "rust-version" in source["run"]
    assert "Cargo.toml" in source["run"]


def test_msrv_check_still_runs_on_main() -> None:
    job = _load(WORKFLOWS / "ci-rust.yml")["jobs"]["msrv-check"]

    assert job["uses"] == MSRV_WORKFLOW
    assert job["if"] == (
        "github.event_name != 'pull_request' && github.event_name != 'merge_group'"
    )


def test_pr_gate_does_not_enforce_the_rolling_session_budget() -> None:
    """The rolling three-hour PR window was removed by operator request.

    The session lease still tracks the 180-minute clock and claimed PRs; the
    required gate now only aggregates the code checks.
    """
    jobs = _load(PR_GATE)["jobs"]
    assert "session-budget" not in jobs
    assert "session-budget" not in jobs["gate"]["needs"]


def test_pr_gate_compiles_the_cfg_kani_tree_without_running_proofs() -> None:
    jobs = _load(PR_GATE)["jobs"]
    compile_job = jobs["kani-compile"]

    assert compile_job["needs"] == "changes"
    assert compile_job["if"] == "needs.changes.outputs.kani == 'true'"
    assert "continue-on-error" not in compile_job

    uses = [step.get("uses", "") for step in compile_job["steps"]]
    runs = [step.get("run", "") for step in compile_job["steps"]]
    assert "./.github/actions/setup-kani" in uses
    assert any(run.strip() == "cargo kani --only-codegen" for run in runs)

    # The type-check must be able to fail the job: no `|| true` / `; true`
    # short circuit and no step-level continue-on-error.
    for step in compile_job["steps"]:
        assert "continue-on-error" not in step
        assert "||" not in step.get("run", "")
        assert "; true" not in step.get("run", "")


def test_pr_gate_compiles_the_browser_runtime_test_crate() -> None:
    jobs = _load(PR_GATE)["jobs"]
    runs = [step.get("run", "").strip() for step in jobs["wasm-check"]["steps"]]

    assert (
        "cargo check -p wasm-browser-smoke --features hot-join "
        "--target wasm32-unknown-unknown --lib --tests" in runs
    ), "the PR gate must compile the browser runtime tests it relies on"


def test_pr_gate_executes_the_wasm_runtime_probes() -> None:
    """The digest-pinned runtime probes must gate the PR and merge-group head."""
    jobs = _load(PR_GATE)["jobs"]
    job = jobs["wasm-runtime"]

    assert job["needs"] == "changes"
    assert job["if"] == "needs.changes.outputs.wasm_runtime == 'true'"
    assert job["uses"] == WASM_RUNTIME_WORKFLOW
    assert job["with"]["target"] == "${{ matrix.target }}"
    assert job["strategy"]["fail-fast"] is False
    assert set(job["strategy"]["matrix"]["target"]) == {
        BROWSER_TARGET,
        WASIP1_TARGET,
    }
    assert "password" not in job.get("with", {})

    changes = jobs["changes"]
    assert changes["outputs"]["wasm_runtime"] == (
        "${{ steps.wasm-runtime.outputs.wasm_runtime }}"
    )
    classifier = next(
        step for step in changes["steps"] if step.get("id") == "wasm-runtime"
    )
    assert classifier["run"] == ("bash scripts/ci/detect-wasm-runtime-changes.sh")
    assert "BASE_SHA" in classifier["env"]
    assert jobs["gate"]["needs"].count("wasm-runtime") == 1


def test_kani_compile_gate_path_detection_fails_closed() -> None:
    jobs = _load(PR_GATE)["jobs"]
    changes = jobs["changes"]

    assert changes["outputs"]["kani"] == "${{ steps.diff.outputs.kani }}"
    diff_step = next(step for step in changes["steps"] if step.get("id") == "diff")
    assert diff_step["run"] == "bash scripts/ci/detect-kani-changes.sh"
    assert "BASE_SHA" in diff_step["env"]


@pytest.mark.parametrize(
    ("changed_paths", "expected"),
    (
        (("src/lib.rs",), "true"),
        (("src/network/protocol/input_bytes.rs",), "true"),
        (("docs/user-guide.md",), "false"),
        (("Cargo.toml",), "true"),
        (("tests/network-peer/Cargo.toml",), "true"),
        ((".github/actions/install-pinned-nightly/action.yml",), "true"),
        ((".github/actions/install-pinned-nightly/toolchain",), "true"),
        ((".github/actions/setup-kani/action.yml",), "true"),
        ((".kani-version",), "true"),
    ),
)
def test_kani_change_classifier_matches_rust_and_build_inputs(
    tmp_path: Path, changed_paths: tuple[str, ...], expected: str
) -> None:
    assert _run_kani_change_classifier(tmp_path, changed_paths) == expected


def test_kani_change_classifier_fails_closed(tmp_path: Path) -> None:
    assert (
        _run_kani_change_classifier(
            tmp_path / "empty-base", ("docs/x.md",), base_sha=""
        )
        == "true"
    )
    assert (
        _run_kani_change_classifier(
            tmp_path / "bad-base", ("docs/x.md",), base_sha="0" * 40
        )
        == "true"
    )


@pytest.mark.parametrize(
    ("changed_paths", "expected"),
    (
        (("src/lib.rs",), "true"),
        (("tests/it/support/fixture.rs",), "true"),
        (("tests/replay-fixture/src/lib.rs",), "true"),
        (("tests/replay-fixture/Cargo.toml",), "true"),
        (("tests/wasm-browser-smoke/src/lib.rs",), "true"),
        ((".github/workflows/ci-wasm-runtime.yml",), "true"),
        ((".github/workflows/ci-rust.yml",), "true"),
        ((".github/workflows/ci-pr.yml",), "true"),
        (("Cargo.toml",), "true"),
        (("Cargo.lock",), "true"),
        (("scripts/ci/detect-wasm-runtime-changes.sh",), "true"),
        (("docs/user-guide.md",), "false"),
        (("README.md",), "false"),
    ),
)
def test_wasm_runtime_change_classifier_matches_probe_inputs(
    tmp_path: Path, changed_paths: tuple[str, ...], expected: str
) -> None:
    assert _run_wasm_runtime_change_classifier(tmp_path, changed_paths) == expected


def test_wasm_runtime_change_classifier_fails_closed(tmp_path: Path) -> None:
    assert (
        _run_wasm_runtime_change_classifier(
            tmp_path / "empty-base", ("docs/x.md",), base_sha=""
        )
        == "true"
    )
    assert (
        _run_wasm_runtime_change_classifier(
            tmp_path / "bad-base", ("docs/x.md",), base_sha="0" * 40
        )
        == "true"
    )


def test_pr_gate_reconciles_the_tla_tools_pin() -> None:
    """A wrong pin pair must fail before merge, not after (#665)."""
    jobs = _load(PR_GATE)["jobs"]
    job = jobs["tla-tools-pin"]

    assert job["needs"] == "changes"
    assert job["if"] == "needs.changes.outputs.tla_pin == 'true'"
    runs = [step.get("run", "").strip() for step in job["steps"]]
    assert "python3 scripts/verification/check-tla-tools-digest.py" in runs
    step = next(
        step
        for step in job["steps"]
        if step.get("run", "").strip()
        == "python3 scripts/verification/check-tla-tools-digest.py"
    )
    assert step["env"] == {"GH_TOKEN": "${{ github.token }}"}
    assert "continue-on-error" not in step

    changes = jobs["changes"]
    assert changes["outputs"]["tla_pin"] == (
        "${{ steps.tla-pin.outputs.tla_pin }}"
    )
    classifier = next(
        step for step in changes["steps"] if step.get("id") == "tla-pin"
    )
    assert classifier["run"] == "bash scripts/ci/detect-tla-pin-changes.sh"
    assert "BASE_SHA" in classifier["env"]
    assert jobs["gate"]["needs"].count("tla-tools-pin") == 1


@pytest.mark.parametrize(
    ("changed_paths", "expected"),
    (
        ((".tla-tools-version",), "true"),
        ((".tla-tools-digest",), "true"),
        (("scripts/verification/fetch-tla-tools.sh",), "true"),
        (("scripts/verification/verify-tla.sh",), "true"),
        (("scripts/verification/check-tla-tools-digest.py",), "true"),
        (("scripts/tests/test_check_tla_tools_digest.py",), "true"),
        ((".devcontainer/Dockerfile",), "true"),
        ((".devcontainer/setup-tla-tools.sh",), "true"),
        (("scripts/ci/detect-tla-pin-changes.sh",), "true"),
        (("src/lib.rs",), "false"),
        (("docs/user-guide.md",), "false"),
        (("README.md",), "false"),
    ),
)
def test_tla_pin_change_classifier_matches_pin_inputs(
    tmp_path: Path, changed_paths: tuple[str, ...], expected: str
) -> None:
    assert _run_tla_pin_change_classifier(tmp_path, changed_paths) == expected


def test_tla_pin_change_classifier_fails_closed(tmp_path: Path) -> None:
    assert (
        _run_tla_pin_change_classifier(
            tmp_path / "empty-base", ("docs/x.md",), base_sha=""
        )
        == "true"
    )
    assert (
        _run_tla_pin_change_classifier(
            tmp_path / "bad-base", ("docs/x.md",), base_sha="0" * 40
        )
        == "true"
    )


def test_pr_gate_runs_bench_setup() -> None:
    """#1087: listing bench targets runs each bench's setup.

    The fast gate compiles benches with clippy but never ran one, so a bench
    whose setup panicked failed only post-merge lanes (#1086).
    """
    steps = _load(PR_GATE)["jobs"]["fast"]["steps"]
    bench_steps = [step for step in steps if "--benches" in step.get("run", "")]

    assert [step["run"].strip() for step in bench_steps] == [
        "cargo nextest list --profile ci --benches --features tokio,json"
    ], "the fast gate must list (and so set up) every bench target"
    for step in bench_steps:
        assert "continue-on-error" not in step
        assert "||" not in step["run"]
        assert "; true" not in step["run"]


def test_pr_gate_does_not_run_deep_assurance() -> None:
    text = PR_GATE.read_text(encoding="utf-8")

    # The WASM runtime digest probes are the deliberate, narrow exception
    # (#705): they are cheap on Rust changes and catch a cross-target pin that
    # previously merged without a required check.
    for forbidden in (
        "cargo miri",
        "cargo mutants",
        "cargo tarpaulin",
        "TLA+ Model Checking",
        "CodeQL",
        "Godot Emscripten Browser",
        "--harness",
        "--tier",
        "--fail-fast",
    ):
        assert forbidden not in text, forbidden


def test_kani_version_has_one_authority() -> None:
    pin = (REPO_ROOT / ".kani-version").read_text(encoding="utf-8").strip()
    assert re.fullmatch(r"\d+\.\d+\.\d+", pin), pin

    setup = (REPO_ROOT / ".github" / "actions" / "setup-kani" / "action.yml").read_text(
        encoding="utf-8"
    )
    assert ".kani-version" in setup
    assert pin not in setup, "the composite action must not hardcode the version"
    assert setup.count("steps.pin.outputs.version") >= 4
    assert (
        'cargo install --locked kani-verifier --version "=${{ steps.pin.outputs.version }}"'
        in setup
    )
    install_step = next(
        step
        for step in yaml.safe_load(setup)["runs"]["steps"]
        if step.get("name") == "Install Kani with retry"
    )
    install_command = install_step["with"]["command"]
    # Setup must run on cache hits too (the restored binary's toolchain symlink
    # points into ~/.rustup, which the cache does not cover).
    assert "cargo kani setup" in install_command
    assert install_command.index("cargo kani setup") > install_command.index("fi")

    for workflow in WORKFLOWS.glob("*.yml"):
        text = workflow.read_text(encoding="utf-8")
        assert "KANI_VERSION" not in text, workflow.name
        assert pin not in text, f"{workflow.name} hardcodes the Kani version"


def test_deep_workflows_are_merge_queue_or_scheduled_only() -> None:
    for name in DEEP_WORKFLOWS:
        workflow = _load(WORKFLOWS / name)
        triggers = _triggers(workflow)
        if name == "ci-verification.yml":
            # The only PR job is the fast, Python-only model-impact gate. Every
            # heavy job must be explicitly gated off pull_request so the deep
            # suite still runs only on merge queue, main, and the schedule.
            assert "pull_request" in triggers
            assert "merge_group" in triggers
            jobs = workflow["jobs"]
            assert "model-impact" in jobs
            for job_name, job in jobs.items():
                if job_name == "model-impact":
                    continue
                assert job.get("if") == "github.event_name != 'pull_request'", job_name
            for step in jobs["model-impact"]["steps"]:
                run = step.get("run", "")
                assert not any(tool in run for tool in ("cargo", "kani", "java")), step
            continue
        if name == "ci-codeql.yml":
            # The cheap actions/python analyses run on PRs that touch scripts/**
            # or .github/** so test-only findings fail before the weekly schedule
            # can turn main red. Rust analysis compiles the crate and stays on
            # the schedule/dispatch path (pinned by test_ci_static_analysis.py).
            assert "pull_request" in triggers
            assert set(triggers["pull_request"]["paths"]) == {
                "scripts/**",
                ".github/**",
            }
            assert "schedule" in triggers
            continue
        rust_lanes = {f"ci-{lane}.yml" for lane in ("rust", "safety", "coverage")}
        assert name not in rust_lanes or "pull_request" in triggers
        if "pull_request" in triggers:
            # A new Rust version must pass every lane before it merges (#1303).
            assert set(triggers["pull_request"]["paths"]) == {
                "rust-toolchain.toml",
                ".github/actions/install-rust/**",
            }, f"{name} must not gate other pull requests"
        assert "merge_group" in triggers, f"{name} must validate merge queues"


def test_main_ruleset_requires_the_aggregate_gate() -> None:
    config = json.loads(RULESET.read_text(encoding="utf-8"))
    status_rule = next(
        rule for rule in config["rules"] if rule["type"] == "required_status_checks"
    )
    contexts = {
        check["context"]
        for check in status_rule["parameters"]["required_status_checks"]
    }
    assert contexts == {"Verify prepared release state", "CI Gate"}
