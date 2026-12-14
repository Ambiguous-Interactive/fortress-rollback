#!/usr/bin/env python3
"""Unit tests for scripts/ci/agent-preflight.py."""

from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
from pathlib import Path

import pytest

scripts_dir = Path(__file__).parent.parent
spec = importlib.util.spec_from_file_location(
    "agent_preflight",
    scripts_dir / "ci" / "agent-preflight.py",
)
agent_preflight = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = agent_preflight
spec.loader.exec_module(agent_preflight)

PlannedCheck = agent_preflight.PlannedCheck
PYTHON_EXECUTABLE = agent_preflight.PYTHON_EXECUTABLE
PytestEnvironment = agent_preflight.PytestEnvironment
PytestInterpreter = agent_preflight.PytestInterpreter
execute_checks = agent_preflight.execute_checks
normalize_paths = agent_preflight.normalize_paths
plan_checks = agent_preflight.plan_checks
resolve_pytest_environment = agent_preflight.resolve_pytest_environment
venv_python = agent_preflight.venv_python


def _ids(checks: list[PlannedCheck]) -> list[str]:
    return [check.check_id for check in checks]


CHECK_TRIGGER_CASES: list[tuple[str, str]] = [
    ("plan-hygiene", "PLAN.md"),
    ("plan-hygiene", "scripts/hooks/check-plan-hygiene.py"),
    ("plan-hygiene", ".agents/skills/fortress-development/SKILL.md"),
    ("sync-version-check", "README.md"),
    ("workspace-lock-check", "Cargo.toml"),
    ("workspace-lock-check", "fuzz/Cargo.lock"),
    ("workspace-lock-check", "scripts/release/prepare_release.py"),
    ("release-automation-tests", "scripts/release/prepare_release.py"),
    ("release-automation-tests", "scripts/tests/test_release_branch.py"),
    ("release-automation-tests", "scripts/tests/test_main_ruleset.py"),
    ("release-automation-tests", ".github/rulesets/main-protection.json"),
    ("release-automation-tests", ".github/workflows/publish.yml"),
    ("release-automation-tests", ".github/workflows/ci-release-state.yml"),
    ("ci-toolchain-contract", ".github/actions/install-pinned-nightly/toolchain"),
    ("ci-toolchain-contract", ".github/actions/install-pinned-release/toolchain"),
    ("ci-toolchain-contract", ".github/workflows/ci-rust.yml"),
    ("ci-toolchain-contract", ".github/workflows/ci-security.yml"),
    ("advisory-dispositions", "supply-chain/advisory-dispositions.toml"),
    ("advisory-dispositions", "deny.toml"),
    ("advisory-dispositions", "scripts/ci/check-advisory-dispositions.py"),
    ("advisory-dispositions", "fuzz/Cargo.lock"),
    ("vscode-github-credential", "scripts/ci/vscode-github-token.py"),
    ("vscode-github-credential", "AGENTS.md"),
    ("validate-agent-skills", ".agents/skills/fortress-development/SKILL.md"),
    ("agent-skills-quality", ".agents/skills/dev-pipeline/SKILL.md"),
    ("actionlint", ".github/workflows/ci.yml"),
    ("changelog-unreleased-rule", "CHANGELOG.md"),
    ("wire-golden-immutable", "src/network/wire_golden_v1.rs"),
    ("wire-golden-immutable", "tests/network/wire_golden_legacy_0_9.rs"),
    ("wire-golden-immutable", "src/serialization_golden_bincode_2_0_1.rs"),
    ("wire-golden-immutable", "src/lib.rs"),
    ("vale-advisory", "docs/index.md"),
    ("link-check", "README.md"),
    ("doc-claims", "tests/common/channel_socket.rs"),
    ("advance-frame-error-handling", "tests/sessions/spectator.rs"),
    ("kani-violation-cost", "src/lib.rs"),
    ("tla-config-consistency", "specs/tla/DoubleFailureRelay.cfg"),
    ("tla-config-consistency", "specs/tla/README.md"),
    ("tla-config-consistency", "specs/tla/DoubleFailureRelay.tla"),
    ("tla-config-consistency", "scripts/docs/check-tla-config-consistency.py"),
    ("model-impact", "src/sessions/p2p_session.rs"),
    ("model-impact", "specs/tla/ChecksumExchange.tla"),
    ("model-impact", "docs/specs/verification-manifest.toml"),
    ("model-impact", "scripts/verification/model-impact.py"),
    ("network-timing-invariants", ".config/nextest.toml"),
    ("network-timing-invariants", ".github/workflows/ci-network-nightly.yml"),
    ("network-timing-invariants", "scripts/hooks/check-network-timing-invariants.py"),
    ("network-timing-invariants", "src/network/protocol/mod.rs"),
    ("network-timing-invariants", "src/network/protocol/tests.rs"),
    ("network-timing-invariants", "src/network/protocol/property_tests.rs"),
    ("network-timing-invariants", "tests/network/multi_process.rs"),
    ("tomllib-fallback", "scripts/hooks/check-toml.py"),
    ("ruff", "scripts/hooks/check-toml.py"),
    ("ruff", "scripts/example.pyi"),
    ("ruff", "scripts/example.ipynb"),
    ("ruff", ".github/actions/example/script.py"),
    ("ruff", "scripts/package/ruff.toml"),
    ("ruff", "ruff.toml"),
    ("ruff", "pyproject.toml"),
    ("ruff", ".ruff.toml"),
    ("ruff", ".gitignore"),
    ("ruff", "scripts/package/.gitignore"),
    ("ruff", "scripts/package/.ignore"),
    ("ruff", ".ignore"),
    ("ruff-contract", ".github/workflows/ci-quality.yml"),
    ("ruff-contract", "scripts/hooks/agent-ruff.py"),
    ("ruff-contract", "scripts/tests/test_agent_ruff.py"),
    ("mypy", "scripts/hooks/check-toml.py"),
    ("mypy", "scripts/example.pyi"),
    ("mypy", "mypy.ini"),
    ("mypy-contract", ".github/workflows/ci-quality.yml"),
    ("mypy-contract", "scripts/hooks/agent-mypy.py"),
    ("mypy-contract", "scripts/tests/test_agent_mypy.py"),
    ("cargo-shear", "Cargo.toml"),
    ("cargo-shear", "fuzz/Cargo.lock"),
    ("cargo-shear", ".cargo/config.toml"),
    ("cargo-shear", "tests/godot-emscripten/.cargo/config.toml"),
    ("cargo-shear", "scripts/release/workspace_locks.py"),
    ("cargo-shear", "src/lib.rs"),
    ("cargo-shear", "tests/godot-emscripten/src/lib.rs"),
    ("cargo-shear", "fuzz/fuzz_targets/fuzz_target_1.rs"),
    ("cargo-shear", "loom-tests/src/lib.rs"),
    ("cargo-shear-contract", ".github/workflows/ci-quality.yml"),
    ("cargo-shear-contract", "scripts/hooks/agent-cargo-shear.py"),
    ("cargo-shear-contract", "scripts/tests/test_agent_cargo_shear.py"),
    ("typos", "src/lib.rs"),
    ("typos", "README.md"),
]


@pytest.mark.parametrize(("expected_check_id", "changed_file"), CHECK_TRIGGER_CASES)
def test_plan_checks_trigger_matrix_includes_expected_check(
    expected_check_id: str,
    changed_file: str,
) -> None:
    checks = plan_checks({changed_file})
    check_ids = _ids(checks)
    assert expected_check_id in check_ids, (
        f"Expected {expected_check_id!r} for changed file {changed_file!r}; "
        f"planned checks were: {check_ids!r}"
    )


def test_plan_checks_runs_sync_version_for_version_surface_files() -> None:
    # README.md is a sync-version surface file but is NOT under docs/, so the
    # vale-advisory check should not trigger -- this isolates the
    # sync-version trigger from the docs/ trigger. It is a .md file, so the
    # link-check (which gates on .md/.rs) and the typos spell check (which
    # gates on text extensions) also run.
    checks = plan_checks({"README.md"})
    assert _ids(checks) == ["sync-version-check", "link-check", "doc-claims", "typos"]


def test_plan_checks_docs_markdown_triggers_sync_vale_and_link() -> None:
    """A docs/*.md file triggers version, vale, link, and spell checks."""
    checks = plan_checks({"docs/index.md"})
    assert _ids(checks) == [
        "sync-version-check",
        "vale-advisory",
        "link-check",
        "doc-claims",
        "typos",
    ]


def test_plan_checks_python_file_triggers_python_gates() -> None:
    """A standalone .py change triggers the Python-relevant gates.

    `.py` is deliberately NOT a sync-version surface extension, so neither
    sync-version-check nor the Rust/docs checks fire -- this isolates the
    Python gates: the tomllib fallback scanner, the blocking CI Ruff gate, the
    blocking CI mypy gate, and the spell check.
    """
    checks = plan_checks({"scripts/hooks/check-toml.py"})
    assert _ids(checks) == ["tomllib-fallback", "ruff", "mypy", "typos"]


def test_plan_checks_runs_ci_ruff_gate_for_python_files() -> None:
    checks = plan_checks({"scripts/hooks/check-toml.py"})
    ruff_check = next(check for check in checks if check.check_id == "ruff")

    assert ruff_check.command == [PYTHON_EXECUTABLE, "scripts/hooks/agent-ruff.py"]
    # Findings need a human decision (fix the call or add a scoped suppression),
    # so there is no safe blind auto-fix.
    assert ruff_check.fix_command is None
    assert "S603" in (ruff_check.fix_hint or "")


@pytest.mark.parametrize("config_file", ["ruff.toml", "pyproject.toml", ".ruff.toml"])
def test_plan_checks_runs_ruff_when_config_changes(config_file: str) -> None:
    assert "ruff" in _ids(plan_checks({config_file}))


@pytest.mark.parametrize(
    "changed_file",
    [
        "README.md",
        "docs/index.md",
        "src/lib.rs",
        "Cargo.toml",
        # A nested config outside the linted trees cannot change their result.
        "fuzz/pyproject.toml",
        # A nested gitignore outside the linted trees cannot change their result.
        "fuzz/.gitignore",
    ],
)
def test_plan_checks_skips_ruff_for_non_python_changes(changed_file: str) -> None:
    assert "ruff" not in _ids(plan_checks({changed_file}))


