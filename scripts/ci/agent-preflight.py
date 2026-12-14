#!/usr/bin/env python3
"""Changed-file-aware preflight checks for agentic workflows.

This script runs a small, high-signal set of validations before commit-time
hooks. It is intended for agent workflows that should catch issues early,
before hitting pre-commit failures.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from collections.abc import Callable, Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
from pathlib import Path

PYTHON_EXECUTABLE = sys.executable or "python3"
# Per-candidate bound; the resolver checks at most three interpreters, so a
# hung candidate adds at most three times this value to the preflight.
PYTEST_PROBE_TIMEOUT_SECONDS = 10
# The probe covers every third-party import the pytest-backed suites need:
# pytest itself and PyYAML (test_ci_toolchains.py imports yaml). A second line
# reports whether pytest will load the optional pytest-xdist plugin; it never
# fails the probe. The probe inherits the check's environment, so it mirrors
# pytest's own rules: any non-empty PYTEST_DISABLE_PLUGIN_AUTOLOAD skips
# entry-point plugins, and `-p no:xdist` in PYTEST_ADDOPTS blocks it. Either
# makes `-n` a usage error, so the check stays serial.
PYTEST_PROBE_COMMAND = (
    "import importlib.util, os, pytest, yaml; print(pytest.__version__); "
    "loads = importlib.util.find_spec('xdist') is not None"
    " and not os.environ.get('PYTEST_DISABLE_PLUGIN_AUTOLOAD')"
    " and 'no:xdist' not in os.environ.get('PYTEST_ADDOPTS', ''); "
    "print('xdist' if loads else 'no-xdist')"
)
# The release suite runs across workers when pytest-xdist is installed: it was
# the slowest --full check (50s serial vs 22s on 8 workers; issue #889). Small
# suites stay serial; ci-toolchain-contract takes 1.8s serial and 2.5s on
# workers. worksteal rebalances the uneven tail, matching CI's Script Tests job.
PYTEST_XDIST_ARGS = ("-n", "auto", "--dist", "worksteal")

SYNC_VERSION_EXTENSIONS = {
    ".rs",
    ".md",
    ".toml",
    ".yml",
    ".yaml",
    ".sh",
    ".txt",
    ".json",
}

# Text source extensions that `typos` (the CI spell-check gate) scans. Used only
# to decide WHETHER to run the whole-repo spell check, not to limit its scope --
# a change to any of these triggers the same repo-wide scan CI performs.
SPELLCHECK_EXTENSIONS = {
    ".rs",
    ".md",
    ".toml",
    ".yml",
    ".yaml",
    ".sh",
    ".py",
    ".txt",
    ".json",
}

CACHE_SCHEMA = "2"
DEFAULT_CACHE_DIR = (
    Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
    / "fortress-rollback"
    / "agent-preflight"
)

# Per-check input roots keep a cache hit useful when an unrelated file changes.
# Checks that intentionally scan repository-wide content fall back to the full
# tracked tree. Every file a check reads must appear here (or in
# CACHE_WALK_PREFIXES): these keys are also the revalidation oracle after an
# auto-fix rewrites the tree.
CHECK_INPUT_PREFIXES: dict[str, tuple[str, ...]] = {
    "plan-hygiene": (
        "PLAN.md",
        ".agents/skills/fortress-development/",
        ".agents/skills/dev-pipeline/",
        ".agents/skills/dst/",
        "scripts/hooks/check-plan-hygiene.py",
        "scripts/tests/test_plan_hygiene.py",
    ),
    "workspace-lock-check": (
        "Cargo.toml",
        "Cargo.lock",
        "fuzz/Cargo.lock",
        "loom-tests/Cargo.lock",
        "tests/network-peer/Cargo.toml",
        "tests/replay-fixture/Cargo.toml",
        "tests/wasm-browser-smoke/Cargo.toml",
        "scripts/release/workspace_locks.py",
    ),
    "release-automation-tests": (
        "scripts/release/",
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
        "scripts/hooks/check-changelog-release-ready.py",
        ".github/workflows/",
        ".github/rulesets/",
        ".github/ISSUE_TEMPLATE/",
    ),
    "ci-toolchain-contract": (
        ".github/actions/",
        ".github/workflows/",
        ".tla-tools-version",
        ".tla-tools-digest",
        "rust-toolchain.toml",
        "scripts/tests/test_ci_toolchains.py",
    ),
    "advisory-dispositions": (
        "Cargo.toml",
        "Cargo.lock",
        "deny.toml",
        "supply-chain/",
        "scripts/ci/check-advisory-dispositions.py",
    ),
    "validate-agent-skills": (".agents/skills/", "scripts/hooks/validate-agent-skills.py"),
    "vscode-github-credential": (
        "scripts/ci/vscode-github-token.py",
        "scripts/tests/test_vscode_github_token.py",
        "AGENTS.md",
        "CLAUDE.md",
        ".github/copilot-instructions.md",
        ".cursorrules",
    ),
    "agent-skills-quality": (
        ".agents/skills/",
        "scripts/docs/check-agent-skills.sh",
        "scripts/docs/check_agent_skills.py",
    ),
    "actionlint": (".github/workflows/", ".github/actions/"),
    "changelog-unreleased-rule": (
        "CHANGELOG.md",
        "scripts/hooks/check-changelog-unreleased.py",
    ),
    "changelog-release-ready": (
        "CHANGELOG.md",
        "Cargo.toml",
        "scripts/hooks/check-changelog-release-ready.py",
        "scripts/release/release_policy.py",
    ),
    "wire-golden-immutable": (
        "src/network/wire_golden",
        "tests/network/wire_golden",
        "scripts/hooks/check-wire-golden-immutable.py",
    ),
    "vale-advisory": ("docs/", ".vale/", ".vale.ini"),
    "link-check": ("docs/", "src/", "tests/", "README.md"),
    "rustdoc-links": (
        "src/",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "scripts/docs/check-rustdoc-links.py",
        "scripts/build/cargo_linker.py",
    ),
    "doc-claims": (
        "src/",
        "tests/",
        "examples/",
        "benches/",
        "docs/",
        "specs/",
        "README.md",
        "scripts/ci/check-doc-claims.py",
        "scripts/docs/check-protocol-version-claims.py",
        "scripts/hooks/check-rust-semantic-claims.py",
    ),
    "tla-config-consistency": (
        "specs/tla/",
        "scripts/docs/check-tla-config-consistency.py",
    ),
    "network-timing-invariants": (
        ".config/nextest.toml",
        "tests/network/multi_process.rs",
        "src/network/protocol/mod.rs",
        "src/network/protocol/tests.rs",
        "src/network/protocol/property_tests.rs",
        ".github/workflows/ci-network-nightly.yml",
        "scripts/hooks/check-network-timing-invariants.py",
    ),
    "advance-frame-error-handling": (
        "src/",
        "tests/",
        "examples/",
        "benches/",
        "scripts/hooks/check-advance-frame-error-handling.py",
    ),
    "unbounded-alloc": ("src/", "scripts/hooks/check-unbounded-alloc.py"),
    "no-tracing-macros": (
        "src/",
        "Cargo.toml",
        "scripts/hooks/check-no-tracing-macros.py",
    ),
    "violation-site-baseline": (
        "src/",
        "tests/",
        "scripts/simulation/violation_sites.py",
        "scripts/simulation/violation-site-baseline.tsv",
    ),
    "kani-violation-cost": ("src/", "scripts/verification/check-kani-violation-cost.sh"),
    "tomllib-fallback": (
        "scripts/",
        ".github/",
        "scripts/hooks/check-tomllib-fallback.py",
    ),
    "typos": (
        "src/",
        "tests/",
        "examples/",
        "benches/",
        "docs/",
        "scripts/",
        ".agents/",
        "README.md",
        "CHANGELOG.md",
        ".typos.toml",
    ),
    "ruff-contract": (
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-ruff.py",
        "scripts/tests/test_agent_ruff.py",
    ),
    "mypy-contract": (
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-mypy.py",
        "scripts/tests/test_agent_mypy.py",
    ),
    "cargo-shear-contract": (
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-cargo-shear.py",
        "scripts/tests/test_agent_cargo_shear.py",
    ),
}


# Some checks read the working tree instead of a git-derived file list, so
# ignored files in their input roots must still invalidate the cache.
CACHE_WALK_PREFIXES: dict[str, tuple[str, ...]] = {}

# Checks whose result also depends on external tool state that the
# content-addressed key cannot see. A cached pass would keep reporting green
# after the pinned binary was removed or replaced, so these always execute and
# therefore need no `CHECK_INPUT_PREFIXES` entry.
# `ruff` is the first such check: the wrapper's fail-closed version gate must
# run every time, or a downgraded local Ruff could pass preflight and fail CI.
# `tla-tools-digest` is the second: the upstream release asset can change with
# no file in the tree changing, so a cached pass would hide pin drift (#665).
# `mypy` joins them for the same reason: the wrapper fails closed on a missing
# or mismatched pinned binary, and that state is invisible to a
# content-addressed key (#723).
# `cargo-shear` has the same external-tool and workspace-discovery failure
# modes, so it must also execute on every selected run (#723).
NON_CACHEABLE_CHECKS = frozenset({"ruff", "mypy", "cargo-shear", "tla-tools-digest"})

# Checks that only a changed input selects, never `run_all` alone: each can
# fail on state the branch did not cause (upstream pin drift for
# `tla-tools-digest`, #665; an empty post-release [Unreleased] for
# `changelog-release-ready`, #987).
SELECTION_ONLY_CHECKS = frozenset({"tla-tools-digest", "changelog-release-ready"})

# `--all` selects checks from the branch diff against this base so a committed
# pin rotation stays visible to the network-bound reconciliation (#729).
BRANCH_SELECTION_BASE = "origin/main"


@dataclass(frozen=True)
class PlannedCheck:
    """A check planned for execution."""

    check_id: str
    description: str
    command: list[str]
    fix_hint: str | None = None
    fix_command: list[str] | None = None


@dataclass(frozen=True)
class CheckResult:
    """One executed check result with timing evidence."""

    check_id: str
    description: str
    return_code: int
    duration_seconds: float
    auto_fixed: bool
    cached: bool = False


@dataclass(frozen=True)
class PytestInterpreter:
    """One interpreter considered for running pytest-backed checks."""

    executable: str
    origin: str
    has_pytest: bool
    version: str | None = None
    detail: str | None = None
    has_xdist: bool = False

    def describe(self) -> str:
        """Return a one-line summary for diagnostics."""
        if self.has_pytest:
            state = f"pytest {self.version}" if self.version else "pytest available"
        else:
            state = self.detail or "pytest missing"
        return f"{self.executable} ({self.origin}; {state})"


@dataclass(frozen=True)
class PytestEnvironment:
    """The interpreter candidates checked for pytest support, in order."""

    interpreters: tuple[PytestInterpreter, ...]

    @property
    def selected(self) -> PytestInterpreter | None:
        """Return the first interpreter that can import pytest and PyYAML."""
        return next(
            (interpreter for interpreter in self.interpreters if interpreter.has_pytest),
            None,
        )

    @property
    def available(self) -> bool:
        """Return True when at least one candidate can import pytest and PyYAML."""
        return self.selected is not None

    def describe_selection(self) -> str:
        """Return the selected interpreter and why the fallback was needed."""
        selected = self.selected
        if selected is None:
            checked = "; ".join(
                interpreter.describe() for interpreter in self.interpreters
            )
            return f"no interpreter with pytest and PyYAML (checked: {checked or 'none'})"

        if self.interpreters[0] is selected:
            state = f"pytest {selected.version}" if selected.version else "pytest available"
            return f"{selected.executable} ({state})"

        skipped = ", ".join(
            f"{interpreter.executable} ({interpreter.detail or 'lacks pytest'})"
            for interpreter in self.interpreters
            if interpreter is not selected
        )
        return f"{selected.describe()} [auto-selected; {skipped}]"

    def describe_missing(self) -> str:
        """Return the candidate evidence used in the fail-closed fix hint."""
        return "; ".join(
            interpreter.describe() for interpreter in self.interpreters
        ) or "none"


def repo_root_from_script() -> Path:
    """Return the repository root based on this script location."""
    return Path(__file__).resolve().parents[2]


def plan_uses_pytest(checks: list[PlannedCheck]) -> bool:
    """Return True when a planned check needs the pytest interpreter."""
    return any(
        check.check_id == "python-test-environment" or "pytest" in check.command
        for check in checks
    )


def venv_python(venv_root: Path) -> Path:
    """Return the platform-specific Python executable inside a virtualenv."""
    if os.name == "nt":
        return venv_root / "Scripts" / "python.exe"
    return venv_root / "bin" / "python"


def probe_pytest(executable: str, origin: str) -> PytestInterpreter:
    """Return whether ``executable`` can import the test dependencies, never raising."""
    try:
        completed = subprocess.run(
            [executable, "-c", PYTEST_PROBE_COMMAND],
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            timeout=PYTEST_PROBE_TIMEOUT_SECONDS,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return PytestInterpreter(
            executable=executable,
            origin=origin,
            has_pytest=False,
            detail=f"cannot run ({type(exc).__name__})",
        )

    if completed.returncode == 0:
        lines = completed.stdout.strip().splitlines()
        return PytestInterpreter(
            executable=executable,
            origin=origin,
            has_pytest=True,
            version=lines[0] if lines else None,
            has_xdist=len(lines) > 1 and lines[1].strip() == "xdist",
        )

    detail = f"pytest probe exited {completed.returncode}"
    if "No module named 'pytest'" in completed.stderr:
        detail = "pytest missing"
    elif "No module named 'yaml'" in completed.stderr:
        detail = "PyYAML missing"
    return PytestInterpreter(
        executable=executable,
        origin=origin,
        has_pytest=False,
        detail=detail,
    )


def resolve_pytest_environment(
    repo_root: Path,
    *,
    current_executable: str | None = None,
    environ: Mapping[str, str] | None = None,
    probe: Callable[[str, str], PytestInterpreter] = probe_pytest,
) -> PytestEnvironment:
    """Find a pytest-capable interpreter without silently changing package sets.

    Candidates are checked in a fixed order: the interpreter running this
    script, an activated ``VIRTUAL_ENV``, then the repository ``.venv``. The
    first interpreter that imports pytest wins; a missing or pytest-less
    candidate is only used as a reported fallback, never selected.
    """
    environment = os.environ if environ is None else environ
    current = current_executable or PYTHON_EXECUTABLE
    candidates: list[tuple[str, str]] = [(current, "current interpreter")]
    virtual_env = environment.get("VIRTUAL_ENV")
    if virtual_env:
        candidates.append((str(venv_python(Path(virtual_env))), "VIRTUAL_ENV"))
    candidates.append((str(venv_python(repo_root / ".venv")), "repository .venv"))

    checked: list[PytestInterpreter] = []
    seen: set[str] = set()
    for executable, origin in candidates:
        if executable in seen:
            continue
        seen.add(executable)
        if executable != current and not Path(executable).is_file():
            checked.append(
                PytestInterpreter(
                    executable=executable,
                    origin=origin,
                    has_pytest=False,
                    detail="not found",
                )
            )
            continue
        interpreter = probe(executable, origin)
        checked.append(interpreter)
        if interpreter.has_pytest:
            break

    return PytestEnvironment(tuple(checked))


_PYTEST_ENVIRONMENT: PytestEnvironment | None = None


def get_pytest_environment() -> PytestEnvironment:
    """Resolve the pytest interpreter once per process."""
    global _PYTEST_ENVIRONMENT
    if _PYTEST_ENVIRONMENT is None:
        _PYTEST_ENVIRONMENT = resolve_pytest_environment(repo_root_from_script())
    return _PYTEST_ENVIRONMENT


def normalize_paths(paths: set[str] | list[str]) -> set[str]:
    """Normalize file paths to repository-relative POSIX style."""
    normalized: set[str] = set()
    for raw_path in paths:
        if not raw_path:
            continue
        path = Path(raw_path)
        normalized_path = path.as_posix()
        if normalized_path.startswith("./"):
            normalized_path = normalized_path[2:]
        normalized.add(normalized_path)
    return normalized


def is_sync_version_surface_file(path: str) -> bool:
    """Return True if this file can trigger sync-version checks."""
    return Path(path).suffix in SYNC_VERSION_EXTENSIONS


def is_agent_skill_markdown_file(path: str) -> bool:
    """Return True for Markdown files in the project Agent Skills tree."""
    return path.startswith(".agents/skills/") and path.endswith(".md")


def is_workflow_file(path: str) -> bool:
    """Return True for GitHub Actions workflow files."""
    if not path.startswith(".github/workflows/"):
        return False
    return Path(path).suffix in {".yml", ".yaml"}


def is_workspace_lock_surface_file(path: str) -> bool:
    """Return True for Cargo topology, locks, and canonical release tooling."""
    return Path(path).name in {"Cargo.toml", "Cargo.lock"} or path.startswith(
        "scripts/release/"
    )


def is_release_automation_surface_file(path: str) -> bool:
    """Return True for reviewed-release state-machine inputs and contracts."""
    return (
        path.startswith("scripts/release/")
        or path
        in {
            ".github/ISSUE_TEMPLATE/bug_report.yml",
            ".github/rulesets/main-protection.json",
            ".github/workflows/release-prepare.yml",
            ".github/workflows/release-weekly.yml",
            ".github/workflows/ci-release-state.yml",
            ".github/workflows/publish.yml",
            ".agents/skills/changelog/SKILL.md",
            ".agents/skills/fortress-development/SKILL.md",
            ".agents/skills/publishing/SKILL.md",
            ".agents/skills/design-decisions/references/release.txt",
            "CHANGELOG.md",
            "scripts/tests/test_prepare_release.py",
            "scripts/tests/test_release_checkpoint.py",
            "scripts/tests/test_publish_state.py",
            "scripts/tests/test_release_branch.py",
            "scripts/tests/test_release_policy.py",
            "scripts/tests/test_release_state.py",
            "scripts/tests/test_release_state_ci.py",
            "scripts/tests/test_release_workflows.py",
            "scripts/tests/test_protocol_baseline.py",
            "scripts/tests/test_check_changelog_release_ready.py",
            "scripts/tests/test_weekly_release.py",
            "scripts/tests/test_weekly_delivery.py",
            "scripts/hooks/check-changelog-release-ready.py",
            "scripts/ci/sync-issue-template-versions.py",
            "scripts/tests/test_issue_template_versions_wiring.py",
            "scripts/tests/test_main_ruleset.py",
            "scripts/tests/test_sync_issue_template_versions.py",
        }
    )


def is_ci_toolchain_surface_file(path: str) -> bool:
    """Return True for canonical nightly pin consumers and their contract."""
    return path.startswith(
        (
            ".github/actions/install-pinned-nightly/",
            ".github/actions/install-pinned-release/",
        )
    ) or path in {
        ".agents/skills/github-actions/SKILL.md",
        ".github/workflows/ci-docs.yml",
        ".github/workflows/ci-rust.yml",
        ".github/workflows/ci-safety.yml",
        ".github/workflows/ci-security.yml",
        ".github/workflows/ci-verification.yml",
        "scripts/ci/check-tools.sh",
        "scripts/tests/test_ci_toolchains.py",
    }


def is_advisory_disposition_surface_file(path: str) -> bool:
    """Return True for cargo-deny exception policy inputs and enforcement."""
    return Path(path).name in {"Cargo.lock", "Cargo.toml"} or path in {
        ".github/workflows/ci-security.yml",
        "deny.toml",
        "scripts/ci/check-advisory-dispositions.py",
        "scripts/tests/test_check_advisory_dispositions.py",
        "supply-chain/advisory-dispositions.toml",
    }


def is_docs_markdown_file(path: str) -> bool:
    """Return True for markdown files under docs/ (vale targets)."""
    return path.startswith("docs/") and path.endswith(".md")


def is_changelog_file(path: str) -> bool:
    """Return True for the top-level CHANGELOG.md file."""
    return path == "CHANGELOG.md"


def is_wire_golden_surface_file(path: str) -> bool:
    """Return True for immutable serialization fixtures and their enforcing hook."""
    return (
        path
        in {
            "scripts/hooks/check-wire-golden-immutable.py",
            "src/lib.rs",
            "src/serialization_golden_bincode_2_0_1.rs",
        }
        or (
            path.startswith(("src/network/wire_golden_", "tests/network/wire_golden_"))
            and path.endswith(".rs")
        )
    )


def is_tla_consistency_surface_file(path: str) -> bool:
    """Return True for files that can affect the TLA FIX_MODE consistency check.

    The check discovers every FIX_MODE spec in ``specs/tla/`` and compares each
    against its own ``.cfg`` files and the shared ``README.md``, so any ``.tla``,
    ``.cfg``, the README (or the checker itself) can change its result.
    """
    if path == "scripts/docs/check-tla-config-consistency.py":
        return True
    if not path.startswith("specs/tla/"):
        return False
    return path.endswith((".tla", ".cfg")) or path == "specs/tla/README.md"


def is_tla_pin_surface_file(path: str) -> bool:
    """Return True for files that can change the pinned TLA+ tools artifact.

    The pin files name a release tag and digest, the fetcher verifies a managed
    download against them, the reconciler compares them with the published
    release asset, and the devcontainer image build consumes them.
    """
    return path in {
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
    }


def is_model_impact_surface_file(path: str) -> bool:
    """Return True for files that can affect the model-impact gate.

    Any ``src/`` or ``specs/tla/`` change can map to a manifest component, and
    the manifest, render target, checker, registration scripts, Z3 tests, and
    checker tests can change the gate's own result.
    """
    if path.startswith(("src/", "specs/tla/")):
        return True
    return path in {
        "docs/specs/spec-divergences.md",
        "docs/specs/verification-manifest.toml",
        "scripts/tests/test_model_impact.py",
        "scripts/verification/model-impact.py",
        "scripts/verification/verify-kani.sh",
        "scripts/verification/verify-tla.sh",
        "tests/verification/z3.rs",
    }


def is_network_timing_surface_file(path: str) -> bool:
    """Return True for files that affect network timing invariant checks."""
    return path in {
        ".config/nextest.toml",
        ".github/workflows/ci-network-nightly.yml",
        "scripts/hooks/check-network-timing-invariants.py",
        "src/network/protocol/mod.rs",
        "src/network/protocol/tests.rs",
        "src/network/protocol/property_tests.rs",
        "tests/network/multi_process.rs",
    }


def is_rust_source_file(path: str) -> bool:
    """Return True for Rust source files under `src/`."""
    return path.startswith("src/") and path.endswith(".rs")


def is_rust_file(path: str) -> bool:
    """Return True for any Rust file."""
    return path.endswith(".rs")


def is_markdown_file(path: str) -> bool:
    """Return True for any Markdown file."""
    return path.endswith(".md")


def is_link_check_surface_file(path: str) -> bool:
    """Return True for files whose links check-links.py validates (.md or .rs).

    Mirrors the ``check-links`` pre-commit hook's ``\\.(md|rs)$`` file filter so
    agent preflight runs the same validation when those files change.
    """
    return is_markdown_file(path) or is_rust_file(path)


def is_doc_claims_surface_file(path: str) -> bool:
    """Return True for files that can affect check-doc-claims output."""
    return is_rust_file(path) or is_markdown_file(path) or path in {
        "scripts/ci/check-doc-claims.py",
        "scripts/docs/check-protocol-version-claims.py",
        "scripts/hooks/check-rust-semantic-claims.py",
    }


def is_python_file(path: str) -> bool:
    """Return True for any Python file (tomllib-fallback surface)."""
    return path.endswith(".py")


# The blocking `Python Static Analysis (Ruff)` CI job lints these two trees.
RUFF_TARGET_PREFIXES = ("scripts/", ".github/")
# Ruff's resolved `file_resolver.include`, restricted to the file types it
# actually parses. Markdown is in the default include list but this
# configuration does not lint Markdown code blocks (`ruff check` reports
# "No Python files found"), even with preview enabled, so it is not a surface.
# Verified with `ruff check --show-settings`.
RUFF_SOURCE_EXTENSIONS = (".py", ".pyi", ".ipynb")
# Ruff discovers the nearest of these walking up from each linted file.
RUFF_CONFIG_NAMES = {".ruff.toml", "pyproject.toml", "ruff.toml"}
# Ruff honours `.gitignore` and `.ignore` at every level (`respect-gitignore`).
RUFF_IGNORE_NAMES = {".gitignore", ".ignore"}


def is_ruff_surface_file(path: str) -> bool:
    """Return True for files that can change the blocking CI Ruff result.

    Ruff lints `.py`, `.pyi`, and `.ipynb` files under the two configured trees,
    resolves its rule set from the nearest config file walking up from each
    linted file, and honours `.gitignore`/`.ignore` files. A root config or
    ignore file applies repo-wide; a nested one only affects its own subtree, so
    nested ones count only under the linted trees.
    """
    name = Path(path).name
    if name in RUFF_IGNORE_NAMES:
        return "/" not in path or path.startswith(RUFF_TARGET_PREFIXES)
    if name in RUFF_CONFIG_NAMES:
        return "/" not in path or path.startswith(RUFF_TARGET_PREFIXES)
    return path.endswith(RUFF_SOURCE_EXTENSIONS) and path.startswith(
        RUFF_TARGET_PREFIXES
    )


def is_ruff_pin_surface_file(path: str) -> bool:
    """Return True for the files that define the local/CI Ruff pin contract."""
    return path in {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-ruff.py",
        "scripts/tests/test_agent_ruff.py",
    }


# The blocking `Python Type Check (mypy)` CI job type-checks the `scripts` tree
# through `mypy.ini` (`files = scripts`, with `scripts/tests/` excluded). A
# change to any production Python file or the config can change the result.
MYPY_SOURCE_PREFIX = "scripts/"
MYPY_SOURCE_EXTENSIONS = (".py", ".pyi")
MYPY_CONFIG_FILE = "mypy.ini"


def is_mypy_surface_file(path: str) -> bool:
    """Return True for files that can change the blocking CI mypy result."""
    if path == MYPY_CONFIG_FILE:
        return True
    return path.startswith(MYPY_SOURCE_PREFIX) and path.endswith(MYPY_SOURCE_EXTENSIONS)


def is_mypy_pin_surface_file(path: str) -> bool:
    """Return True for the files that define the local/CI mypy pin contract."""
    return path in {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-mypy.py",
        "scripts/tests/test_agent_mypy.py",
    }


CARGO_SHEAR_DISCOVERY_SCRIPT = "scripts/release/workspace_locks.py"
CARGO_SHEAR_SOURCE_EXTENSIONS = (".rs",)
CARGO_SHEAR_CONFIG_NAMES = (".cargo/config.toml", ".cargo/config")


def is_cargo_shear_surface_file(path: str) -> bool:
    """Return True for files that can change the blocking cargo-shear result.

    A source-only edit can remove the last use of a dependency without touching
    a manifest, so every Rust source file is a surface. Every tracked
    workspace's manifest and lock file changes the dependency graph cargo-shear
    inspects, and `workspace_locks.py` defines which workspaces the CI job
    visits. `.cargo/config`/`.cargo/config.toml` anywhere in the tree can
    redirect the registry or target resolution, so those are included too.
    """
    return (
        path.endswith(("Cargo.toml", "Cargo.lock"))
        or path.endswith(CARGO_SHEAR_SOURCE_EXTENSIONS)
        or path.endswith(CARGO_SHEAR_CONFIG_NAMES)
        or path == CARGO_SHEAR_DISCOVERY_SCRIPT
    )


def is_cargo_shear_pin_surface_file(path: str) -> bool:
    """Return True for the files that define the local/CI cargo-shear contract."""
    return path in {
        ".github/workflows/ci-quality.yml",
        "scripts/hooks/agent-cargo-shear.py",
        "scripts/tests/test_agent_cargo_shear.py",
    }


def is_spellcheck_surface_file(path: str) -> bool:
    """Return True for text files whose change should trigger the spell check."""
    return Path(path).suffix in SPELLCHECK_EXTENSIONS


def is_plan_hygiene_surface_file(path: str) -> bool:
    """Return True for the active plan, its policy, and its executable contract."""
    return path in {
        ".agents/skills/dev-pipeline/SKILL.md",
        ".agents/skills/dst/SKILL.md",
        ".agents/skills/dst/references/fleet-search-roadmap.md",
        ".agents/skills/fortress-development/SKILL.md",
        "PLAN.md",
        "scripts/hooks/check-plan-hygiene.py",
        "scripts/tests/test_plan_hygiene.py",
    }


def is_vscode_github_credential_surface_file(path: str) -> bool:
    """Return True for the VS Code GitHub connector contract and its resolver."""
    return path in {
        ".agents/skills/fortress-development/SKILL.md",
        ".cursorrules",
        ".github/copilot-instructions.md",
        "AGENTS.md",
        "CLAUDE.md",
        "scripts/ci/vscode-github-token.py",
        "scripts/tests/test_vscode_github_token.py",
    }


def on_release_branch(repo_root: Path) -> bool:
    """Whether HEAD is a `release/v*` branch, where CI skips the changelog budget."""
    result = subprocess.run(
        ["git", "-C", str(repo_root), "rev-parse", "--abbrev-ref", "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    return result.returncode == 0 and result.stdout.strip().startswith("release/v")


def git_output_lines(repo_root: Path, args: list[str]) -> set[str]:
    """Run git and return non-empty output lines.

    Raises RuntimeError if git exits non-zero.
    """
    result = subprocess.run(
        ["git", "-C", str(repo_root), *args],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        command = "git " + " ".join(args)
        stderr = (result.stderr or "").strip()
        raise RuntimeError(
            f"{command} failed with exit code {result.returncode}: {stderr}"
        )

    return {line.strip() for line in result.stdout.splitlines() if line.strip()}


def collect_changed_files(repo_root: Path) -> set[str]:
    """Collect staged, unstaged, and untracked file paths."""
    changed: set[str] = set()
    changed |= git_output_lines(repo_root, ["diff", "--name-only"])
    changed |= git_output_lines(repo_root, ["diff", "--cached", "--name-only"])
    changed |= git_output_lines(
        repo_root,
        ["ls-files", "--others", "--exclude-standard"],
    )
    return normalize_paths(changed)


def collect_full_selection_files(repo_root: Path) -> tuple[set[str], str | None]:
    """Collect the files that select checks under `--all`, plus a skip reason.

    `--all` deliberately passes no extant files to whole-tree tools, but the
    working-tree diff cannot see a pin rotation that is already committed. The
    merge-base diff keeps the deliberately non-`run_all` TLA+ pin
    reconciliation selected for a branch-local rotation (issue #729) without
    making an unrelated handoff red on upstream drift (issue #665).

    A branch-diff failure must not discard the already-computed working-tree
    selection: an uncommitted pin rotation is still a rotation (issue #776).
    Returns ``(selection, None)`` on success, or ``(selection, reason)`` when a
    part of the selection is unavailable.
    """
    try:
        changed = collect_changed_files(repo_root)
    except RuntimeError as exc:
        return set(), f"working tree and branch diff unavailable: {exc}"
    try:
        branch = git_output_lines(
            repo_root, ["diff", "--name-only", f"{BRANCH_SELECTION_BASE}...HEAD"]
        )
    except RuntimeError as exc:
        return normalize_paths(changed), f"branch diff unavailable: {exc}"
    return normalize_paths(changed | branch), None


def plan_checks(
    changed_files: set[str],
    run_all: bool = False,
    existing_files: set[str] | None = None,
    *,
    pytest_environment: PytestEnvironment | None = None,
    release_branch: bool = False,
) -> list[PlannedCheck]:
    """Select checks, passing only extant changed files to path-based tools."""
    checks: list[PlannedCheck] = []
    extant_files = changed_files if existing_files is None else existing_files
    environment = pytest_environment
    pytest_environment_reported = False

    def add_pytest_check(
        check_id: str,
        description: str,
        pytest_args: list[str],
        fix_hint: str,
        *,
        parallel: bool = False,
    ) -> None:
        """Plan a pytest-backed check, or one fail-closed environment check.

        ``parallel`` suites run across pytest-xdist workers when the selected
        interpreter has the plugin; single-test selections stay serial because
        worker start-up costs more than they save.
        """
        nonlocal environment, pytest_environment_reported
        if environment is None:
            environment = get_pytest_environment()
        selected = environment.selected
        if selected is not None:
            xdist_args = list(PYTEST_XDIST_ARGS) if parallel and selected.has_xdist else []
            checks.append(
                PlannedCheck(
                    check_id=check_id,
                    description=description,
                    command=[
                        selected.executable,
                        "-m",
                        "pytest",
                        *xdist_args,
                        *pytest_args,
                    ],
                    fix_hint=fix_hint,
                )
            )
            return
        if pytest_environment_reported:
            return
        pytest_environment_reported = True
        venv_root = repo_root_from_script() / ".venv"
        venv_executable = venv_python(venv_root)
        checks.append(
            PlannedCheck(
                check_id="python-test-environment",
                description=(
                    "run pytest-backed checks with an interpreter that can import pytest and PyYAML"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "-c",
                    "import sys; print('no interpreter with pytest and PyYAML'); "
                    "sys.exit(1)",
                ],
                fix_hint=(
                    "No interpreter with pytest and PyYAML was found. Checked: "
                    f"{environment.describe_missing()}. "
                    "Install pytest and PyYAML for the active interpreter "
                    f'(`"{PYTHON_EXECUTABLE}" -m pip install '
                    "--break-system-packages pytest pyyaml`), "
                    "or create the repository virtualenv and install them "
                    f'(`"{PYTHON_EXECUTABLE}" -m venv "{venv_root}"` then '
                    f'`"{venv_executable}" -m pip install pytest pyyaml`), '
                    "then rerun the same command."
                ),
            )
        )

    agent_skill_changed = any(
        is_agent_skill_markdown_file(path) for path in changed_files
    )
    workflow_changed = any(is_workflow_file(path) for path in changed_files)
    workspace_lock_changed = any(
        is_workspace_lock_surface_file(path) for path in changed_files
    )
    release_automation_changed = any(
        is_release_automation_surface_file(path) for path in changed_files
    )
    ci_toolchain_changed = any(
        is_ci_toolchain_surface_file(path) for path in changed_files
    )
    advisory_disposition_changed = any(
        is_advisory_disposition_surface_file(path) for path in changed_files
    )
    docs_files = sorted(path for path in extant_files if is_docs_markdown_file(path))
    rust_changed = any(is_rust_file(path) for path in changed_files)
    rust_files = sorted(path for path in extant_files if is_rust_file(path))
    rust_source_changed = any(
        is_rust_source_file(path) for path in changed_files
    )
    rust_source_files = sorted(
        path for path in extant_files if is_rust_source_file(path)
    )
    violation_site_tooling_changed = bool(
        changed_files
        & {
            "scripts/simulation/violation_sites.py",
            "scripts/simulation/violation-site-baseline.tsv",
        }
    )
    link_check_changed = any(
        is_link_check_surface_file(path) for path in changed_files
    )
    doc_claims_changed = any(
        is_doc_claims_surface_file(path) for path in changed_files
    )
    tla_consistency_changed = any(
        is_tla_consistency_surface_file(path) for path in changed_files
    )
    tla_pin_changed = any(is_tla_pin_surface_file(path) for path in changed_files)
    model_impact_changed = any(
        is_model_impact_surface_file(path) for path in changed_files
    )
    network_timing_changed = any(
        is_network_timing_surface_file(path) for path in changed_files
    )
    changelog_changed = any(is_changelog_file(path) for path in changed_files)
    python_files = sorted(path for path in extant_files if is_python_file(path))
    ruff_changed = any(is_ruff_surface_file(path) for path in changed_files)
    ruff_pin_changed = any(is_ruff_pin_surface_file(path) for path in changed_files)
    mypy_changed = any(is_mypy_surface_file(path) for path in changed_files)
    mypy_pin_changed = any(is_mypy_pin_surface_file(path) for path in changed_files)
    cargo_shear_changed = any(
        is_cargo_shear_surface_file(path) for path in changed_files
    )
    cargo_shear_pin_changed = any(
        is_cargo_shear_pin_surface_file(path) for path in changed_files
    )
    spellcheck_changed = any(
        is_spellcheck_surface_file(path) for path in changed_files
    )
    plan_hygiene_changed = any(
        is_plan_hygiene_surface_file(path) for path in changed_files
    )
    vscode_github_credential_changed = any(
        is_vscode_github_credential_surface_file(path) for path in changed_files
    )

    if run_all or plan_hygiene_changed:
        checks.append(
            PlannedCheck(
                check_id="plan-hygiene",
                description="keep PLAN.md limited to active and ordered future work",
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/hooks/check-plan-hygiene.py",
                ],
                fix_hint=(
                    "Move completed work and evidence to progress/session-*.md, "
                    "move reusable context to its owning skill or docs, and keep "
                    "only active or approved future tasks in PLAN.md."
                ),
            )
        )

    if run_all or any(is_sync_version_surface_file(path) for path in changed_files):
        checks.append(
            PlannedCheck(
                check_id="sync-version-check",
                description="validate Cargo/changelog/version reference synchronization",
                command=["bash", "scripts/sync-version.sh", "--check"],
                fix_hint="Run 'bash scripts/sync-version.sh' to synchronize references.",
                fix_command=["bash", "scripts/sync-version.sh"],
            )
        )

    if run_all or workspace_lock_changed:
        checks.append(
            PlannedCheck(
                check_id="workspace-lock-check",
                description="validate every Cargo workspace lock with full dependency metadata",
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/release/workspace_locks.py",
                    "check",
                ],
                fix_hint=(
                    "Run 'python3 scripts/release/workspace_locks.py sync', then "
                    "rerun the full check; never bypass --locked or use --no-deps "
                    "as a lock-freshness oracle."
                ),
            )
        )

    if run_all or release_automation_changed:
        add_pytest_check(
            check_id="release-automation-tests",
            description="exercise release policy, prepared state, and publish retries",
            pytest_args=[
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
            ],
            fix_hint=(
                "Fix the release state-machine regression; do not bypass a "
                "semantic-version, digest, lock, or checksum invariant."
            ),
            parallel=True,
        )

    if run_all or ci_toolchain_changed:
        add_pytest_check(
            check_id="ci-toolchain-contract",
            description="enforce dated Rust toolchains and canonical retry installation",
            pytest_args=[
                "scripts/tests/test_ci_toolchains.py",
                "--no-header",
                "-q",
            ],
            fix_hint=(
                "Use the canonical pinned-nightly installer; required workflows "
                "must not use floating nightly channels or duplicate the pin."
            ),
        )

    if run_all or advisory_disposition_changed:
        checks.append(
            PlannedCheck(
                check_id="advisory-dispositions",
                description="reject stale or source-drifted cargo-deny exceptions",
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/ci/check-advisory-dispositions.py",
                ],
                fix_hint=(
                    "Update or remove the documented exception before its review date; "
                    "keep the dependency, source, checksum, and Cargo.lock resolution exact."
                ),
            )
        )

    if run_all or vscode_github_credential_changed:
        add_pytest_check(
            check_id="vscode-github-credential",
            description=(
                "exercise the VS Code GitHub connector credential resolver "
                "and its secret-handling contract"
            ),
            pytest_args=[
                "scripts/tests/test_vscode_github_token.py",
                "--no-header",
                "-q",
            ],
            fix_hint=(
                "Keep resolution ordered bridge export, Dev Containers git credential, "
                "then environment; never print or persist the token outside the "
                "explicit askpass/exec modes."
            ),
        )

    if run_all or agent_skill_changed:
        checks.append(
            PlannedCheck(
                check_id="validate-agent-skills",
                description="validate the Agent Skills open-format contract",
                command=[PYTHON_EXECUTABLE, "scripts/hooks/validate-agent-skills.py"],
                fix_hint="Fix the reported SKILL.md metadata or layout violation.",
            )
        )
        checks.append(
            PlannedCheck(
                check_id="agent-skills-quality",
                description="validate Agent Skills code-example quality constraints",
                command=["bash", "scripts/docs/check-agent-skills.sh"],
                fix_hint="Fix the reported Agent Skills code-sample issue.",
            )
        )

    if run_all or workflow_changed:
        checks.append(
            PlannedCheck(
                check_id="actionlint",
                description="validate GitHub Actions workflows",
                command=[PYTHON_EXECUTABLE, "scripts/hooks/actionlint.py"],
                fix_hint="Fix workflow syntax and actionlint diagnostics.",
            )
        )

    if run_all or changelog_changed:
        checks.append(
            PlannedCheck(
                check_id="changelog-unreleased-rule",
                description=(
                    "enforce the [Unreleased] code rule in CHANGELOG.md "
                    "(see .agents/skills/fortress-development/SKILL.md \"Unreleased code rule\")"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/hooks/check-changelog-unreleased.py",
                ],
                fix_hint=(
                    "non-Breaking entries in '### Changed' or any entries in "
                    "'### Fixed' under [Unreleased] must be folded into the "
                    "matching '### Added' entry. Only '**Breaking:**' entries "
                    "(for already-released types) belong in '### Changed'. "
                    "See .agents/skills/changelog/SKILL.md."
                ),
                # Semantic merge -- no safe auto-fix.
                fix_command=None,
            )
        )

    # CI's Changelog Reminder enforces the release-ready budget on every
    # CHANGELOG.md change; plan it for the same diff (#987). Deliberately not
    # `run_all`: right after a release [Unreleased] is empty and the budget
    # fails, which must not turn an unrelated `--all` handoff red. Under
    # `--all` the selection already includes the merge-base diff, so a branch
    # that edits CHANGELOG.md still runs it. CI skips the step on release
    # branches, whose prepared [Unreleased] is empty by design.
    if not release_branch and _check_input_paths(
        "changelog-release-ready", sorted(changed_files)
    ):
        checks.append(
            PlannedCheck(
                check_id="changelog-release-ready",
                description=(
                    "enforce the [Unreleased] release-ready budget in CHANGELOG.md "
                    "(entry count, words, and 280 characters per entry)"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/hooks/check-changelog-release-ready.py",
                ],
                fix_hint=(
                    "keep [Unreleased] release-ready: each entry one plain sentence "
                    "of at most 280 characters, at most 24 entries and 1,500 words, "
                    "and the section structure release_policy accepts. The error "
                    "names the limit that failed. See .agents/skills/changelog/SKILL.md."
                ),
                # Prose edit -- no safe auto-fix.
                fix_command=None,
            )
        )

    if run_all or any(is_wire_golden_surface_file(path) for path in changed_files):
        checks.append(
            PlannedCheck(
                check_id="wire-golden-immutable",
                description="prevent released serialization fixture rewrites",
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/hooks/check-wire-golden-immutable.py",
                    "--local",
                ],
                fix_hint=(
                    "Restore historical serialization fixtures. For protocol bytes, bump "
                    "PROTOCOL_VERSION and add the matching active wire suite; for other formats, "
                    "add a separately named successor and migration path."
                ),
            )
        )

    if run_all or docs_files:
        vale_command = [PYTHON_EXECUTABLE, "scripts/hooks/agent-vale-advisory.py"]
        vale_command.extend(docs_files)
        checks.append(
            PlannedCheck(
                check_id="vale-advisory",
                description=(
                    "advisory prose linting for docs/ (always passes; "
                    "see .agents/skills/user-facing-docs/SKILL.md "
                    "'Prose Conventions')"
                ),
                command=vale_command,
                fix_hint=(
                    "Vale findings are advisory. Common swaps: "
                    "implement->do, multiple->many, previously->before, "
                    "subsequent->next, additional->extra, maximum->most, "
                    "monitor->watch, terminate->end. Drop weasel words "
                    "(very, extremely, several, usually, significantly)."
                ),
            )
        )

    if run_all or link_check_changed:
        checks.append(
            PlannedCheck(
                check_id="link-check",
                description=(
                    "validate local file/anchor links and rustdoc intra-doc "
                    "links, including text-vs-target mismatches where backticked "
                    "link text names an item the crate-internal path does not "
                    "(see .agents/skills/doc-code-sync/SKILL.md)"
                ),
                # check-links.py scans the whole tree (no per-file args), matching
                # the `pass_filenames: false` `check-links` pre-commit hook.
                command=[PYTHON_EXECUTABLE, "scripts/docs/check-links.py"],
                fix_hint=(
                    "Fix the reported broken link or anchor. For a flagged "
                    "intra-doc text/target mismatch, link to the named item if it "
                    "is reachable without tripping "
                    "rustdoc::private_intra_doc_links; otherwise use a plain code "
                    "span (no link) or link the module with module-named text."
                ),
                # Detection + reporting only -- the correct fix depends on item
                # visibility, so there is no safe blind auto-fix.
                fix_command=None,
            )
        )

    if run_all or doc_claims_changed:
        checks.append(
            PlannedCheck(
                check_id="doc-claims",
                description=(
                    "validate Rust doc comments and test names against "
                    "implementation clues"
                ),
                command=["python3", "scripts/ci/check-doc-claims.py"],
                fix_hint=(
                    "Update stale rustdoc/test names, or adjust the implementation "
                    "if the documented contract is the intended behavior."
                ),
            )
        )

    # Deliberately not part of `run_all`: this check needs the GitHub API, and an
    # upstream TLA+ re-publish must not turn an unrelated handoff red (issue
    # #665). `--full` still selects it when the branch diff names a pin surface
    # (issue #729); a synced `main` never does.
    if tla_pin_changed:
        checks.append(
            PlannedCheck(
                check_id="tla-tools-digest",
                description=(
                    "reconcile .tla-tools-digest with the pinned TLA+ release "
                    "asset's published sha256 digest"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/verification/check-tla-tools-digest.py",
                ],
                fix_hint=(
                    "Compare the pinned digest with the upstream release asset "
                    "and update .tla-tools-version and .tla-tools-digest together "
                    "from the asset's published sha256: digest. Do not edit the "
                    "digest to match a partial or hand-downloaded jar."
                ),
                # The correct pin is an upstream decision, not a local rewrite.
                fix_command=None,
            )
        )

    if run_all or tla_consistency_changed:
        checks.append(
            PlannedCheck(
                check_id="tla-config-consistency",
                description=(
                    "validate the TLA FIX_MODE set, its .cfg files, and the "
                    "specs/tla/README.md prose stay in sync"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/docs/check-tla-config-consistency.py",
                ],
                fix_hint=(
                    "Align the count/mode names in specs/tla/README.md with the "
                    "spec's `ASSUME FIX_MODE \\in {...}` set, add a .cfg that "
                    "exercises any new mode, and document it."
                ),
                # The right fix depends on intent (spec vs prose vs config), so
                # there is no safe blind auto-fix.
                fix_command=None,
            )
        )

    if run_all or model_impact_changed:
        checks.append(
            PlannedCheck(
                check_id="model-impact",
                description=(
                    "validate the code-to-verification manifest, artifact "
                    "registrations, residual dates, and generated alignment table"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/verification/model-impact.py",
                    "check",
                ],
                fix_hint=(
                    "Fix the missing path/spec/harness/test, register the Kani "
                    "harness in verify-kani.sh, renew or remove an expired "
                    "residual, or run 'python3 scripts/verification/"
                    "model-impact.py render'."
                ),
                fix_command=[
                    PYTHON_EXECUTABLE,
                    "scripts/verification/model-impact.py",
                    "render",
                ],
            )
        )
        checks.append(
            PlannedCheck(
                check_id="model-impact-affected",
                description=(
                    "fail when uncommitted changes touch a mapped symbol without "
                    "a model/proof update or an active waiver"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/verification/model-impact.py",
                    "affected",
                    "--base",
                    "HEAD",
                ],
                fix_hint=(
                    "Update the mapped spec/proof/test in the same change, add a "
                    "named maintainer waiver with a short expiry to "
                    "docs/specs/verification-manifest.toml, or narrow the mapping."
                ),
            )
        )

    if run_all or network_timing_changed:
        checks.append(
            PlannedCheck(
                check_id="network-timing-invariants",
                description=(
                    "validate multi-process nextest budgets, peer wait helpers, "
                    "and protocol virtual-time test usage"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/hooks/check-network-timing-invariants.py",
                ],
                fix_hint=(
                    "Keep nextest network budgets above the macOS-scaled harness "
                    "ceilings, route direct peer waits through scenario-derived "
                    "timeouts, and use ProtocolConfig.clock for protocol timer tests."
                ),
            )
        )

    if run_all or rust_changed:
        command = [
            PYTHON_EXECUTABLE,
            "scripts/hooks/check-advance-frame-error-handling.py",
        ]
        command.extend(rust_files)
        checks.append(
            PlannedCheck(
                check_id="advance-frame-error-handling",
                description=(
                    "reject advance_frame() calls whose errors are swallowed by "
                    "if let Ok(..)"
                ),
                command=command,
                fix_hint=(
                    "Use ? when any error should fail, or match only the exact "
                    "expected error such as PredictionThreshold."
                ),
            )
        )

    if (
        run_all
        or rust_source_changed
        or any(
            path in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml"}
            for path in changed_files
        )
    ):
        checks.append(
            PlannedCheck(
                check_id="rustdoc-links",
                description=(
                    "run the CI rustdoc passes, including private and "
                    "feature-gated intra-doc links"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/docs/check-rustdoc-links.py",
                ],
                fix_hint=(
                    "Fix the unresolved or private intra-doc link. Use a plain "
                    "code span when the item is not reachable without "
                    "rustdoc::private_intra_doc_links."
                ),
            )
        )

    if run_all or rust_source_changed:
        unbounded_alloc_command = [
            PYTHON_EXECUTABLE,
            "scripts/hooks/check-unbounded-alloc.py",
        ]
        unbounded_alloc_command.extend(rust_source_files)
        checks.append(
            PlannedCheck(
                check_id="unbounded-alloc",
                description=(
                    "require an '// alloc-bound:' justification on "
                    "dynamically-sized allocations and a '// reserve-in-loop:' "
                    "justification on per-iteration fallible reserves in src/ "
                    "(see .agents/skills/defensive-programming/SKILL.md)"
                ),
                command=unbounded_alloc_command,
                fix_hint=(
                    "Add an '// alloc-bound: <why>' comment (same line or the "
                    "line above) stating why the size is bounded, or bound the "
                    "size if it is genuinely unbounded (e.g. a length read from "
                    "the wire or an unvalidated config field). For a "
                    "try_reserve inside a loop, prefer a single bulk "
                    "pre-reservation before the loop (e.g. error::try_reserve_hint "
                    "from a size_hint), or mark the deliberate per-iteration "
                    "reserve with '// reserve-in-loop: <why>'."
                ),
            )
        )
    if run_all or rust_source_changed or "Cargo.toml" in changed_files:
        no_tracing_command = [
            PYTHON_EXECUTABLE,
            "scripts/hooks/check-no-tracing-macros.py",
        ]
        no_tracing_command.extend(rust_source_files)
        checks.append(
            PlannedCheck(
                check_id="no-tracing-macros",
                description=(
                    "reject tracing macro calls, macro imports and "
                    "#[instrument] in src/ outside the src/telemetry.rs sink, "
                    "and a renamed tracing dependency (#1047, #1065)"
                ),
                command=no_tracing_command,
                fix_hint=(
                    "Report the condition as structured telemetry instead: a "
                    "SessionMetrics/PeerMetrics counter, a FortressEvent, or "
                    "report_violation! for a local defect (see "
                    "docs/telemetry.md)."
                ),
            )
        )
    if run_all or rust_source_changed or violation_site_tooling_changed:
        checks.append(
            PlannedCheck(
                check_id="violation-site-baseline",
                description=(
                    "verify the checked-in production report_violation! "
                    "site inventory matches the source"
                ),
                command=[
                    PYTHON_EXECUTABLE,
                    "scripts/simulation/violation_sites.py",
                    "--check",
                ],
                fix_hint=(
                    "If the change intentionally adds, removes, or renames a "
                    "production report_violation! assertion, regenerate with "
                    "`python3 scripts/simulation/violation_sites.py --write` and "
                    "review the baseline diff."
                ),
            )
        )

    if run_all or rust_source_changed:
        checks.append(
            PlannedCheck(
                check_id="kani-violation-cost",
                description=(
                    "advisory grep for multi-arg report_violation! callsites "
                    "in Kani-reachable files (always passes; see "
                    "src/telemetry.rs report_violation! docs)"
                ),
                command=["bash", "scripts/verification/check-kani-violation-cost.sh"],
                fix_hint=(
                    "report_violation! is a no-op under cfg(kani) but format "
                    "args still surface in CBMC analysis. Reduce format-arg "
                    "count or simplify the message in flagged callsites."
                ),
            )
        )

    if run_all or python_files:
        tomllib_command = [
            PYTHON_EXECUTABLE,
            "scripts/hooks/check-tomllib-fallback.py",
        ]
        tomllib_command.extend(python_files)
        checks.append(
            PlannedCheck(
                check_id="tomllib-fallback",
                description=(
                    "require a tomli fallback wherever tomllib is imported "
                    "(tomllib is stdlib only on Python 3.11+)"
                ),
                command=tomllib_command,
                fix_hint=(
                    "Wrap `import tomllib` with a tomli fallback (mirrors "
                    "scripts/hooks/check-toml.py): try: import tomllib / "
                    "except ImportError: import tomli as tomllib."
                ),
            )
        )

    if run_all or ruff_pin_changed:
        add_pytest_check(
            check_id="ruff-contract",
            description=(
                "pin the local Ruff version and target trees to the blocking "
                "ci-quality.yml job, so the local gate cannot drift from CI"
            ),
            pytest_args=[
                "scripts/tests/test_agent_ruff.py",
                "-k",
                "pinned_version_and_targets",
                "--no-header",
                "-q",
            ],
            fix_hint=(
                "Update RUFF_PINNED_VERSION, RUFF_TARGETS, and the workflow "
                "args/targets pinned by scripts/tests/test_agent_ruff.py to match "
                "the astral-sh/ruff-action step in .github/workflows/ci-quality.yml."
            ),
        )

    if run_all or ruff_changed:
        checks.append(
            PlannedCheck(
                check_id="ruff",
                description=(
                    "run the blocking CI Ruff gate over scripts/ and .github/ "
                    "with the pinned Ruff release (mirrors the "
                    "'Python Static Analysis (Ruff)' job)"
                ),
                command=[PYTHON_EXECUTABLE, "scripts/hooks/agent-ruff.py"],
                fix_hint=(
                    "Fix the reported finding. For a scoped, intentional "
                    "exception add `# noqa: <rule>` with a justification "
                    "comment (for example `# noqa: S603 - fixed executable, no "
                    "shell`). Do not widen a ruff.toml per-file-ignore to "
                    "silence a real finding."
                ),
                # The correct fix depends on intent (fix the call or suppress
                # with justification), so there is no safe blind auto-fix.
                fix_command=None,
            )
        )

    if run_all or mypy_pin_changed:
        add_pytest_check(
            check_id="mypy-contract",
            description=(
                "pin the local mypy version, support packages, and command to "
                "the blocking ci-quality.yml job, so the local gate cannot "
                "drift from CI"
            ),
            pytest_args=[
                "scripts/tests/test_agent_mypy.py",
                "-k",
                "pinned_requirements_and_command",
                "--no-header",
                "-q",
            ],
            fix_hint=(
                "Update MYPY_PINNED_VERSION, MYPY_PINNED_REQUIREMENTS, "
                "MYPY_COMMAND_ARGS, and scripts/tests/test_agent_mypy.py to match "
                "the 'Install pinned type checker' and 'Type-check production "
                "Python' steps in .github/workflows/ci-quality.yml."
            ),
        )

    if run_all or mypy_changed:
        checks.append(
            PlannedCheck(
                check_id="mypy",
                description=(
                    "run the blocking CI mypy gate over production Python with "
                    "the pinned release (mirrors the 'Python Type Check (mypy, "
                    "Python 3.10 floor)' job)"
                ),
                command=[PYTHON_EXECUTABLE, "scripts/hooks/agent-mypy.py"],
                fix_hint=(
                    "Fix the reported type error. Do not weaken mypy.ini "
                    "(strict mode, import paths, or exclusions) to silence a "
                    "real finding; CI runs the same config as blocking."
                ),
                # The fix depends on the type error; there is no safe blind
                # auto-fix for a strict-mode production type check.
                fix_command=None,
            )
        )

    if run_all or cargo_shear_pin_changed:
        add_pytest_check(
            check_id="cargo-shear-contract",
            description=(
                "pin the local cargo-shear version, release digest, workspace "
                "discovery, and flags to the blocking ci-quality.yml job, so "
                "the local gate cannot drift from CI"
            ),
            pytest_args=[
                "scripts/tests/test_agent_cargo_shear.py",
                "-k",
                "pinned_version_and_command",
                "--no-header",
                "-q",
            ],
            fix_hint=(
                "Update CARGO_SHEAR_PINNED_VERSION, CARGO_SHEAR_COMMAND_FLAGS, "
                "and scripts/tests/test_agent_cargo_shear.py to match the "
                "'Install cargo-shear' and 'Check for unused dependencies' steps "
                "in .github/workflows/ci-quality.yml."
            ),
        )

    if run_all or cargo_shear_changed:
        checks.append(
            PlannedCheck(
                check_id="cargo-shear",
                description=(
                    "run the blocking CI cargo-shear gate over every tracked "
                    "workspace (mirrors the 'Unused Dependencies (cargo-shear)' "
                    "job)"
                ),
                command=[PYTHON_EXECUTABLE, "scripts/hooks/agent-cargo-shear.py"],
                fix_hint=(
                    "Remove the unused dependency, or record a scoped exception "
                    "in that workspace's [package.metadata.cargo-shear] (or "
                    "[workspace.metadata.cargo-shear]) with a justification. Do "
                    "not add a blanket exclusion or drop --deny-warnings."
                ),
                # Removing a dependency changes the workspace graph and may need
                # a lock update; the correct fix depends on intent, so there is
                # no safe blind auto-fix.
                fix_command=None,
            )
        )

    if run_all or spellcheck_changed:
        checks.append(
            PlannedCheck(
                check_id="typos",
                description=(
                    "spell check the repo via `typos` (mirrors the CI "
                    "spell-check gate; uses .typos.toml)"
                ),
                command=[PYTHON_EXECUTABLE, "scripts/hooks/agent-typos.py"],
                fix_hint=(
                    "Fix the flagged spelling, or add a legitimate project term "
                    "to .typos.toml [default.extend-words]. No auto-fix: typos' "
                    "suggestions are not always the intended word, so review "
                    "each before applying it."
                ),
                # No fix_command: `typos --write-changes` can pick the wrong
                # correction for hyphenation/compound cases.
                fix_command=None,
            )
        )

    return checks


def run_check_command(repo_root: Path, command: list[str]) -> int:
    """Run a check command and return its exit code."""
    return subprocess.run(command, cwd=repo_root, check=False).returncode


def run_check_command_captured(
    repo_root: Path, command: list[str]
) -> tuple[int, str]:
    """Run a check command with captured output for parallel execution."""
    completed = subprocess.run(
        command,
        cwd=repo_root,
        check=False,
        capture_output=True,
        text=True,
    )
    output = f"{completed.stdout}{completed.stderr}"
    return completed.returncode, output


def _run_check_timed(
    repo_root: Path, command: list[str]
) -> tuple[int, str, float]:
    """Run a check and return its exit code, output, and wall time."""
    started = time.monotonic()
    return_code, output = run_check_command_captured(repo_root, command)
    return return_code, output, round(time.monotonic() - started, 3)


def repository_paths(repo_root: Path) -> list[str]:
    """Return tracked and untracked (non-ignored) paths in stable order.

    Cache keys must cover every working-tree file a check can read. Tracked-only
    keys let a new untracked docs/ page reuse a cached pass even though the
    page itself changed.
    """
    result = subprocess.run(  # noqa: S603 - fixed executable, no shell
        [  # noqa: S607
            "git",
            "-C",
            str(repo_root),
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        return []
    return sorted(
        raw.decode("utf-8", errors="surrogateescape")
        for raw in result.stdout.split(b"\0")
        if raw
    )


def cache_input_paths(repo_root: Path, paths: list[str] | None) -> list[str]:
    """Return the union of explicit and discovered cache-input paths.

    An explicit ``paths`` list must not hide working-tree files from cache
    keys; otherwise a caller can reuse a cached pass after adding a file the
    check would read.
    """
    discovered = repository_paths(repo_root)
    if paths is None:
        return discovered
    return sorted(set(paths) | set(discovered))


def _check_input_paths(check_id: str, paths: list[str]) -> list[str]:
    prefixes = CHECK_INPUT_PREFIXES.get(check_id)
    if prefixes is None:
        return paths
    return [
        path
        for path in paths
        if any(path == prefix or path.startswith(prefix) for prefix in prefixes)
    ]


def _walked_input_paths(
    repo_root: Path, check_id: str, paths: list[str]
) -> list[str]:
    """Add files a check reads from the working tree, including ignored ones."""
    prefixes = CACHE_WALK_PREFIXES.get(check_id)
    if prefixes is None:
        return paths
    walked = set(paths)
    for prefix in prefixes:
        root = repo_root / prefix
        if not root.is_dir():
            continue
        for path in root.rglob("*"):
            if path.is_file() and ".git" not in path.relative_to(root).parts:
                walked.add(path.relative_to(repo_root).as_posix())
    return sorted(walked)


def check_cache_key(repo_root: Path, check: PlannedCheck, paths: list[str]) -> str:
    """Return a content-addressed key for one check on the current tree."""
    digest = hashlib.sha256()
    digest.update(CACHE_SCHEMA.encode("utf-8"))
    digest.update(b"\0")
    digest.update(Path(__file__).read_bytes())
    digest.update(b"\0")
    digest.update(check.check_id.encode("utf-8"))
    digest.update(b"\0")
    digest.update("\0".join(check.command).encode("utf-8"))
    input_paths = _walked_input_paths(
        repo_root, check.check_id, _check_input_paths(check.check_id, paths)
    )
    for relative in input_paths:
        path = repo_root / relative
        digest.update(b"\0")
        digest.update(relative.encode("utf-8", errors="surrogateescape"))
        try:
            digest.update(path.read_bytes())
        except OSError:
            digest.update(b"<missing>")
    return digest.hexdigest()


def _cache_file(cache_dir: Path, key: str) -> Path:
    return cache_dir / f"{key}.json"


def load_cached_result(
    cache_dir: Path, key: str, check: PlannedCheck
) -> CheckResult | None:
    """Return a cached success result when the content key still matches."""
    path = _cache_file(cache_dir, key)
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if (
        payload.get("schema") != CACHE_SCHEMA
        or payload.get("key") != key
        or payload.get("check_id") != check.check_id
        or payload.get("return_code") != 0
    ):
        return None
    return CheckResult(
        check_id=check.check_id,
        description=check.description,
        return_code=0,
        duration_seconds=0.0,
        auto_fixed=False,
        cached=True,
    )


def store_cached_result(cache_dir: Path, key: str, check: PlannedCheck) -> None:
    """Persist one successful check result for the current content key."""
    try:
        cache_dir.mkdir(parents=True, exist_ok=True)
        target = _cache_file(cache_dir, key)
        temporary = target.with_suffix(".tmp")
        temporary.write_text(
            json.dumps(
                {
                    "schema": CACHE_SCHEMA,
                    "key": key,
                    "check_id": check.check_id,
                    "return_code": 0,
                },
                sort_keys=True,
            )
            + "\n",
            encoding="utf-8",
        )
        temporary.replace(target)
    except OSError:
        # Caching is an accelerator; never fail a green check because of it.
        return


@dataclass
class _CheckState:
    """Per-check state accumulated across execution and revalidation passes.

    ``return_code`` starts at 1 so a planned check that never records a real
    result fails closed instead of reporting a pass.
    """

    key: str | None
    return_code: int = 1
    output: str = ""
    duration_seconds: float = 0.0
    cached: bool = False
    auto_fixed: bool = False
    validated_after_fix_attempt: int = 0


def _run_check_batch(
    repo_root: Path, checks: list[PlannedCheck]
) -> dict[str, tuple[int, str, float]]:
    """Run one batch concurrently and return results keyed by check id."""
    with ThreadPoolExecutor(max_workers=min(8, max(1, len(checks)))) as pool:
        futures = {
            check.check_id: pool.submit(_run_check_timed, repo_root, check.command)
            for check in checks
        }
        return {check_id: future.result() for check_id, future in futures.items()}


def _revalidation_candidates(
    repo_root: Path,
    checks: list[PlannedCheck],
    states: Mapping[str, _CheckState],
    fix_attempts: int,
    cache_dir: Path | None,
    paths: list[str] | None,
) -> list[tuple[PlannedCheck, str | None]]:
    """Return checks whose inputs changed because an auto-fix rewrote the tree.

    Revalidation compares each check's content-addressed key before and after
    the fixes. Without a cache directory no pre-fix key exists, so a check is
    re-evaluated unless it validated after the final fix attempt; a check cannot
    report a pass based on a tree a later fix has since replaced.
    """
    if cache_dir is None:
        return [
            (check, None)
            for check in checks
            if states[check.check_id].validated_after_fix_attempt != fix_attempts
        ]
    current_paths = cache_input_paths(repo_root, paths)
    stale: list[tuple[PlannedCheck, str | None]] = []
    for check in checks:
        if check.check_id in NON_CACHEABLE_CHECKS:
            # A non-cacheable check has no stored key, so it always re-validates
            # against the fixed tree. Passing no key also keeps the store path
            # from writing a cache entry that is never read.
            stale.append((check, None))
            continue
        key = check_cache_key(repo_root, check, current_paths)
        if states[check.check_id].key != key:
            stale.append((check, key))
    return stale


def execute_checks(
    repo_root: Path,
    checks: list[PlannedCheck],
    auto_fix: bool,
    *,
    quiet: bool = False,
    results: list[CheckResult] | None = None,
    cache_dir: Path | None = None,
    paths: list[str] | None = None,
) -> int:
    """Execute planned checks concurrently while preserving planned order.

    Successful results are content-addressed in ``cache_dir`` and reused when
    the check command and its input tree are byte-identical. Checks listed in
    ``NON_CACHEABLE_CHECKS`` always run because their result also depends on
    external tool state the key cannot see. Auto-fix is applied
    only to failing checks and is re-run sequentially. A successful fix rewrites
    files other checks read, so checks whose content key changed are re-evaluated
    against the fixed tree before the single final report; unchanged checks keep
    their result or cache entry.
    Returns 0 on success and 1 when any check fails on the final tree.
    """
    states: dict[str, _CheckState] = {}
    pending: list[PlannedCheck] = []

    input_paths = cache_input_paths(repo_root, paths)
    for check in checks:
        key: str | None = None
        cached: CheckResult | None = None
        if cache_dir is not None and check.check_id not in NON_CACHEABLE_CHECKS:
            key = check_cache_key(repo_root, check, input_paths)
            cached = load_cached_result(cache_dir, key, check)
        if cached is None:
            states[check.check_id] = _CheckState(key=key)
            pending.append(check)
        else:
            states[check.check_id] = _CheckState(key=key, return_code=0, cached=True)

    if not quiet:
        for check in pending:
            print(f"[RUN ] {check.check_id}: {check.description}")

    run_results = _run_check_batch(repo_root, pending)
    for check in pending:
        return_code, output, duration = run_results[check.check_id]
        state = states[check.check_id]
        state.return_code = return_code
        state.output = output
        state.duration_seconds = duration
        if return_code == 0 and cache_dir is not None and state.key is not None:
            store_cached_result(cache_dir, state.key, check)

    fix_attempts = 0
    unresolved_fixes: set[str] = set()
    if auto_fix:
        for check in checks:
            state = states[check.check_id]
            if state.cached or state.return_code == 0 or check.fix_command is None:
                continue
            fix_attempts += 1
            if not quiet:
                print(
                    f"[FIX ] Attempting auto-fix for {check.check_id}...",
                    file=sys.stderr,
                )
            fix_code, fix_output, _fix_duration = _run_check_timed(
                repo_root, check.fix_command
            )
            if fix_output and not quiet:
                print(
                    fix_output,
                    end="" if fix_output.endswith("\n") else "\n",
                )
            if fix_code == 0:
                retry_code, retry_output, retry_duration = _run_check_timed(
                    repo_root, check.command
                )
                state.return_code = retry_code
                state.output = retry_output
                state.duration_seconds += retry_duration
                state.validated_after_fix_attempt = fix_attempts
                post_fix_key: str | None = None
                if cache_dir is not None:
                    # The fix rewrote the tree, so key the retry from the
                    # post-fix content; the pre-fix key is stale either way.
                    post_fix_key = check_cache_key(
                        repo_root,
                        check,
                        cache_input_paths(repo_root, paths),
                    )
                    state.key = post_fix_key
                if retry_code == 0:
                    state.auto_fixed = True
                    if cache_dir is not None and post_fix_key is not None:
                        store_cached_result(cache_dir, post_fix_key, check)
            if state.return_code != 0:
                unresolved_fixes.add(check.check_id)

    if fix_attempts:
        revalidate = _revalidation_candidates(
            repo_root, checks, states, fix_attempts, cache_dir, paths
        )
        if revalidate:
            if not quiet:
                for check, _key in revalidate:
                    print(f"[RECHECK] {check.check_id}: revalidating after auto-fix")
            recheck_results = _run_check_batch(
                repo_root, [check for check, _key in revalidate]
            )
            for check, key in revalidate:
                return_code, output, duration = recheck_results[check.check_id]
                state = states[check.check_id]
                state.return_code = return_code
                state.output = output
                state.duration_seconds += duration
                state.cached = False
                if return_code == 0:
                    if cache_dir is not None and key is not None:
                        state.key = key
                        store_cached_result(cache_dir, key, check)
                else:
                    state.auto_fixed = False

    failures: list[PlannedCheck] = []
    for check in checks:
        state = states[check.check_id]
        if state.output and not quiet:
            print(state.output, end="" if state.output.endswith("\n") else "\n")
        if state.return_code == 0:
            if not quiet:
                suffix = ""
                if state.cached:
                    suffix = " (cached)"
                elif state.auto_fixed:
                    suffix = " (auto-fixed)"
                print(f"[PASS] {check.check_id}{suffix}")
        else:
            if not quiet:
                if check.check_id in unresolved_fixes:
                    print(
                        f"[FIX ] Auto-fix did not resolve {check.check_id}.",
                        file=sys.stderr,
                    )
                print(f"[FAIL] {check.check_id}", file=sys.stderr)
            failures.append(check)
        if results is not None:
            results.append(
                CheckResult(
                    check_id=check.check_id,
                    description=check.description,
                    return_code=state.return_code,
                    duration_seconds=state.duration_seconds,
                    auto_fixed=state.auto_fixed,
                    cached=state.cached,
                )
            )

    if not failures:
        if not quiet:
            print("All agent preflight checks passed.")
        return 0

    if not quiet:
        print("Agent preflight checks failed:", file=sys.stderr)
        for check in failures:
            print(f"- {check.check_id}: {check.description}", file=sys.stderr)
            if check.fix_hint:
                label = "auto-fix" if check.fix_command is not None else "manual-fix"
                print(f"{label}: {check.fix_hint}", file=sys.stderr)
    return 1


def build_parser() -> argparse.ArgumentParser:
    """Build argument parser."""
    parser = argparse.ArgumentParser(
        description=(
            "Run changed-file-aware preflight checks for agentic workflows."
        )
    )
    parser.add_argument(
        "--all",
        "--full",
        dest="all",
        action="store_true",
        help=(
            "Run all changed-file-independent checks (full handoff tier). The "
            "network-bound TLA+ pin reconciliation is selected only by a changed "
            "pin surface; the PR gate always reconciles a pin rotation."
        ),
    )
    parser.add_argument(
        "--auto-fix",
        action="store_true",
        help="Attempt configured auto-fixes for failing checks, then re-run them.",
    )
    parser.add_argument(
        "--files",
        nargs="*",
        help="Optional explicit file list (repository-relative) used for check selection.",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Print changed files and selected checks.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit a machine-readable JSON result with per-check timings.",
    )
    parser.add_argument(
        "--timings",
        action="store_true",
        help="Print per-check wall-clock timings after the run.",
    )
    parser.add_argument(
        "--no-cache",
        action="store_true",
        help="Disable content-addressed result caching.",
    )
    parser.add_argument(
        "--cache-dir",
        type=Path,
        default=DEFAULT_CACHE_DIR,
        help="Directory for content-addressed check results.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    """Entry point."""
    parser = build_parser()
    args = parser.parse_args(argv)

    repo_root = repo_root_from_script()

    selection_files: set[str]
    if args.files:
        changed_files = normalize_paths(args.files)
        selection_files = changed_files
    elif args.all:
        changed_files = set()
        selection_files, selection_note = collect_full_selection_files(repo_root)
        if selection_note is not None:
            print(
                "note: --full selection is incomplete "
                f"({selection_note}); a committed tla-tools-digest rotation may "
                "be skipped. The PR gate will reconcile the pin.",
                file=sys.stderr,
            )
    else:
        try:
            changed_files = collect_changed_files(repo_root)
        except RuntimeError as exc:
            print(str(exc), file=sys.stderr)
            print(
                "Refusing to guess a check set. Resolve the Git state and rerun, "
                "or pass --full explicitly.",
                file=sys.stderr,
            )
            return 2
        selection_files = changed_files

    if not args.all and not changed_files:
        print("No changed files detected; skipping preflight checks.")
        if args.json:
            print(
                json.dumps(
                    {
                        "passed": True,
                        "checks": [],
                        "changed_files": [],
                        "selection_files": [],
                        "pytest": None,
                    },
                    sort_keys=True,
                )
            )
        return 0

    existing_files = {
        path for path in changed_files if (repo_root / path).is_file()
    }
    planned_checks = plan_checks(
        selection_files,
        run_all=args.all,
        existing_files=existing_files,
        release_branch=on_release_branch(repo_root),
    )

    if args.verbose:
        if changed_files:
            print("Changed files:")
            for path in sorted(changed_files):
                print(f"  - {path}")
        else:
            print("Changed files: (none provided)")
        print("Planned checks:")
        for check in planned_checks:
            print(f"  - {check.check_id}")

    if not planned_checks:
        print("No relevant preflight checks for the current file set.")
        if args.json:
            print(
                json.dumps(
                    {
                        "passed": True,
                        "checks": [],
                        "changed_files": sorted(changed_files),
                        "selection_files": sorted(selection_files),
                        "pytest": None,
                    },
                    sort_keys=True,
                )
            )
        return 0

    pytest_environment = (
        get_pytest_environment() if plan_uses_pytest(planned_checks) else None
    )
    if not args.json and pytest_environment is not None:
        print(f"Python: {pytest_environment.describe_selection()}", flush=True)

    pytest_payload: dict[str, str | None] | None = None
    if pytest_environment is not None:
        selected_pytest = pytest_environment.selected
        pytest_payload = {
            "executable": selected_pytest.executable
            if selected_pytest is not None
            else None,
            "origin": selected_pytest.origin if selected_pytest is not None else None,
            "version": selected_pytest.version if selected_pytest is not None else None,
            "selection": pytest_environment.describe_selection(),
        }

    results: list[CheckResult] = []
    exit_code = execute_checks(
        repo_root,
        planned_checks,
        auto_fix=args.auto_fix,
        quiet=args.json,
        results=results,
        cache_dir=None if args.no_cache else args.cache_dir,
    )

    if args.json:
        print(
            json.dumps(
                {
                    "passed": exit_code == 0,
                    "changed_files": sorted(changed_files),
                    "selection_files": sorted(selection_files),
                    "checks": [asdict(result) for result in results],
                    "pytest": pytest_payload,
                },
                sort_keys=True,
            )
        )
    elif args.timings:
        print("")
        print("Preflight timings:")
        for result in sorted(results, key=lambda item: -item.duration_seconds):
            print(
                f"  {result.duration_seconds:8.3f}s  {result.check_id} "
                f"(rc={result.return_code})"
            )
        total = sum(result.duration_seconds for result in results)
        print(f"  {total:8.3f}s  total")

    return exit_code


if __name__ == "__main__":
    sys.exit(main())
