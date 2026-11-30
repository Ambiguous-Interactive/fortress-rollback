"""Contract tests for the reusable WASM runtime probe workflow (#705)."""

from __future__ import annotations

import re
from pathlib import Path

# check-tomllib-fallback hook enforces this pattern repo-wide.
try:
    import tomllib
except ImportError:  # pragma: no cover - exercised only on Python < 3.11
    try:
        import tomli as tomllib
    except ImportError:  # pragma: no cover - depends on local test deps
        tomllib = None

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = REPO_ROOT / ".github" / "workflows"
WASM_RUNTIME_WORKFLOW = WORKFLOWS / "ci-wasm-runtime.yml"
CARGO_LOCK = REPO_ROOT / "Cargo.lock"

BROWSER_TARGET = "wasm32-unknown-unknown"
WASIP1_TARGET = "wasm32-wasip1"
TARGET_EXPRESSION = "${{ inputs.target }}"


def _load(path: Path) -> dict:
    return yaml.safe_load(path.read_text(encoding="utf-8"))


def _triggers(workflow: dict) -> dict:
    on_block = workflow.get("on")
    if on_block is None:
        on_block = workflow.get(True)
    assert isinstance(on_block, dict)
    return on_block


def _locked_package_version(package_name: str) -> str:
    if tomllib is None:
        pytest.skip("tomllib/tomli not available")
    lock = tomllib.loads(CARGO_LOCK.read_text(encoding="utf-8"))
    versions = {
        package["version"]
        for package in lock["package"]
        if package["name"] == package_name
    }
    assert len(versions) == 1, f"{package_name} has {sorted(versions)} in Cargo.lock"
    return versions.pop()


def _step_by_name(job: dict, name: str) -> dict:
    return next(step for step in job["steps"] if step.get("name") == name)


def test_reusable_workflow_is_call_only_with_a_target_input() -> None:
    workflow = _load(WASM_RUNTIME_WORKFLOW)
    triggers = _triggers(workflow)

    assert set(triggers) == {"workflow_call"}, (
        "the runtime probes must be reusable, not directly triggered"
    )
    target = triggers["workflow_call"]["inputs"]["target"]
    assert target["required"] is True
    assert target["type"] == "string"


def test_probe_job_runs_on_linux_with_a_bounded_timeout() -> None:
    workflow = _load(WASM_RUNTIME_WORKFLOW)
    job = workflow["jobs"]["probe"]

    assert job["runs-on"] == "ubuntu-latest"
    assert job["timeout-minutes"] == 20
    assert workflow["permissions"] == {"contents": "read"}

    rust_step = _step_by_name(job, "Install Rust toolchain with WASM target")
    assert rust_step["uses"].startswith("dtolnay/rust-toolchain@")
    assert re.fullmatch(r"[0-9a-f]{40}", rust_step["uses"].split("@", 1)[1])
    assert rust_step["with"]["toolchain"] == "stable"
    assert rust_step["with"]["targets"] == TARGET_EXPRESSION