def test_ruff_gate_is_never_cache_keyed() -> None:
    """The version gate depends on external tool state, so it must always run."""
    assert "ruff" in agent_preflight.NON_CACHEABLE_CHECKS
    # A check that always executes needs no content-addressed input prefixes.
    assert "ruff" not in agent_preflight.CHECK_INPUT_PREFIXES


def test_plan_checks_runs_the_ruff_pin_contract_for_the_workflow_pin() -> None:
    """A ci-quality.yml-only pin bump must run the drift assertion."""
    checks = plan_checks({".github/workflows/ci-quality.yml"})
    contract = next(check for check in checks if check.check_id == "ruff-contract")

    assert contract.command[:3] == [
        PYTHON_EXECUTABLE,
        "-m",
        "pytest",
    ]
    assert "scripts/tests/test_agent_ruff.py" in contract.command
    assert "pinned_version_and_targets" in contract.command
    assert "ci-quality.yml" in (contract.fix_hint or "")


def test_ruff_contract_cache_covers_workflow_wrapper_and_test() -> None:
    paths = agent_preflight._check_input_paths(
        "ruff-contract",
        [
            ".github/workflows/ci-quality.yml",
            "scripts/hooks/agent-ruff.py",
            "scripts/tests/test_agent_ruff.py",
            "src/lib.rs",
        ],
    )

    assert ".github/workflows/ci-quality.yml" in paths
    assert "scripts/hooks/agent-ruff.py" in paths
    assert "scripts/tests/test_agent_ruff.py" in paths
    assert "src/lib.rs" not in paths


def test_ruff_contract_cache_inputs_match_the_pin_surface() -> None:
    """The trigger set and the cache-input set must not drift apart."""
    surfaces = {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-ruff.py",
        "scripts/tests/test_agent_ruff.py",
    }

    assert set(agent_preflight.CHECK_INPUT_PREFIXES["ruff-contract"]) == surfaces
    assert all(agent_preflight.is_ruff_pin_surface_file(path) for path in surfaces)
    assert not agent_preflight.is_ruff_pin_surface_file("scripts/ci/agent-preflight.py")


def test_ruff_ignore_files_trigger_only_inside_the_linted_trees() -> None:
    assert "ruff" in _ids(plan_checks({"scripts/package/.ignore"}))
    assert "ruff" in _ids(plan_checks({".ignore"}))
    assert "ruff" not in _ids(plan_checks({"fuzz/.ignore"}))


def test_plan_checks_runs_ci_mypy_gate_for_production_python() -> None:
    checks = plan_checks({"scripts/hooks/check-toml.py"})
    mypy_check = next(check for check in checks if check.check_id == "mypy")

    assert mypy_check.command == [PYTHON_EXECUTABLE, "scripts/hooks/agent-mypy.py"]
    # A strict-mode type error needs a human decision; there is no safe blind
    # auto-fix.
    assert mypy_check.fix_command is None
    assert "mypy.ini" in (mypy_check.fix_hint or "")


def test_plan_checks_runs_mypy_when_the_config_changes() -> None:
    assert "mypy" in _ids(plan_checks({"mypy.ini"}))


@pytest.mark.parametrize(
    "changed_file",
    [
        "README.md",
        "docs/index.md",
        "src/lib.rs",
        "Cargo.toml",
        # CI's mypy config does not type-check the actions tree.
        ".github/actions/example/script.py",
        # Neither does it type-check the excluded test tree via a nested config;
        # only `mypy.ini` selects the file set.
        "fuzz/pyproject.toml",
    ],
)
def test_plan_checks_skips_mypy_outside_the_scripts_tree(changed_file: str) -> None:
    assert "mypy" not in _ids(plan_checks({changed_file}))


def test_mypy_gate_is_never_cache_keyed() -> None:
    """The version gate depends on external tool state, so it must always run."""
    assert "mypy" in agent_preflight.NON_CACHEABLE_CHECKS
    # A check that always executes needs no content-addressed input prefixes.
    assert "mypy" not in agent_preflight.CHECK_INPUT_PREFIXES


def test_plan_checks_runs_the_mypy_pin_contract_for_the_workflow_pin() -> None:
    """A ci-quality.yml-only pin bump must run the drift assertion."""
    checks = plan_checks({".github/workflows/ci-quality.yml"})
    contract = next(check for check in checks if check.check_id == "mypy-contract")

    assert contract.command[:3] == [
        PYTHON_EXECUTABLE,
        "-m",
        "pytest",
    ]
    assert "scripts/tests/test_agent_mypy.py" in contract.command
    assert "pinned_requirements_and_command" in contract.command
    assert "ci-quality.yml" in (contract.fix_hint or "")


def test_mypy_contract_cache_covers_workflow_wrapper_and_test() -> None:
    paths = agent_preflight._check_input_paths(
        "mypy-contract",
        [
            ".github/workflows/ci-quality.yml",
            "scripts/hooks/agent-mypy.py",
            "scripts/tests/test_agent_mypy.py",
            "src/lib.rs",
        ],
    )

    assert ".github/workflows/ci-quality.yml" in paths
    assert "scripts/hooks/agent-mypy.py" in paths
    assert "scripts/tests/test_agent_mypy.py" in paths
    assert "src/lib.rs" not in paths


def test_mypy_contract_cache_inputs_match_the_pin_surface() -> None:
    """The trigger set and the cache-input set must not drift apart."""
    surfaces = {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-mypy.py",
        "scripts/tests/test_agent_mypy.py",
    }

    assert set(agent_preflight.CHECK_INPUT_PREFIXES["mypy-contract"]) == surfaces
    assert all(agent_preflight.is_mypy_pin_surface_file(path) for path in surfaces)
    assert not agent_preflight.is_mypy_pin_surface_file("scripts/ci/agent-preflight.py")


def test_plan_checks_runs_ci_cargo_shear_gate_for_manifest_changes() -> None:
    checks = plan_checks({"Cargo.toml"})
    shear_check = next(check for check in checks if check.check_id == "cargo-shear")

    assert shear_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/agent-cargo-shear.py",
    ]
    # Removing a dependency changes the workspace graph and can need a lock
    # update; the correct fix depends on intent, so no blind auto-fix.
    assert shear_check.fix_command is None
    assert "--deny-warnings" in (shear_check.fix_hint or "")


@pytest.mark.parametrize(
    "changed_file",
    [
        "fuzz/Cargo.toml",
        "loom-tests/Cargo.lock",
        "tests/godot-emscripten/Cargo.toml",
        ".cargo/config.toml",
        "tests/godot-emscripten/.cargo/config.toml",
        "scripts/release/workspace_locks.py",
        # Source-only edits can remove the last use of a dependency without
        # touching a manifest; CI runs cargo-shear for these trees.
        "src/lib.rs",
        "tests/godot-emscripten/src/lib.rs",
        "fuzz/fuzz_targets/fuzz_target_1.rs",
        "loom-tests/src/lib.rs",
    ],
)
def test_cargo_shear_surface_covers_every_workspace_input(changed_file: str) -> None:
    assert "cargo-shear" in _ids(plan_checks({changed_file}))


@pytest.mark.parametrize(
    "changed_file",
    [
        "README.md",
        "docs/index.md",
        "scripts/hooks/check-toml.py",
    ],
)
def test_plan_checks_skips_cargo_shear_for_unrelated_changes(
    changed_file: str,
) -> None:
    assert "cargo-shear" not in _ids(plan_checks({changed_file}))


def test_cargo_shear_gate_is_never_cache_keyed() -> None:
    """The version gate depends on external tool state, so it must always run."""
    assert "cargo-shear" in agent_preflight.NON_CACHEABLE_CHECKS
    # A check that always executes needs no content-addressed input prefixes.
    assert "cargo-shear" not in agent_preflight.CHECK_INPUT_PREFIXES


def test_plan_checks_runs_the_cargo_shear_pin_contract_for_the_workflow_pin() -> None:
    """A ci-quality.yml-only pin bump must run the drift assertion."""
    checks = plan_checks({".github/workflows/ci-quality.yml"})
    contract = next(
        check for check in checks if check.check_id == "cargo-shear-contract"
    )

    assert contract.command[:3] == [
        PYTHON_EXECUTABLE,
        "-m",
        "pytest",
    ]
    assert "scripts/tests/test_agent_cargo_shear.py" in contract.command
    assert "pinned_version_and_command" in contract.command
    assert "ci-quality.yml" in (contract.fix_hint or "")


def test_cargo_shear_contract_cache_covers_workflow_wrapper_and_test() -> None:
    paths = agent_preflight._check_input_paths(
        "cargo-shear-contract",
        [
            ".github/workflows/ci-quality.yml",
            "scripts/hooks/agent-cargo-shear.py",
            "scripts/tests/test_agent_cargo_shear.py",
            "src/lib.rs",
        ],
    )

    assert ".github/workflows/ci-quality.yml" in paths
    assert "scripts/hooks/agent-cargo-shear.py" in paths
    assert "scripts/tests/test_agent_cargo_shear.py" in paths
    assert "src/lib.rs" not in paths


def test_cargo_shear_contract_cache_inputs_match_the_pin_surface() -> None:
    """The trigger set and the cache-input set must not drift apart."""
    surfaces = {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-cargo-shear.py",
        "scripts/tests/test_agent_cargo_shear.py",
    }

    assert set(agent_preflight.CHECK_INPUT_PREFIXES["cargo-shear-contract"]) == surfaces
    assert all(
        agent_preflight.is_cargo_shear_pin_surface_file(path) for path in surfaces
    )
    assert not agent_preflight.is_cargo_shear_pin_surface_file(
        "scripts/ci/agent-preflight.py"
    )


def test_execute_checks_reruns_ruff_after_another_fix(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """The always-run gate must re-validate against the tree the fixes produced."""
    shared = tmp_path / "shared.txt"
    shared.write_text("stale\n", encoding="utf-8")
    ruff = PlannedCheck(
        check_id="ruff",
        description="ci ruff gate",
        command=["tool", "ruff"],
    )
    fixer = PlannedCheck(
        check_id="fixer-check",
        description="auto-fixable",
        command=["tool", "check"],
        fix_command=["tool", "fix"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        if command == ["tool", "fix"]:
            shared.write_text("fixed\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "ruff"]:
            return 0, ""
        return (0 if shared.read_text(encoding="utf-8") == "fixed\n" else 1), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(
        tmp_path,
        [ruff, fixer],
        auto_fix=True,
        cache_dir=tmp_path / "cache",
        paths=["shared.txt"],
    )

    assert code == 0
    assert calls.count(("tool", "ruff")) == 2
    assert calls.count(("tool", "fix")) == 1
    # Only the cacheable fixer leaves an entry; Ruff's re-validation must not
    # write a cache file that no run will ever read.
    assert len(list((tmp_path / "cache").glob("*.json"))) == 1


def test_execute_checks_never_reuses_a_cached_ruff_pass(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """A cached `ruff` pass would hide a removed or downgraded local binary."""
    source = tmp_path / "scripts" / "example.py"
    source.parent.mkdir(parents=True)
    source.write_text("value = 1\n", encoding="utf-8")
    check = PlannedCheck(
        check_id="ruff",
        description="ci ruff gate",
        command=["tool", "check"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        return 0, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)
    cache_dir = tmp_path / "cache"
    for _ in range(2):
        assert (
            execute_checks(
                tmp_path,
                [check],
                auto_fix=False,
                cache_dir=cache_dir,
                paths=["scripts/example.py"],
            )
            == 0
        )

    assert calls == [("tool", "check"), ("tool", "check")]
    # No dead cache entry: the result is never reused, so nothing is stored.
    assert list(cache_dir.glob("*.json")) == []


def test_plan_checks_runs_agent_skill_checks_for_skill_markdown() -> None:
    checks = plan_checks({".agents/skills/fortress-development/SKILL.md"})
    check_ids = _ids(checks)
    assert "sync-version-check" in check_ids
    assert "validate-agent-skills" in check_ids
    assert "agent-skills-quality" in check_ids


def test_plan_checks_runs_plan_hygiene_for_plan_changes() -> None:
    checks = plan_checks({"PLAN.md"})
    plan_check = next(check for check in checks if check.check_id == "plan-hygiene")
    assert plan_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-plan-hygiene.py",
    ]
    assert plan_check.fix_hint is not None


def test_plan_checks_runs_actionlint_for_workflow_files() -> None:
    checks = plan_checks({".github/workflows/ci.yml"})
    check_ids = _ids(checks)
    assert "sync-version-check" in check_ids
    assert "actionlint" in check_ids

    actionlint_check = next(check for check in checks if check.check_id == "actionlint")
    assert actionlint_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/actionlint.py",
    ]


@pytest.mark.parametrize(
    "changed_file",
    ["Cargo.toml", "loom-tests/Cargo.lock", "scripts/release/workspace_locks.py"],
)
def test_plan_checks_runs_full_workspace_lock_check(changed_file: str) -> None:
    checks = plan_checks({changed_file})
    lock_check = next(
        check for check in checks if check.check_id == "workspace-lock-check"
    )

    assert lock_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/release/workspace_locks.py",
        "check",
    ]
    assert "--no-deps" not in " ".join(lock_check.command)


def test_plan_checks_runs_release_state_machine_regressions() -> None:
    # Pin a serial interpreter: whether the ambient one has pytest-xdist must
    # not change the asserted file list (the parallel form is tested below).
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                PYTHON_EXECUTABLE, "current interpreter", True, version="9.2.0"
            ),
        )
    )
    checks = plan_checks(
        {"scripts/release/release_state.py"}, pytest_environment=environment
    )
    release_check = next(
        check for check in checks if check.check_id == "release-automation-tests"
    )

    assert release_check.command == [
        PYTHON_EXECUTABLE,
        "-m",
        "pytest",
        "scripts/tests/test_workspace_locks.py",
        "scripts/tests/test_prepare_release.py",
        "scripts/tests/test_release_policy.py",
        "scripts/tests/test_release_state.py",
        "scripts/tests/test_release_state_ci.py",
        "scripts/tests/test_release_checkpoint.py",
        "scripts/tests/test_publish_state.py",
        "scripts/tests/test_release_branch.py",
        "scripts/tests/test_main_ruleset.py",
        "scripts/tests/test_sync_issue_template_versions.py",
        "scripts/tests/test_issue_template_versions_wiring.py",
        "scripts/tests/test_release_workflows.py",
        "scripts/tests/test_protocol_baseline.py",
        "scripts/tests/test_check_changelog_release_ready.py",
        "scripts/tests/test_weekly_release.py",
        "scripts/tests/test_weekly_delivery.py",
        "--no-header",
        "-q",
    ]


def test_plan_checks_runs_ci_toolchain_contract_for_pin_changes() -> None:
    checks = plan_checks({".github/actions/install-pinned-nightly/toolchain"})
    toolchain_check = next(
        check for check in checks if check.check_id == "ci-toolchain-contract"
    )

    assert toolchain_check.command == [
        PYTHON_EXECUTABLE,
        "-m",
        "pytest",
        "scripts/tests/test_ci_toolchains.py",
        "--no-header",
        "-q",
    ]


def test_plan_checks_runs_advisory_disposition_policy_for_security_surfaces() -> None:
    checks = plan_checks({"supply-chain/advisory-dispositions.toml"})
    policy_check = next(
        check for check in checks if check.check_id == "advisory-dispositions"
    )

    assert policy_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/ci/check-advisory-dispositions.py",
    ]
    assert policy_check.fix_hint is not None


def test_plan_checks_runs_network_timing_invariants_for_timing_surfaces() -> None:
    checks = plan_checks(
        {
            ".config/nextest.toml",
            "src/network/protocol/mod.rs",
            "src/network/protocol/tests.rs",
            "src/network/protocol/property_tests.rs",
            "tests/network/multi_process.rs",
        }
    )
    timing_check = next(c for c in checks if c.check_id == "network-timing-invariants")
    assert timing_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-network-timing-invariants.py",
    ]
    assert timing_check.fix_hint is not None


def test_plan_checks_lints_complete_workflow_set_for_multiple_changes() -> None:
    checks = plan_checks({".github/workflows/ci.yml", ".github/workflows/lint.yaml"})
    actionlint_check = next(check for check in checks if check.check_id == "actionlint")
    assert actionlint_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/actionlint.py",
    ]


def test_plan_checks_does_not_pass_deleted_workflow_path_to_actionlint() -> None:
    checks = plan_checks(
        {".github/workflows/deleted.yml"},
        existing_files=set(),
    )
    actionlint_check = next(check for check in checks if check.check_id == "actionlint")
    assert actionlint_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/actionlint.py",
    ]


def test_plan_checks_does_not_pass_deleted_python_paths_to_scanner() -> None:
    checks = plan_checks(
        {"scripts/hooks/deleted.py"},
        existing_files=set(),
    )

    assert "tomllib-fallback" not in _ids(checks)
    assert _ids(checks) == ["ruff", "mypy", "typos"]


def test_plan_checks_does_not_pass_deleted_rust_paths_to_scanners() -> None:
    checks = plan_checks(
        {"src/deleted.rs"},
        existing_files=set(),
    )

    advance_check = next(
        check for check in checks if check.check_id == "advance-frame-error-handling"
    )
    unbounded_check = next(
        check for check in checks if check.check_id == "unbounded-alloc"
    )
    no_tracing_check = next(
        check for check in checks if check.check_id == "no-tracing-macros"
    )
    assert advance_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-advance-frame-error-handling.py",
    ]
    assert unbounded_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-unbounded-alloc.py",
    ]
    assert no_tracing_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-no-tracing-macros.py",
    ]


def test_plan_checks_runs_the_tracing_check_for_a_manifest_change() -> None:
    checks = plan_checks({"Cargo.toml"}, existing_files={"Cargo.toml"})

    no_tracing_check = next(
        check for check in checks if check.check_id == "no-tracing-macros"
    )
    assert no_tracing_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-no-tracing-macros.py",
    ]


def test_plan_checks_validates_collection_when_agent_skill_is_deleted() -> None:
    checks = plan_checks(
        {".agents/skills/deleted/SKILL.md"},
        existing_files=set(),
    )

    assert "validate-agent-skills" in _ids(checks)
    assert "agent-skills-quality" in _ids(checks)


def test_normalize_paths_preserves_leading_dot_segments() -> None:
    normalized = normalize_paths(
        {
            "./docs/index.md",
            ".agents/skills/fortress-development/SKILL.md",
            ".github/workflows/ci.yml",
        }
    )

    assert "docs/index.md" in normalized
    assert ".agents/skills/fortress-development/SKILL.md" in normalized
    assert ".github/workflows/ci.yml" in normalized


def test_plan_checks_returns_empty_for_non_matching_changes() -> None:
    checks = plan_checks({"notes/design.txtx"})
    assert checks == []


def test_plan_checks_skips_tla_consistency_for_non_surface_specs_file() -> None:
    # A non-(.tla/.cfg/README) file under specs/tla/ must NOT trigger the check.
    checks = plan_checks({"specs/tla/notes.txt"})
    assert "tla-config-consistency" not in _ids(checks)


def test_plan_checks_selects_tla_tools_digest_only_for_pin_surfaces() -> None:
    """The network reconciliation is selected by pin changes, not by `run_all`.

    An upstream TLA+ re-publish must not turn an unrelated handoff red, so the
    check is deliberately outside `run_all`; every file that can change the pin
    still selects it, which is what a rotation PR touches. `--full` adds the
    branch-diff selection in `main()` (#729), which this pure planner does not
    model.
    """
    for surface in (
        ".tla-tools-version",
        ".tla-tools-digest",
        ".devcontainer/Dockerfile",
        ".devcontainer/setup-tla-tools.sh",
        "scripts/ci/detect-tla-pin-changes.sh",
        "scripts/tests/test_check_tla_tools_digest.py",
        "scripts/tests/test_verify_tla.py",
        "scripts/verification/check-tla-tools-digest.py",
        "scripts/verification/fetch-tla-tools.sh",
        "scripts/verification/verify-tla.sh",
    ):
        assert "tla-tools-digest" in _ids(plan_checks({surface})), surface

    assert "tla-tools-digest" not in _ids(plan_checks({"specs/tla/README.md"}))
    assert "tla-tools-digest" not in _ids(plan_checks(set(), run_all=True))
    assert "tla-tools-digest" in agent_preflight.NON_CACHEABLE_CHECKS