def test_browser_probe_uses_locked_wasm_bindgen_and_runner_chromedriver() -> None:
    job = _load(WASM_RUNTIME_WORKFLOW)["jobs"]["probe"]
    steps = job["steps"]

    install_step = _step_by_name(
        job, "Install wasm-bindgen CLI for browser runtime tests"
    )
    assert install_step["if"] == f"inputs.target == '{BROWSER_TARGET}'"
    assert install_step["uses"].startswith("taiki-e/install-action@")
    assert re.fullmatch(r"[0-9a-f]{40}", install_step["uses"].split("@", 1)[1])
    assert install_step["with"]["tool"] == (
        f"wasm-bindgen-cli@{_locked_package_version('wasm-bindgen')}"
    )

    test_step = _step_by_name(job, "Run browser WASM session runtime test")
    assert test_step["if"] == f"inputs.target == '{BROWSER_TARGET}'"
    assert test_step["id"] == "browser_session_runtime"
    assert test_step["timeout-minutes"] == 5
    assert test_step["env"]["TARGET"] == TARGET_EXPRESSION
    assert (
        test_step["env"]["CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER"]
        == "wasm-bindgen-test-runner"
    )
    assert test_step["env"]["WASM_BINDGEN_TEST_ONLY_WEB"] == "1"
    assert 'export CHROMEDRIVER="${CHROMEWEBDRIVER}/chromedriver"' in test_step["run"]
    assert "google-chrome --version" in test_step["run"]
    assert '"${CHROMEDRIVER}" --version' in test_step["run"]
    assert (
        "cargo test -p wasm-browser-smoke --features hot-join "
        '--target "$TARGET" --lib -- --nocapture'
    ) in test_step["run"]
    cargo_test_lines = [
        line for line in test_step["run"].splitlines() if "cargo test " in line
    ]
    assert len(cargo_test_lines) == 1, "the probe must run exactly one cargo test"
    assert cargo_test_lines[0].count("--lib") == 1
    assert "${{ inputs.target }}" not in test_step["run"]
    assert "set -euo pipefail" in test_step["run"]
    assert "tee -a test-results/wasm-browser-runtime.log" in test_step["run"]

    browser_source = (
        REPO_ROOT / "tests" / "wasm-browser-smoke" / "src" / "lib.rs"
    ).read_text(encoding="utf-8")
    assert "wasm_bindgen_test_configure!(run_in_browser);" in browser_source

    upload_step = _step_by_name(job, "Upload browser runtime failure diagnostics")
    assert upload_step["if"] == (
        "failure() && steps.browser_session_runtime.outcome == 'failure' && "
        f"inputs.target == '{BROWSER_TARGET}'"
    )
    assert upload_step["uses"] == "actions/upload-artifact@v7"
    assert upload_step["with"]["path"] == "test-results/wasm-browser-runtime.log"
    assert upload_step["with"]["retention-days"] == 7
    assert steps.index(install_step) < steps.index(test_step)


def test_wasip1_probe_builds_and_executes_the_fixture_under_wasmtime() -> None:
    job = _load(WASM_RUNTIME_WORKFLOW)["jobs"]["probe"]
    steps = job["steps"]

    install_step = _step_by_name(job, "Install wasmtime for the wasip1 runtime probe")
    assert install_step["if"] == f"inputs.target == '{WASIP1_TARGET}'"
    assert install_step["uses"].startswith("taiki-e/install-action@")
    assert re.fullmatch(r"[0-9a-f]{40}", install_step["uses"].split("@", 1)[1])
    assert install_step["with"]["tool"] == "wasmtime"

    probe_step = _step_by_name(job, "Run wasip1 replay runtime probe")
    assert probe_step["if"] == f"inputs.target == '{WASIP1_TARGET}'"
    assert probe_step["timeout-minutes"] == 10
    assert probe_step["env"]["TARGET"] == TARGET_EXPRESSION
    assert "set -euo pipefail" in probe_step["run"]
    assert (
        "cargo build -p fortress-replay-fixture --features hot-join "
        '--target "$TARGET" --bin wasip1-replay-probe'
    ) in probe_step["run"]
    assert (
        'wasmtime run "target/${TARGET}/debug/wasip1-replay-probe.wasm"'
    ) in probe_step["run"]
    assert "${{ inputs.target }}" not in probe_step["run"]
    assert steps.index(install_step) < steps.index(probe_step)


def test_target_input_is_validated_before_use() -> None:
    job = _load(WASM_RUNTIME_WORKFLOW)["jobs"]["probe"]
    validate_step = _step_by_name(job, "Validate target")
    steps = job["steps"]

    assert validate_step["env"]["TARGET"] == TARGET_EXPRESSION
    assert steps.index(validate_step) == 1, (
        "target validation must run before tool installation or probe commands"
    )
    run = validate_step["run"]
    assert "set -euo pipefail" in run
    assert BROWSER_TARGET in run
    assert WASIP1_TARGET in run
    assert "exit 1" in run
    assert "::error::" in run


def test_probe_steps_cannot_fail_open() -> None:
    job = _load(WASM_RUNTIME_WORKFLOW)["jobs"]["probe"]

    for step in job["steps"]:
        assert "continue-on-error" not in step, step.get("name")
        run = step.get("run", "")
        assert "|| true" not in run, step.get("name")
        assert "; true" not in run, step.get("name")