def test_plan_checks_run_all_forces_all_checks() -> None:
    run_all_ids = _ids(plan_checks(set(), run_all=True))
    trigger_files = {changed_file for _, changed_file in CHECK_TRIGGER_CASES}
    matrix_ids = [
        check_id
        for check_id in _ids(plan_checks(trigger_files))
        if check_id not in agent_preflight.SELECTION_ONLY_CHECKS
    ]
    assert not set(run_all_ids) & agent_preflight.SELECTION_ONLY_CHECKS

    missing_from_run_all = sorted(set(matrix_ids) - set(run_all_ids))
    extra_in_run_all = sorted(set(run_all_ids) - set(matrix_ids))
    assert run_all_ids == matrix_ids, (
        "run_all check selection drifted from matrix-driven expectations. "
        f"missing={missing_from_run_all}, extra={extra_in_run_all}, "
        f"run_all={run_all_ids}, matrix={matrix_ids}"
    )
    assert len(run_all_ids) == len(set(run_all_ids)), (
        f"run_all produced duplicate check IDs: {run_all_ids}"
    )


def test_plan_checks_excludes_slow_interactive_commands() -> None:
    """Agent preflight must stay changed-file-aware and fast by default."""
    trigger_files = {changed_file for _, changed_file in CHECK_TRIGGER_CASES}
    commands = [" ".join(check.command) for check in plan_checks(trigger_files)]
    combined = "\n".join(commands)

    forbidden_fragments = [
        "cargo clippy",
        "cargo nextest",
        "cargo doc",
        "cargo hack",
    ]
    for fragment in forbidden_fragments:
        assert fragment not in combined


def test_plan_checks_runs_changelog_rule_when_changelog_changed() -> None:
    checks = plan_checks({"CHANGELOG.md"})
    check_ids = _ids(checks)
    assert "changelog-unreleased-rule" in check_ids
    assert (
        "sync-version-check" in check_ids
    )  # CHANGELOG.md is also a sync-version surface
    # No auto-fix for the changelog rule (semantic merge).
    rule_check = next(c for c in checks if c.check_id == "changelog-unreleased-rule")
    assert rule_check.fix_command is None
    assert rule_check.fix_hint is not None
    assert "Breaking" in rule_check.fix_hint


def test_plan_checks_runs_changelog_release_ready_budget_when_changelog_changed() -> None:
    # #987: a CHANGELOG.md-only diff must run the same 280-character entry
    # budget CI's Changelog Reminder enforces, not only the Unreleased rule.
    checks = plan_checks({"CHANGELOG.md"})
    budget = next(c for c in checks if c.check_id == "changelog-release-ready")
    assert budget.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-changelog-release-ready.py",
    ]
    assert budget.fix_command is None
    assert set(agent_preflight.CHECK_INPUT_PREFIXES["changelog-release-ready"]) == {
        "CHANGELOG.md",
        "Cargo.toml",
        "scripts/hooks/check-changelog-release-ready.py",
        "scripts/release/release_policy.py",
    }


@pytest.mark.parametrize(
    "surface",
    [
        "CHANGELOG.md",
        "Cargo.toml",
        "scripts/hooks/check-changelog-release-ready.py",
        "scripts/release/release_policy.py",
    ],
)
def test_changelog_release_ready_budget_is_planned_for_its_inputs(surface: str) -> None:
    # Kept out of CHECK_TRIGGER_CASES like tla-tools-digest: it is
    # deliberately not a run_all check.
    assert "changelog-release-ready" in _ids(plan_checks({surface})), surface


def test_changelog_release_ready_budget_is_not_planned_by_run_all_alone() -> None:
    # Right after a release [Unreleased] is empty and the budget fails; an
    # unrelated `--all` handoff must not go red on it.
    assert "changelog-release-ready" not in _ids(
        plan_checks({"docs/index.md"}, run_all=True)
    )
    assert "changelog-release-ready" in _ids(
        plan_checks({"CHANGELOG.md"}, run_all=True)
    )


def test_changelog_release_ready_budget_is_skipped_on_release_branches() -> None:
    # CI skips the step for release/v* heads, whose [Unreleased] is emptied
    # by prepare_release.
    checks = _ids(plan_checks({"CHANGELOG.md"}, release_branch=True))
    assert "changelog-release-ready" not in checks
    assert "changelog-unreleased-rule" in checks


def test_on_release_branch_reads_the_head_branch(tmp_path: Path) -> None:
    git = ["git", "-C", str(tmp_path)]
    identity = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.invalid",
        "-c",
        "commit.gpgsign=false",
    ]
    subprocess.run(["git", "init", "-q", "-b", "release/v1.2.3", str(tmp_path)], check=True)
    subprocess.run(
        [*git, *identity, "commit", "-q", "--allow-empty", "--no-verify", "-m", "x"],
        check=True,
    )
    assert agent_preflight.on_release_branch(tmp_path)
    subprocess.run([*git, "checkout", "-q", "-b", "feature"], check=True)
    assert not agent_preflight.on_release_branch(tmp_path)


def test_changelog_release_ready_budget_rejects_an_over_long_entry(tmp_path: Path) -> None:
    # The acceptance case from #987: a 300-character [Unreleased] entry fails
    # the command preflight plans for a CHANGELOG.md-only diff.
    entry = "- **Pre-existing:** " + "x" * 300
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text(
        "# Changelog\n\n## [Unreleased]\n\n### Fixed\n\n"
        + entry
        + "\n\n## [0.15.0] - 2026-12-01\n\n### Fixed\n\n- A released fix.\n",
        encoding="utf-8",
    )
    budget = next(
        c for c in plan_checks({"CHANGELOG.md"}) if c.check_id == "changelog-release-ready"
    )
    result = subprocess.run(
        [*budget.command, "--changelog", str(changelog), "--current-version", "0.15.0"],
        cwd=scripts_dir.parent,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 1, result.stdout + result.stderr
    assert "280-character budget" in result.stderr


def test_plan_checks_wire_golden_rule_checks_worktree_and_index() -> None:
    checks = plan_checks({"src/network/wire_golden_v1.rs"})
    rule = next(check for check in checks if check.check_id == "wire-golden-immutable")
    assert rule.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-wire-golden-immutable.py",
        "--local",
    ]


def test_plan_checks_skips_changelog_rule_for_unrelated_files() -> None:
    checks = plan_checks({"docs/index.md"})
    assert "changelog-unreleased-rule" not in _ids(checks)


def test_plan_checks_runs_vale_advisory_for_docs_files() -> None:
    checks = plan_checks({"docs/user-guide.md", "docs/migration.md"})
    check_ids = _ids(checks)
    assert "vale-advisory" in check_ids
    vale_check = next(c for c in checks if c.check_id == "vale-advisory")
    # The two docs files must be passed to the wrapper script.
    assert "docs/user-guide.md" in vale_check.command
    assert "docs/migration.md" in vale_check.command
    assert vale_check.command[0] == PYTHON_EXECUTABLE
    assert vale_check.command[1] == "scripts/hooks/agent-vale-advisory.py"


def test_plan_checks_skips_vale_advisory_when_no_docs_files() -> None:
    checks = plan_checks({"src/lib.rs"})
    assert "vale-advisory" not in _ids(checks)


def test_plan_checks_runs_link_check_for_markdown_files() -> None:
    """A .md change triggers the whole-tree link check."""
    checks = plan_checks({"docs/user-guide.md"})
    link_check = next(c for c in checks if c.check_id == "link-check")
    # check-links.py scans the whole tree, so it takes no per-file arguments.
    assert link_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/docs/check-links.py",
    ]
    # Detection + reporting only; no safe blind auto-fix.
    assert link_check.fix_command is None
    assert link_check.fix_hint is not None
    assert "private_intra_doc_links" in link_check.fix_hint


def test_plan_checks_runs_link_check_for_rust_files() -> None:
    """A .rs change triggers the link check (rustdoc intra-doc links)."""
    checks = plan_checks({"src/lib.rs"})
    assert "link-check" in _ids(checks)


def test_plan_checks_runs_rustdoc_links_for_rust_sources() -> None:
    """A source change mirrors the CI private/feature-gated rustdoc pass."""
    checks = plan_checks({"src/lib.rs"})
    rustdoc_check = next(c for c in checks if c.check_id == "rustdoc-links")
    assert rustdoc_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/docs/check-rustdoc-links.py",
    ]
    # Detection + reporting only; the correct link fix is visibility-dependent.
    assert rustdoc_check.fix_command is None
    assert rustdoc_check.fix_hint is not None
    assert "private_intra_doc_links" in rustdoc_check.fix_hint


def test_rustdoc_links_cache_includes_the_lockfile() -> None:
    """Dependency resolution changes can alter rustdoc link outcomes."""
    paths = agent_preflight._check_input_paths(
        "rustdoc-links", ["Cargo.lock", "src/lib.rs", "README.md"]
    )
    assert "Cargo.lock" in paths
    assert "src/lib.rs" in paths
    assert "README.md" not in paths


def test_plan_checks_skips_rustdoc_links_for_markdown_only_changes() -> None:
    checks = plan_checks({"docs/user-guide.md"})
    assert "rustdoc-links" not in _ids(checks)


@pytest.mark.parametrize(
    "changed_file", ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml"]
)
def test_plan_checks_runs_rustdoc_links_for_manifest_only_changes(
    changed_file: str,
) -> None:
    """Dependency/toolchain-only changes can still alter rustdoc resolution."""
    checks = plan_checks({changed_file})
    assert "rustdoc-links" in _ids(checks)


def test_plan_checks_runs_doc_claims_for_rust_files() -> None:
    """A .rs change triggers Rust semantic-claim checks."""
    checks = plan_checks({"src/lib.rs"})
    doc_claims_check = next(c for c in checks if c.check_id == "doc-claims")
    assert doc_claims_check.command == ["python3", "scripts/ci/check-doc-claims.py"]


@pytest.mark.parametrize(
    "changed_file",
    [
        "scripts/ci/check-doc-claims.py",
        "scripts/docs/check-protocol-version-claims.py",
        "scripts/hooks/check-rust-semantic-claims.py",
    ],
)
def test_plan_checks_runs_doc_claims_for_doc_claims_tooling(
    changed_file: str,
) -> None:
    """Semantic-claim tooling changes trigger the check they affect."""
    checks = plan_checks({changed_file})
    check_ids = _ids(checks)
    doc_claims_check = next(c for c in checks if c.check_id == "doc-claims")
    assert doc_claims_check.command == ["python3", "scripts/ci/check-doc-claims.py"]
    assert "advance-frame-error-handling" not in check_ids


def test_plan_checks_skips_link_check_for_unrelated_files() -> None:
    """Files that are neither .md nor .rs do not trigger the link check."""
    checks = plan_checks({"Cargo.toml"})
    assert "link-check" not in _ids(checks)


def test_plan_checks_runs_violation_site_baseline_for_rust_and_tooling_changes() -> (
    None
):
    for changed_file in [
        "src/lib.rs",
        "scripts/simulation/violation-site-baseline.tsv",
        "scripts/simulation/violation_sites.py",
    ]:
        checks = plan_checks({changed_file})
        baseline_check = next(
            check for check in checks if check.check_id == "violation-site-baseline"
        )
        assert baseline_check.command == [
            PYTHON_EXECUTABLE,
            "scripts/simulation/violation_sites.py",
            "--check",
        ]
        assert baseline_check.fix_hint is not None


def test_plan_checks_passes_rust_files_to_advance_frame_check() -> None:
    checks = plan_checks({"tests/sessions/spectator.rs", "src/lib.rs"})
    advance_check = next(
        check for check in checks if check.check_id == "advance-frame-error-handling"
    )

    assert advance_check.command == [
        PYTHON_EXECUTABLE,
        "scripts/hooks/check-advance-frame-error-handling.py",
        "src/lib.rs",
        "tests/sessions/spectator.rs",
    ]


def test_collect_changed_files_merges_all_git_sources(monkeypatch) -> None:
    def fake_git(_repo_root: Path, args: list[str]) -> set[str]:
        if args == ["diff", "--name-only"]:
            return {"unstaged.md"}
        if args == ["diff", "--cached", "--name-only"]:
            return {"staged.md"}
        if args == ["ls-files", "--others", "--exclude-standard"]:
            return {"untracked.md"}
        raise AssertionError(f"Unexpected git args: {args}")

    monkeypatch.setattr(agent_preflight, "git_output_lines", fake_git)

    changed = agent_preflight.collect_changed_files(Path("/repo"))

    assert changed == {"unstaged.md", "staged.md", "untracked.md"}


def test_main_refuses_to_guess_check_set_when_git_detection_fails(
    monkeypatch,
    capsys,
) -> None:
    def raise_detection_error(_repo_root: Path) -> set[str]:
        raise RuntimeError("git detection failed")

    def fail_plan(*_args, **_kwargs) -> list[PlannedCheck]:
        raise AssertionError("plan_checks must not run after git detection failure")

    monkeypatch.setattr(agent_preflight, "collect_changed_files", raise_detection_error)
    monkeypatch.setattr(agent_preflight, "plan_checks", fail_plan)

    code = agent_preflight.main([])

    assert code == 2
    captured = capsys.readouterr()
    assert "git detection failed" in captured.err
    assert "Refusing to guess a check set" in captured.err
    assert "Falling back" not in captured.err


def test_main_full_selects_committed_pin_rotation_for_reconciliation(
    monkeypatch,
) -> None:
    """A committed pin rotation must stay selected by `--full` (#729).

    `--full` passes no extant files to whole-tree tools, so the working-tree
    diff alone cannot see a rotation that is already committed. The branch diff
    has to select the deliberately non-`run_all` TLA+ reconciliation.
    """
    planned: list[tuple[set[str], bool, set[str] | None]] = []

    def capture(
        changed_files: set[str],
        *,
        run_all: bool = False,
        existing_files: set[str] | None = None,
        **_kwargs,
    ) -> list[PlannedCheck]:
        planned.append((set(changed_files), run_all, existing_files))
        return []

    def fake_git(_repo_root: Path, args: list[str]) -> set[str]:
        assert args == ["diff", "--name-only", "origin/main...HEAD"]
        return {".tla-tools-digest"}

    monkeypatch.setattr(agent_preflight, "collect_changed_files", lambda _root: set())
    monkeypatch.setattr(agent_preflight, "git_output_lines", fake_git)
    monkeypatch.setattr(agent_preflight, "plan_checks", capture)
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 0)

    code = agent_preflight.main(["--full"])

    assert code == 0
    # `--full` must still ask plan_checks to run every `run_all` check and must
    # not pass branch-local files as extant whole-tree inputs (#665).
    assert planned == [({".tla-tools-digest"}, True, set())]


def test_collect_full_selection_files_unions_worktree_and_branch(monkeypatch) -> None:
    monkeypatch.setattr(
        agent_preflight, "collect_changed_files", lambda _root: {"dirty.md"}
    )

    def fake_git(_repo_root: Path, args: list[str]) -> set[str]:
        assert args == ["diff", "--name-only", "origin/main...HEAD"]
        return {".tla-tools-digest"}

    monkeypatch.setattr(agent_preflight, "git_output_lines", fake_git)

    selected, note = agent_preflight.collect_full_selection_files(Path("/repo"))

    assert selected == {"dirty.md", ".tla-tools-digest"}
    assert note is None


def test_main_full_announces_branch_diff_fallback(monkeypatch, capsys) -> None:
    planned: list[set[str]] = []

    def fail_git(_repo_root: Path, _args: list[str]) -> set[str]:
        raise RuntimeError("origin/main is unavailable")

    def capture(changed_files: set[str], **_kwargs) -> list[PlannedCheck]:
        planned.append(set(changed_files))
        return []

    monkeypatch.setattr(
        agent_preflight,
        "collect_changed_files",
        lambda _root: {".tla-tools-digest"},
    )
    monkeypatch.setattr(agent_preflight, "git_output_lines", fail_git)
    monkeypatch.setattr(agent_preflight, "plan_checks", capture)
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 0)

    code = agent_preflight.main(["--full"])

    assert code == 0
    # A branch-diff failure must not discard an uncommitted pin rotation (#776).
    assert planned == [{".tla-tools-digest"}]
    captured = capsys.readouterr()
    assert "--full selection is incomplete" in captured.err
    assert "PR gate will reconcile the pin" in captured.err


def test_main_full_json_exposes_the_branch_selection(monkeypatch, capsys) -> None:
    def fake_git(_repo_root: Path, args: list[str]) -> set[str]:
        assert args == ["diff", "--name-only", "origin/main...HEAD"]
        return {".tla-tools-digest"}

    monkeypatch.setattr(agent_preflight, "collect_changed_files", lambda _root: set())
    monkeypatch.setattr(agent_preflight, "git_output_lines", fake_git)
    monkeypatch.setattr(agent_preflight, "plan_checks", lambda *_a, **_k: [])
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 0)

    code = agent_preflight.main(["--full", "--json"])

    assert code == 0
    payload = json.loads(capsys.readouterr().out.strip().splitlines()[-1])
    assert payload["changed_files"] == []
    assert payload["selection_files"] == [".tla-tools-digest"]


def test_execute_checks_auto_fix_retries_and_passes(monkeypatch) -> None:
    check = PlannedCheck(
        check_id="sync-version-check",
        description="version sync",
        command=["bash", "scripts/sync-version.sh", "--check"],
        fix_command=["bash", "scripts/sync-version.sh"],
        fix_hint="run sync",
    )

    calls: list[tuple[str, ...]] = []
    outcomes = {
        tuple(check.command): [1, 0],
        tuple(check.fix_command): [0],
    }

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        key = tuple(command)
        calls.append(key)
        values = outcomes[key]
        return values.pop(0), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(Path("/repo"), [check], auto_fix=True)

    assert code == 0
    assert calls == [
        tuple(check.command),
        tuple(check.fix_command),
        tuple(check.command),
    ]


def test_execute_checks_auto_fix_retry_failure_returns_error(monkeypatch) -> None:
    check = PlannedCheck(
        check_id="sync-version-check",
        description="version sync",
        command=["bash", "scripts/sync-version.sh", "--check"],
        fix_command=["bash", "scripts/sync-version.sh"],
        fix_hint="run sync",
    )

    outcomes = {
        tuple(check.command): [1, 2],
        tuple(check.fix_command): [0],
    }

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        key = tuple(command)
        values = outcomes[key]
        return values.pop(0), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    results: list[agent_preflight.CheckResult] = []
    code = execute_checks(Path("/repo"), [check], auto_fix=True, results=results)

    assert code == 1
    assert results[0].return_code == 2
    assert results[0].auto_fixed is False


def test_execute_checks_manual_fix_label_for_non_autofixable_checks(
    monkeypatch,
    capsys,
) -> None:
    check = PlannedCheck(
        check_id="validate-agent-skills",
        description="llm limit",
        command=["tool", "check"],
        fix_hint="split long file",
        fix_command=None,
    )

    def fake_run(_repo_root: Path, _command: list[str]) -> tuple[int, str]:
        return 1, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(Path("/repo"), [check], auto_fix=True)

    assert code == 1
    captured = capsys.readouterr()
    assert "manual-fix: split long file" in captured.err


def test_execute_checks_without_auto_fix_fails(monkeypatch) -> None:
    check = PlannedCheck(
        check_id="sync-version-check",
        description="version sync",
        command=["bash", "scripts/sync-version.sh", "--check"],
        fix_hint="run sync",
    )

    def fake_run(_repo_root: Path, _command: list[str]) -> tuple[int, str]:
        return 1, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(Path("/repo"), [check], auto_fix=False)

    assert code == 1


def test_check_cache_key_changes_with_input_content(tmp_path: Path) -> None:
    source = tmp_path / "src" / "lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text("fn one() {}\n", encoding="utf-8")
    check = PlannedCheck(
        check_id="unbounded-alloc",
        description="allocations",
        command=["tool", "check"],
    )

    first = agent_preflight.check_cache_key(tmp_path, check, ["src/lib.rs"])
    source.write_text("fn two() {}\n", encoding="utf-8")
    second = agent_preflight.check_cache_key(tmp_path, check, ["src/lib.rs"])

    assert first != second


@pytest.mark.parametrize(
    "input_path",
    [
        ".github/ISSUE_TEMPLATE/bug_report.yml",
        ".github/workflows/sync-issue-template.yml",
        ".github/workflows/ci-docs.yml",
    ],
)
def test_release_automation_cache_key_covers_wiring_inputs(
    tmp_path: Path, input_path: str
) -> None:
    """The wiring/release tests read these files, so their content must key."""
    check = PlannedCheck(
        check_id="release-automation-tests",
        description="release wiring",
        command=["tool", "check"],
    )
    source = tmp_path / input_path
    source.parent.mkdir(parents=True)
    source.write_text("one\n", encoding="utf-8")

    first = agent_preflight.check_cache_key(tmp_path, check, [input_path])
    source.write_text("two\n", encoding="utf-8")
    second = agent_preflight.check_cache_key(tmp_path, check, [input_path])

    assert first != second


def test_execute_checks_reuses_content_addressed_success(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = tmp_path / "src" / "lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text("fn one() {}\n", encoding="utf-8")
    check = PlannedCheck(
        check_id="unbounded-alloc",
        description="allocations",
        command=["tool", "check"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        return 0, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    first_results: list[agent_preflight.CheckResult] = []
    first = execute_checks(
        tmp_path,
        [check],
        auto_fix=False,
        results=first_results,
        cache_dir=tmp_path / "cache",
        paths=["src/lib.rs"],
    )
    second_results: list[agent_preflight.CheckResult] = []
    second = execute_checks(
        tmp_path,
        [check],
        auto_fix=False,
        results=second_results,
        cache_dir=tmp_path / "cache",
        paths=["src/lib.rs"],
    )

    assert first == 0
    assert second == 0
    assert calls == [("tool", "check")]
    assert first_results[0].cached is False
    assert second_results[0].cached is True
    assert "(cached)" in capsys.readouterr().out


def test_repository_paths_include_untracked_non_ignored_files(tmp_path: Path) -> None:
    """Cache inputs must cover new untracked files, but not gitignored ones."""
    subprocess.run(["git", "init", "-q", str(tmp_path)], check=True)
    (tmp_path / "tracked.txt").write_text("tracked\n", encoding="utf-8")
    (tmp_path / "untracked.txt").write_text("untracked\n", encoding="utf-8")
    (tmp_path / "ignored.txt").write_text("ignored\n", encoding="utf-8")
    (tmp_path / ".gitignore").write_text("ignored.txt\n", encoding="utf-8")
    subprocess.run(
        ["git", "-C", str(tmp_path), "add", "tracked.txt", ".gitignore"],
        check=True,
    )

    paths = agent_preflight.repository_paths(tmp_path)

    assert "tracked.txt" in paths
    assert "untracked.txt" in paths
    assert "ignored.txt" not in paths


def test_cache_input_paths_unions_explicit_and_untracked_paths(
    tmp_path: Path,
) -> None:
    """An explicit list must not hide a new working-tree file from the key."""
    subprocess.run(["git", "init", "-q", str(tmp_path)], check=True)
    (tmp_path / "docs").mkdir()
    (tmp_path / "docs" / "new-page.md").write_text("new\n", encoding="utf-8")

    paths = agent_preflight.cache_input_paths(tmp_path, ["src/lib.rs"])

    assert "src/lib.rs" in paths
    assert "docs/new-page.md" in paths


def test_execute_checks_rekeys_auto_fixed_success(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    """An auto-fix rewrites a cache input; the pass must key the fixed tree."""
    source = tmp_path / "input.txt"
    source.write_text("stale\n", encoding="utf-8")
    check = PlannedCheck(
        check_id="fixed-check",
        description="auto-fixable",
        command=["tool", "check"],
        fix_command=["tool", "fix"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        if command == ["tool", "fix"]:
            source.write_text("fixed\n", encoding="utf-8")
            return 0, ""
        return (0 if source.read_text(encoding="utf-8") == "fixed\n" else 1), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)
    cache_dir = tmp_path / "cache"

    fixed = execute_checks(
        tmp_path,
        [check],
        auto_fix=True,
        cache_dir=cache_dir,
        paths=["input.txt"],
    )
    assert fixed == 0
    assert calls == [("tool", "check"), ("tool", "fix"), ("tool", "check")]

    # Restore the stale content: the cached pass is for the fixed tree only.
    source.write_text("stale\n", encoding="utf-8")
    calls.clear()
    stale = execute_checks(
        tmp_path,
        [check],
        auto_fix=False,
        cache_dir=cache_dir,
        paths=["input.txt"],
    )

    assert stale == 1
    assert calls == [("tool", "check")]


def test_execute_checks_rechecks_dependent_after_auto_fix(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A dependent check must be re-evaluated when a fix rewrites its input."""
    shared = tmp_path / "shared.txt"
    shared.write_text("stale\n", encoding="utf-8")
    unrelated = tmp_path / "unrelated.txt"
    unrelated.write_text("stable\n", encoding="utf-8")
    dependent = PlannedCheck(
        check_id="dependent-check",
        description="reads the fixed input",
        command=["tool", "verify"],
    )
    fixer = PlannedCheck(
        check_id="fixer-check",
        description="auto-fixable",
        command=["tool", "check"],
        fix_command=["tool", "fix"],
    )
    untouched = PlannedCheck(
        check_id="untouched-check",
        description="reads an unrelated input",
        command=["tool", "other"],
    )
    calls: list[tuple[str, ...]] = []

    monkeypatch.setattr(
        agent_preflight,
        "CHECK_INPUT_PREFIXES",
        {
            **agent_preflight.CHECK_INPUT_PREFIXES,
            "dependent-check": ("shared.txt",),
            "fixer-check": ("shared.txt",),
            "untouched-check": ("unrelated.txt",),
        },
    )

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        if command == ["tool", "fix"]:
            shared.write_text("fixed\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "verify"]:
            return (0 if shared.read_text(encoding="utf-8") == "stale\n" else 1), ""
        if command == ["tool", "other"]:
            return 0, ""
        return (0 if shared.read_text(encoding="utf-8") == "fixed\n" else 1), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)
    results: list[agent_preflight.CheckResult] = []

    code = execute_checks(
        tmp_path,
        [dependent, fixer, untouched],
        auto_fix=True,
        results=results,
        cache_dir=tmp_path / "cache",
        paths=["shared.txt", "unrelated.txt"],
    )

    captured = capsys.readouterr()
    assert code == 1
    assert calls.count(("tool", "verify")) == 2
    assert calls.count(("tool", "check")) == 2
    assert calls.count(("tool", "fix")) == 1
    assert calls.count(("tool", "other")) == 1
    assert [result.check_id for result in results] == [
        "dependent-check",
        "fixer-check",
        "untouched-check",
    ]
    assert [result.return_code for result in results] == [1, 0, 0]
    assert captured.err.count("[FAIL] dependent-check") == 1
    assert "[PASS] dependent-check" not in captured.out
    assert captured.out.count("[PASS] fixer-check") == 1
    assert captured.out.count("[PASS] untouched-check") == 1


def test_execute_checks_rechecks_earlier_fix_after_later_fix(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Without cache keys, a later fix can invalidate an earlier fixed check."""
    shared = tmp_path / "shared.txt"
    shared.write_text("stale\n", encoding="utf-8")
    first = PlannedCheck(
        check_id="first-check",
        description="first fixer",
        command=["tool", "first"],
        fix_command=["tool", "first-fix"],
    )
    second = PlannedCheck(
        check_id="second-check",
        description="second fixer",
        command=["tool", "second"],
        fix_command=["tool", "second-fix"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        content = shared.read_text(encoding="utf-8")
        if command == ["tool", "first-fix"]:
            shared.write_text("first\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "second-fix"]:
            shared.write_text("second\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "first"]:
            return (0 if content == "first\n" else 1), ""
        return (0 if content == "second\n" else 1), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(
        tmp_path,
        [first, second],
        auto_fix=True,
        cache_dir=None,
        paths=["shared.txt"],
    )

    captured = capsys.readouterr()
    assert code == 1
    assert calls.count(("tool", "first")) == 3
    assert calls.count(("tool", "second")) == 2
    assert calls.count(("tool", "first-fix")) == 1
    assert calls.count(("tool", "second-fix")) == 1
    assert captured.err.count("[FAIL] first-check") == 1
    assert "[PASS] first-check" not in captured.out
    assert captured.out.count("[PASS] second-check") == 1


def test_execute_checks_rechecks_earlier_fix_after_failed_fix(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A failing later fix can still rewrite an earlier fixed check's input."""
    shared = tmp_path / "shared.txt"
    shared.write_text("stale\n", encoding="utf-8")
    first = PlannedCheck(
        check_id="first-check",
        description="first fixer",
        command=["tool", "first"],
        fix_command=["tool", "first-fix"],
    )
    second = PlannedCheck(
        check_id="second-check",
        description="second fixer",
        command=["tool", "second"],
        fix_command=["tool", "second-fix"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        content = shared.read_text(encoding="utf-8")
        if command == ["tool", "first-fix"]:
            shared.write_text("first\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "second-fix"]:
            shared.write_text("broken\n", encoding="utf-8")
            return 1, ""
        if command == ["tool", "first"]:
            return (0 if content == "first\n" else 1), ""
        return 1, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(
        tmp_path,
        [first, second],
        auto_fix=True,
        cache_dir=None,
        paths=["shared.txt"],
    )

    captured = capsys.readouterr()
    assert code == 1
    assert calls.count(("tool", "first")) == 3
    assert calls.count(("tool", "second")) == 2
    assert calls.count(("tool", "first-fix")) == 1
    assert calls.count(("tool", "second-fix")) == 1
    assert captured.err.count("[FAIL] first-check") == 1
    assert "[PASS] first-check" not in captured.out
    assert captured.err.count("[FIX ] Auto-fix did not resolve second-check.") == 1
    assert "Auto-fix did not resolve first-check" not in captured.err


def test_execute_checks_rechecks_cached_dependent_after_auto_fix(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A cached pass from the stale tree must not mask a post-fix failure."""
    shared = tmp_path / "shared.txt"
    shared.write_text("stale\n", encoding="utf-8")
    dependent = PlannedCheck(
        check_id="dependent-check",
        description="reads the fixed input",
        command=["tool", "verify"],
    )
    fixer = PlannedCheck(
        check_id="fixer-check",
        description="auto-fixable",
        command=["tool", "check"],
        fix_command=["tool", "fix"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        if command == ["tool", "fix"]:
            shared.write_text("fixed\n", encoding="utf-8")
            return 0, ""
        if command == ["tool", "verify"]:
            return (0 if shared.read_text(encoding="utf-8") == "stale\n" else 1), ""
        return (0 if shared.read_text(encoding="utf-8") == "fixed\n" else 1), ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)
    cache_dir = tmp_path / "cache"
    primed = execute_checks(
        tmp_path,
        [dependent],
        auto_fix=False,
        cache_dir=cache_dir,
        paths=["shared.txt"],
    )
    assert primed == 0
    calls.clear()
    capsys.readouterr()

    results: list[agent_preflight.CheckResult] = []
    code = execute_checks(
        tmp_path,
        [dependent, fixer],
        auto_fix=True,
        results=results,
        cache_dir=cache_dir,
        paths=["shared.txt"],
    )

    captured = capsys.readouterr()
    assert code == 1
    assert calls.count(("tool", "verify")) == 1
    assert calls.count(("tool", "check")) == 2
    assert calls.count(("tool", "fix")) == 1
    assert [result.return_code for result in results] == [1, 0]
    assert captured.err.count("[FAIL] dependent-check") == 1
    assert "[PASS] dependent-check" not in captured.out


def test_execute_checks_does_not_cache_failures(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    source = tmp_path / "src" / "lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text("fn one() {}\n", encoding="utf-8")
    check = PlannedCheck(
        check_id="unbounded-alloc",
        description="allocations",
        command=["tool", "check"],
    )
    calls: list[tuple[str, ...]] = []

    def fake_run(_repo_root: Path, command: list[str]) -> tuple[int, str]:
        calls.append(tuple(command))
        return 1, "failed"

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    first = execute_checks(
        tmp_path,
        [check],
        auto_fix=False,
        cache_dir=tmp_path / "cache",
        paths=["src/lib.rs"],
    )
    second = execute_checks(
        tmp_path,
        [check],
        auto_fix=False,
        cache_dir=tmp_path / "cache",
        paths=["src/lib.rs"],
    )

    assert first == 1
    assert second == 1
    assert calls == [("tool", "check"), ("tool", "check")]


def _fake_interpreter(
    executable: str,
    origin: str,
    has_pytest: bool,
    *,
    version: str | None = None,
    detail: str | None = None,
    has_xdist: bool = False,
) -> PytestInterpreter:
    return PytestInterpreter(
        executable=executable,
        origin=origin,
        has_pytest=has_pytest,
        version=version,
        detail=detail,
        has_xdist=has_xdist,
    )


def test_resolve_pytest_environment_prefers_current_interpreter(tmp_path: Path) -> None:
    calls: list[tuple[str, str]] = []

    def probe(executable: str, origin: str) -> PytestInterpreter:
        calls.append((executable, origin))
        return _fake_interpreter(executable, origin, True, version="9.0.3")

    environment = resolve_pytest_environment(
        tmp_path,
        current_executable="/usr/bin/python3",
        environ={"VIRTUAL_ENV": "/opt/venv"},
        probe=probe,
    )

    assert environment.selected is not None
    assert environment.selected.executable == "/usr/bin/python3"
    assert calls == [("/usr/bin/python3", "current interpreter")]
    assert environment.describe_selection() == "/usr/bin/python3 (pytest 9.0.3)"


def test_resolve_pytest_environment_falls_back_to_virtual_env(tmp_path: Path) -> None:
    activated_venv = tmp_path / "activated-venv"
    activated_python = venv_python(activated_venv)
    activated_python.parent.mkdir(parents=True)
    activated_python.write_text("", encoding="utf-8")
    calls: list[str] = []

    def probe(executable: str, origin: str) -> PytestInterpreter:
        calls.append(executable)
        if executable == str(activated_python):
            return _fake_interpreter(executable, origin, True, version="9.0.3")
        return _fake_interpreter(executable, origin, False, detail="pytest missing")

    environment = resolve_pytest_environment(
        tmp_path,
        current_executable="/usr/bin/python3",
        environ={"VIRTUAL_ENV": str(activated_venv)},
        probe=probe,
    )

    assert environment.selected is not None
    assert environment.selected.executable == str(activated_python)
    assert calls == ["/usr/bin/python3", str(activated_python)]
    assert "auto-selected" in environment.describe_selection()
    assert "/usr/bin/python3 (pytest missing)" in environment.describe_selection()


def test_resolve_pytest_environment_falls_back_to_repository_venv(
    tmp_path: Path,
) -> None:
    repository_python = venv_python(tmp_path / ".venv")
    repository_python.parent.mkdir(parents=True)
    repository_python.write_text("", encoding="utf-8")
    probed: list[str] = []

    def probe(executable: str, origin: str) -> PytestInterpreter:
        probed.append(executable)
        if executable == str(repository_python):
            return _fake_interpreter(executable, origin, True, version="9.0.3")
        return _fake_interpreter(executable, origin, False, detail="pytest missing")

    environment = resolve_pytest_environment(
        tmp_path,
        current_executable="/usr/bin/python3",
        environ={},
        probe=probe,
    )

    assert environment.selected is not None
    assert environment.selected.executable == str(repository_python)
    assert probed == ["/usr/bin/python3", str(repository_python)]


def test_resolve_pytest_environment_reports_missing_pytest_once(
    tmp_path: Path,
) -> None:
    repository_python = venv_python(tmp_path / ".venv")
    repository_python.parent.mkdir(parents=True)
    repository_python.write_text("", encoding="utf-8")

    def probe(executable: str, origin: str) -> PytestInterpreter:
        return _fake_interpreter(executable, origin, False, detail="pytest missing")

    environment = resolve_pytest_environment(
        tmp_path,
        current_executable="/usr/bin/python3",
        environ={},
        probe=probe,
    )

    assert environment.selected is None
    assert environment.available is False
    assert environment.describe_selection().startswith(
        "no interpreter with pytest and PyYAML"
    )
    missing = environment.describe_missing()
    assert "/usr/bin/python3" in missing
    assert str(repository_python) in missing
    assert "pytest missing" in missing


def test_resolve_pytest_environment_skips_missing_venv_without_probing(
    tmp_path: Path,
) -> None:
    probed: list[str] = []

    def probe(executable: str, origin: str) -> PytestInterpreter:
        probed.append(executable)
        return _fake_interpreter(executable, origin, False, detail="pytest missing")

    environment = resolve_pytest_environment(
        tmp_path,
        current_executable="/usr/bin/python3",
        environ={},
        probe=probe,
    )

    assert probed == ["/usr/bin/python3"]
    assert str(venv_python(tmp_path / ".venv")) in environment.describe_missing()
    assert "not found" in environment.describe_missing()


def test_plan_checks_uses_selected_pytest_interpreter() -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/opt/venv/bin/python",
                "repository .venv",
                True,
                version="9.0.3",
            ),
        )
    )

    checks = plan_checks(
        {"scripts/release/release_state.py"},
        pytest_environment=environment,
    )
    release_check = next(
        check for check in checks if check.check_id == "release-automation-tests"
    )

    assert release_check.command[:4] == [
        "/opt/venv/bin/python",
        "-m",
        "pytest",
        "scripts/tests/test_workspace_locks.py",
    ]


_XDIST_FLAGS = ["-n", "auto", "--dist", "worksteal"]
_PARALLEL_SUITES = ("release-automation-tests",)


def _planned_pytest_commands(*, has_xdist: bool) -> dict[str, list[str]]:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/opt/venv/bin/python",
                "repository .venv",
                True,
                version="9.2.0",
                has_xdist=has_xdist,
            ),
        )
    )
    checks = plan_checks(set(), run_all=True, pytest_environment=environment)
    return {
        check.check_id: check.command
        for check in checks
        if check.command[:3] == ["/opt/venv/bin/python", "-m", "pytest"]
    }


def test_release_suite_runs_in_parallel_when_xdist_is_available() -> None:
    """The serial release suite was the slowest --full check (50s; #889)."""
    commands = _planned_pytest_commands(has_xdist=True)

    for check_id in _PARALLEL_SUITES:
        assert commands[check_id][3:7] == _XDIST_FLAGS, commands[check_id]
    small_suites = set(commands) - set(_PARALLEL_SUITES)
    assert "ci-toolchain-contract" in small_suites
    for check_id in small_suites:
        # Worker start-up costs more than these small selections save.
        assert "-n" not in commands[check_id], (check_id, commands[check_id])


def test_pytest_suites_stay_serial_without_xdist() -> None:
    commands = _planned_pytest_commands(has_xdist=False)

    assert set(_PARALLEL_SUITES) <= set(commands)
    for check_id, command in commands.items():
        assert "-n" not in command, (check_id, command)


@pytest.mark.parametrize(
    ("probe_output", "expected"),
    [("9.2.0\nxdist", True), ("9.2.0\nno-xdist", False), ("9.2.0", False)],
    ids=["xdist", "no-xdist", "legacy-output"],
)
def test_probe_pytest_reports_xdist_availability(
    monkeypatch: pytest.MonkeyPatch,
    probe_output: str,
    expected: bool,
) -> None:
    monkeypatch.setattr(
        agent_preflight, "PYTEST_PROBE_COMMAND", f"print({probe_output!r})"
    )

    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is True
    assert interpreter.version == "9.2.0"
    assert interpreter.has_xdist is expected


def test_probe_pytest_detects_xdist_in_the_real_interpreter(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("PYTEST_DISABLE_PLUGIN_AUTOLOAD", raising=False)
    monkeypatch.delenv("PYTEST_ADDOPTS", raising=False)
    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is True
    assert interpreter.has_xdist is (importlib.util.find_spec("xdist") is not None)


# pytest disables entry-point autoload for any non-empty value, "0" included.
@pytest.mark.parametrize(
    ("variable", "value"),
    [
        ("PYTEST_DISABLE_PLUGIN_AUTOLOAD", "1"),
        ("PYTEST_DISABLE_PLUGIN_AUTOLOAD", "0"),
        ("PYTEST_ADDOPTS", "-p no:xdist"),
        ("PYTEST_ADDOPTS", "-q -pno:xdist"),
    ],
)
def test_probe_pytest_reports_no_xdist_when_pytest_will_not_load_it(
    monkeypatch: pytest.MonkeyPatch, variable: str, value: str
) -> None:
    """`-n auto` without a loaded xdist plugin is a usage error (PR #890)."""
    monkeypatch.delenv("PYTEST_DISABLE_PLUGIN_AUTOLOAD", raising=False)
    monkeypatch.delenv("PYTEST_ADDOPTS", raising=False)
    monkeypatch.setenv(variable, value)

    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is True
    assert interpreter.has_xdist is False


@pytest.mark.parametrize("autoload_disabled", [False, True])
def test_probe_xdist_verdict_matches_what_pytest_accepts(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, autoload_disabled: bool
) -> None:
    monkeypatch.delenv("PYTEST_ADDOPTS", raising=False)
    if autoload_disabled:
        monkeypatch.setenv("PYTEST_DISABLE_PLUGIN_AUTOLOAD", "1")
    else:
        monkeypatch.delenv("PYTEST_DISABLE_PLUGIN_AUTOLOAD", raising=False)
    interpreter = agent_preflight.probe_pytest(sys.executable, "test")
    if not interpreter.has_xdist:
        pytest.skip("the probe plans a serial run, which needs no plugin")
    (tmp_path / "test_sample.py").write_text("def test_ok():\n    pass\n")

    completed = subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            *agent_preflight.PYTEST_XDIST_ARGS,
            "-q",
            "-p",
            "no:cacheprovider",
            str(tmp_path / "test_sample.py"),
        ],
        capture_output=True,
        text=True,
        check=False,
        timeout=120,
        cwd=tmp_path,
    )

    assert completed.returncode == 0, completed.stdout + completed.stderr


def test_plan_checks_fails_closed_once_when_no_interpreter_has_pytest() -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/usr/bin/python3",
                "current interpreter",
                False,
                detail="pytest missing",
            ),
        )
    )

    checks = plan_checks(
        {
            "scripts/release/release_state.py",
            ".github/workflows/ci-rust.yml",
            "AGENTS.md",
        },
        pytest_environment=environment,
    )
    check_ids = _ids(checks)

    assert check_ids.count("python-test-environment") == 1
    for suppressed in (
        "release-automation-tests",
        "ci-toolchain-contract",
        "vscode-github-credential",
    ):
        assert suppressed not in check_ids

    environment_check = next(
        check for check in checks if check.check_id == "python-test-environment"
    )
    assert "sys.exit(1)" in " ".join(environment_check.command)
    assert environment_check.fix_hint is not None
    assert "/usr/bin/python3 (current interpreter; pytest missing)" in (
        environment_check.fix_hint
    )
    assert ".venv" in environment_check.fix_hint
    assert "pyyaml" in environment_check.fix_hint
    assert "--break-system-packages" in environment_check.fix_hint


def test_plan_checks_does_not_probe_for_non_pytest_changes(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def fail_resolution() -> PytestEnvironment:
        raise AssertionError("preflight must not resolve pytest for a docs-only change")

    monkeypatch.setattr(agent_preflight, "get_pytest_environment", fail_resolution)

    checks = plan_checks({"README.md"})

    assert "python-test-environment" not in _ids(checks)
    assert all("pytest" not in check.command for check in checks)


def test_main_prints_selected_pytest_interpreter(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/usr/bin/python3",
                "current interpreter",
                True,
                version="9.0.3",
            ),
        )
    )
    toy_check = PlannedCheck(
        check_id="toy",
        description="toy check",
        command=["python3", "-m", "pytest", "--version"],
    )
    monkeypatch.setattr(agent_preflight, "get_pytest_environment", lambda: environment)
    monkeypatch.setattr(agent_preflight, "plan_checks", lambda *_a, **_k: [toy_check])
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 0)

    code = agent_preflight.main(["--files", "README.md", "--no-cache"])

    assert code == 0
    assert "Python: /usr/bin/python3 (pytest 9.0.3)" in capsys.readouterr().out


def test_probe_pytest_reports_the_current_interpreter_version() -> None:
    interpreter = agent_preflight.probe_pytest(sys.executable, "current interpreter")

    assert interpreter.has_pytest is True
    assert interpreter.version


def test_probe_pytest_reports_a_missing_executable_without_raising(
    tmp_path: Path,
) -> None:
    interpreter = agent_preflight.probe_pytest(str(tmp_path / "missing-python"), "test")

    assert interpreter.has_pytest is False
    assert interpreter.detail is not None
    assert "cannot run" in interpreter.detail


def test_execute_checks_prints_the_python_environment_remedy(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    check = PlannedCheck(
        check_id="python-test-environment",
        description="run pytest-backed checks with an interpreter that can import pytest and PyYAML",
        command=[PYTHON_EXECUTABLE, "-m", "pytest", "--version"],
        fix_hint=(
            "No interpreter with pytest and PyYAML was found. Checked: /usr/bin/python3 (pytest missing)."
        ),
    )

    def fake_run(_repo_root: Path, _command: list[str]) -> tuple[int, str]:
        return 1, ""

    monkeypatch.setattr(agent_preflight, "run_check_command_captured", fake_run)

    code = execute_checks(Path("/repo"), [check], auto_fix=False, cache_dir=None)

    assert code == 1
    captured = capsys.readouterr()
    assert captured.err.count("[FAIL] python-test-environment") == 1
    assert (
        "manual-fix: No interpreter with pytest and PyYAML was found." in captured.err
    )


def test_main_json_includes_the_selected_pytest_interpreter(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/usr/bin/python3",
                "current interpreter",
                False,
                detail="pytest missing",
            ),
            _fake_interpreter(
                "/opt/venv/bin/python",
                "repository .venv",
                True,
                version="9.0.3",
            ),
        )
    )
    toy_check = PlannedCheck(
        check_id="toy",
        description="toy check",
        command=["python3", "-m", "pytest", "--version"],
    )
    monkeypatch.setattr(agent_preflight, "get_pytest_environment", lambda: environment)
    monkeypatch.setattr(agent_preflight, "plan_checks", lambda *_a, **_k: [toy_check])
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 0)

    code = agent_preflight.main(["--files", "README.md", "--no-cache", "--json"])

    captured = capsys.readouterr()
    assert code == 0
    assert "Python:" not in captured.out
    payload = json.loads(captured.out.strip().splitlines()[-1])
    assert payload["pytest"] == {
        "executable": "/opt/venv/bin/python",
        "origin": "repository .venv",
        "version": "9.0.3",
        "selection": (
            "/opt/venv/bin/python (repository .venv; pytest 9.0.3) "
            "[auto-selected; /usr/bin/python3 (pytest missing)]"
        ),
    }


def test_plan_checks_keeps_launching_interpreter_for_non_pytest_checks() -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/opt/venv/bin/python",
                "repository .venv",
                True,
                version="9.0.3",
            ),
        )
    )

    checks = plan_checks({"README.md"}, pytest_environment=environment)

    assert checks
    assert all(check.command[0] != "/opt/venv/bin/python" for check in checks)


def test_probe_pytest_reports_a_nonzero_probe(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(agent_preflight, "PYTEST_PROBE_COMMAND", "raise SystemExit(2)")

    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is False
    assert interpreter.detail == "pytest probe exited 2"


def test_probe_pytest_reports_a_missing_pytest_module(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        agent_preflight,
        "PYTEST_PROBE_COMMAND",
        "raise ModuleNotFoundError(\"No module named 'pytest'\")",
    )

    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is False
    assert interpreter.detail == "pytest missing"


def test_probe_pytest_reports_a_missing_pyyaml(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        agent_preflight,
        "PYTEST_PROBE_COMMAND",
        "raise ModuleNotFoundError(\"No module named 'yaml'\")",
    )

    interpreter = agent_preflight.probe_pytest(sys.executable, "test")

    assert interpreter.has_pytest is False
    assert interpreter.detail == "PyYAML missing"


def test_main_reports_the_failed_pytest_resolution(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    environment = PytestEnvironment(
        (
            _fake_interpreter(
                "/usr/bin/python3",
                "current interpreter",
                False,
                detail="pytest missing",
            ),
        )
    )
    environment_check = PlannedCheck(
        check_id="python-test-environment",
        description="run pytest-backed checks with an interpreter that can import pytest and PyYAML",
        command=[
            PYTHON_EXECUTABLE,
            "-c",
            "import sys; print('no interpreter with pytest and PyYAML'); sys.exit(1)",
        ],
        fix_hint="No interpreter with pytest and PyYAML was found.",
    )
    monkeypatch.setattr(agent_preflight, "get_pytest_environment", lambda: environment)
    monkeypatch.setattr(
        agent_preflight, "plan_checks", lambda *_a, **_k: [environment_check]
    )
    monkeypatch.setattr(agent_preflight, "execute_checks", lambda *_a, **_k: 1)

    code = agent_preflight.main(["--files", "README.md", "--no-cache", "--json"])

    captured = capsys.readouterr()
    assert code == 1
    payload = json.loads(captured.out.strip().splitlines()[-1])
    assert payload["pytest"] is not None
    assert payload["pytest"]["executable"] is None
    assert payload["pytest"]["selection"].startswith(
        "no interpreter with pytest and PyYAML"
    )

    human_code = agent_preflight.main(["--files", "README.md", "--no-cache"])

    human = capsys.readouterr()
    assert human_code == 1
    assert "Python: no interpreter with pytest and PyYAML" in human.out
