#!/usr/bin/env python3
"""Regression tests for local Git hook policy."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import pytest

try:
    import yaml

    HAS_YAML = True
except ImportError:
    HAS_YAML = False


REPO_ROOT = Path(__file__).resolve().parents[2]
CONFIG_PATH = REPO_ROOT / ".pre-commit-config.yaml"
DOCS_CONTRIBUTING = REPO_ROOT / "docs" / "contributing.md"
INSTALL_HOOKS = REPO_ROOT / "scripts" / "install-hooks.sh"
DEVCONTAINER_BOOTSTRAP = REPO_ROOT / ".devcontainer" / "devcontainer-bootstrap.sh"
LEGACY_PRE_COMMIT = REPO_ROOT / "scripts" / "pre-commit"
CARGO_HACK_WRAPPER = REPO_ROOT / "scripts" / "build" / "check-cargo-hack.py"
RUSTFMT_WRAPPER = REPO_ROOT / "scripts" / "build" / "run-cargo-fmt.py"
CI_DOCS_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-docs.yml"
CI_VERSION_SYNC_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-version-sync.yml"

SLOW_HOOK_IDS = {
    "cargo-clippy",
    "rustdoc-links",
    "check-links",
    "check-agent-skills",
    "check-code-fence-syntax",
    "check-derive-bounds",
    "check-doc-claims",
    "check-hook-output-format",
    "check-shell-portability",
    "cargo-hack-check",
    "sync-version-check",
}
PRE_PUSH_ALLOWLIST = {"check-issue-template-versions"}
# Commit-stage hooks that rewrite files or the Git index, in run order. prek runs
# hooks that share a `priority` concurrently, so each fixer needs its own
# priority, below the one shared by every read-only hook (#889).
FIXER_HOOK_IDS = (
    "trailing-whitespace",
    "end-of-file-fixer",
    "mixed-line-ending",
    "cargo-fmt",
    "rumdl",
)
# Read-only hooks whose source still matches a write marker, and why it is safe
# to run them concurrently with other read-only hooks.
WRITE_MARKER_ALLOWLIST = {
    # `sync` rewrites lockfiles; the hook runs only `check-structure`.
    "workspace-lock-structure": "check-structure",
}
# Commit-stage hooks whose entry is an external tool rather than a repository
# script. Each writes only its own cache.
EXTERNAL_READ_ONLY_HOOK_IDS = {"mypy"}
# A heuristic backstop, not a proof: it reads only the hook's entry script, so
# writes inside imported helpers or wrapped `git` calls are not seen. Reviewers
# still classify each new hook.
WRITE_MARKERS = (
    re.compile(r"\.write_(?:text|bytes)\(|\.(?:unlink|rename|rmdir)\("),
    re.compile(r"\bos\.(?:replace|remove|rename|unlink)\(|\bshutil\.(?:move|copy\w*|rmtree)\("),
    re.compile(r"""\bopen\([^)]*["'](?:[wax]|r\+)[bt+]*["']"""),
    re.compile(r"""mode=["'](?:[wax]|r\+)"""),
    re.compile(r"""["']--(?:fix|write)["']|["']rustfmt["']|["']cargo["'],\s*["']fmt["']"""),
    re.compile(
        r"""["']git["'],\s*["'](?:add|rm|mv|stash|update-index|checkout|restore|reset|commit)["']"""
        r"""|["']add["'],\s*["']--"""
    ),
)
PREK_VERSION = "0.6.1"
# Every file that names the prek version a contributor or the image installs.
PREK_PIN_FILES = (
    ".devcontainer/Dockerfile",
    ".devcontainer/README.md",
    ".pre-commit-config.yaml",
    "docs/contributing.md",
    "scripts/install-hooks.sh",
    "scripts/pre-commit.py",
)
MANUAL_DOC_HOOK_IDS = {
    "cargo-clippy",
    "rustdoc-links",
    "check-links",
    "cargo-hack-check",
    "check-agent-skills",
    "check-shell-portability",
    "sync-version-check",
    "check-doc-claims",
    "check-derive-bounds",
}
DOCS_WORKFLOW_REQUIRED_PATHS = {
    "**.md",
    "**.rs",
    "Cargo.toml",
    "Cargo.lock",
    ".cargo/config.toml",
    "docs/**",
    "scripts/docs/**",
    "scripts/tests/**",
    "scripts/release/**",
    "scripts/ci/check-doc-claims.py",
    "scripts/ci/sync-issue-template-versions.py",
    "scripts/hooks/check-wire-golden-immutable.py",
    "scripts/ci/check-derive-bounds.py",
    "rumdl.toml",
    ".lychee.toml",
    ".vale.ini",
    ".vale/**",
    ".github/actions/install-cargo-tool/**",
    ".github/actions/install-pinned-nightly/**",
    ".github/workflows/ci-docs.yml",
    ".github/workflows/sync-issue-template.yml",
    ".github/ISSUE_TEMPLATE/bug_report.yml",
    ".github/workflows/ci-rust.yml",
    ".github/workflows/release-prepare.yml",
    ".github/workflows/publish.yml",
    ".github/workflows/ci-version-sync.yml",
    ".github/workflows/ci-verification.yml",
}
DOCS_WORKFLOW_FORBIDDEN_PATHS = {
    "scripts/**",
    "**.toml",
    "**.yml",
    "**.yaml",
    "**.sh",
    "**.txt",
    "**.json",
}
VERSION_SYNC_REQUIRED_PATH_GLOBS = {
    "**.rs",
    "**.md",
    "**.toml",
    "**.yml",
    "**.yaml",
    "**.sh",
    "**.txt",
    "**.json",
}
VERSION_SYNC_REQUIRED_PATHS = {
    "**/Cargo.lock",
    "scripts/release/**",
    "scripts/sync-version.sh",
    "scripts/hooks/check-wire-golden-immutable.py",
    ".github/workflows/ci-version-sync.yml",
}


@pytest.fixture()
def pre_commit_config() -> dict:
    """Load the pre-commit configuration."""
    if not HAS_YAML:
        pytest.skip("PyYAML not installed")
    return yaml.safe_load(CONFIG_PATH.read_text(encoding="utf-8"))


def _all_hooks(config: dict) -> list[dict]:
    hooks: list[dict] = []
    for repo in config["repos"]:
        hooks.extend(repo.get("hooks", []))
    return hooks


def _commit_stage_hooks(config: dict) -> list[dict]:
    default_stages = config.get("default_stages", ["pre-commit"])
    return [
        hook
        for hook in _all_hooks(config)
        if "pre-commit" in hook.get("stages", default_stages)
    ]


def _hook_by_id(config: dict, hook_id: str) -> dict:
    for hook in _all_hooks(config):
        if hook["id"] == hook_id:
            return hook
    raise AssertionError(f"Hook {hook_id!r} not found")


def _load_yaml(path: Path) -> dict:
    if not HAS_YAML:
        pytest.skip("PyYAML not installed")
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def _workflow_paths(workflow: dict, event: str) -> set[str]:
    on_block = workflow.get("on")
    if on_block is None:
        on_block = workflow.get(True)
    assert isinstance(on_block, dict), "Workflow missing on block"

    event_block = on_block.get(event)
    assert isinstance(event_block, dict), f"Workflow missing {event!r} block"

    paths = event_block.get("paths")
    assert isinstance(paths, list), f"Workflow {event!r} block missing paths"
    return {str(path) for path in paths}


def test_default_hook_stage_is_fast_pre_commit(pre_commit_config: dict) -> None:
    """Unstaged hooks must not implicitly run during pre-push."""
    assert pre_commit_config.get("default_stages") == ["pre-commit"]


def test_fixers_run_serially_before_parallel_read_only_hooks(
    pre_commit_config: dict,
) -> None:
    """prek runs equal priorities concurrently: no fixer may share one (#889)."""
    commit_hooks = _commit_stage_hooks(pre_commit_config)
    unprioritized = [
        hook["id"]
        for hook in commit_hooks
        if type(hook.get("priority")) is not int
    ]
    assert not unprioritized, f"commit-stage hooks without a priority: {unprioritized}"

    fixers = [hook for hook in commit_hooks if hook["id"] in FIXER_HOOK_IDS]
    assert tuple(hook["id"] for hook in fixers) == FIXER_HOOK_IDS
    fixer_priorities = [hook["priority"] for hook in fixers]
    assert fixer_priorities == sorted(set(fixer_priorities)), (
        f"fixers must have strictly increasing priorities: {fixer_priorities}"
    )

    read_only_priorities = {
        hook["priority"] for hook in commit_hooks if hook["id"] not in FIXER_HOOK_IDS
    }
    assert len(read_only_priorities) == 1, (
        f"read-only hooks must share one priority: {sorted(read_only_priorities)}"
    )
    assert max(fixer_priorities) < min(read_only_priorities)


def test_hooks_outside_the_commit_stage_keep_the_serial_default(
    pre_commit_config: dict,
) -> None:
    """Without a priority, prek orders hooks by position, so they stay serial."""
    commit_hook_ids = {hook["id"] for hook in _commit_stage_hooks(pre_commit_config)}
    prioritized = [
        hook["id"]
        for hook in _all_hooks(pre_commit_config)
        if hook["id"] not in commit_hook_ids and "priority" in hook
    ]
    assert not prioritized, f"manual or pre-push hooks set a priority: {prioritized}"


def test_only_declared_fixers_write_files(pre_commit_config: dict) -> None:
    """A new file-writing hook must be declared a serial fixer, not run in parallel."""
    undeclared: list[str] = []
    for hook in _commit_stage_hooks(pre_commit_config):
        hook_id = hook["id"]
        if hook_id in FIXER_HOOK_IDS:
            continue
        scripts = re.findall(r"scripts/\S+\.(?:py|sh)", hook["entry"])
        if not scripts:
            assert hook_id in EXTERNAL_READ_ONLY_HOOK_IDS, (
                f"{hook_id} runs an external tool; classify it as a fixer or read-only"
            )
            continue
        source = (REPO_ROOT / scripts[0]).read_text(encoding="utf-8")
        if any(marker.search(source) for marker in WRITE_MARKERS):
            command = WRITE_MARKER_ALLOWLIST.get(hook_id)
            if command is None or not hook["entry"].endswith(f" {command}"):
                undeclared.append(hook_id)
    assert not undeclared, f"hooks that may write files but are not fixers: {undeclared}"


def test_write_markers_detect_the_declared_fixers(pre_commit_config: dict) -> None:
    """The write scan must recognize every Python fixer, or it proves nothing."""
    undetected: list[str] = []
    for hook_id in FIXER_HOOK_IDS:
        entry = _hook_by_id(pre_commit_config, hook_id)["entry"]
        script = re.findall(r"scripts/\S+\.py", entry)[0]
        source = (REPO_ROOT / script).read_text(encoding="utf-8")
        if not any(marker.search(source) for marker in WRITE_MARKERS):
            undetected.append(hook_id)
    assert not undetected, f"write markers miss fixers: {undetected}"


def test_prek_version_is_pinned_consistently() -> None:
    """The image, installer, and docs must install the same prek."""
    for relative in PREK_PIN_FILES:
        pins = set(
            re.findall(r"prek==([0-9][0-9A-Za-z.]*)", (REPO_ROOT / relative).read_text(encoding="utf-8"))
        )
        assert pins == {PREK_VERSION}, f"{relative} pins prek {sorted(pins)}"


def _hook_repo(tmp_path: Path) -> tuple[Path, Path, dict[str, str]]:
    """A Git repository with the installer, plus a stub prek that logs its args."""
    repo = tmp_path / "repo"
    (repo / "scripts").mkdir(parents=True)
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / "scripts" / "install-hooks.sh").write_text(
        INSTALL_HOOKS.read_text(encoding="utf-8"), encoding="utf-8"
    )
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    log = tmp_path / "prek.log"
    stub = bin_dir / "prek"
    stub.write_text(f'#!/bin/sh\necho "$*" >> "{log}"\n', encoding="utf-8")
    stub.chmod(0o755)
    env = {"PATH": f"{bin_dir}:/usr/bin:/bin", "HOME": str(tmp_path)}
    return repo, log, env


PRE_COMMIT_GENERATED = "#!/usr/bin/env bash\n# File generated by pre-commit: https://pre-commit.com\n"


def test_migrate_replaces_only_hooks_generated_by_pre_commit(tmp_path: Path) -> None:
    """A rebuilt image has no pre-commit, so its generated hooks must move to prek."""
    repo, log, env = _hook_repo(tmp_path)
    hooks = repo / ".git" / "hooks"
    (hooks / "pre-commit").write_text(PRE_COMMIT_GENERATED, encoding="utf-8")
    (hooks / "pre-push").write_text("#!/bin/sh\necho custom\n", encoding="utf-8")

    result = subprocess.run(
        ["bash", "scripts/install-hooks.sh", "--migrate"],
        cwd=repo, env=env, capture_output=True, text=True, check=False,
    )

    assert result.returncode == 0, result.stderr
    assert log.read_text(encoding="utf-8").splitlines() == ["install --hook-type pre-commit"]
    assert (hooks / "pre-push").read_text(encoding="utf-8") == "#!/bin/sh\necho custom\n"


def test_migrate_leaves_non_pre_commit_hooks_alone(tmp_path: Path) -> None:
    repo, log, env = _hook_repo(tmp_path)
    (repo / ".git" / "hooks" / "pre-push").write_text("#!/bin/sh\necho custom\n", encoding="utf-8")

    result = subprocess.run(
        ["bash", "scripts/install-hooks.sh", "--migrate"],
        cwd=repo, env=env, capture_output=True, text=True, check=False,
    )

    assert result.returncode == 0, result.stderr
    assert not log.exists()


def test_migrate_fails_loudly_without_prek(tmp_path: Path) -> None:
    repo, _log, env = _hook_repo(tmp_path)
    (repo / ".git" / "hooks" / "pre-commit").write_text(PRE_COMMIT_GENERATED, encoding="utf-8")
    env["PATH"] = "/usr/bin:/bin"

    result = subprocess.run(
        ["bash", "scripts/install-hooks.sh", "--migrate"],
        cwd=repo, env=env, capture_output=True, text=True, check=False,
    )

    assert result.returncode != 0
    assert f"pip install prek=={PREK_VERSION}" in result.stderr


def test_uninstall_restores_a_custom_hook_wrapped_by_pre_commit(tmp_path: Path) -> None:
    """pre-commit's migration mode saved the custom hook as .legacy: put it back."""
    repo, _log, env = _hook_repo(tmp_path)
    hooks = repo / ".git" / "hooks"
    (hooks / "pre-commit").write_text(PRE_COMMIT_GENERATED, encoding="utf-8")
    (hooks / "pre-commit.legacy").write_text("#!/bin/sh\necho custom\n", encoding="utf-8")

    result = subprocess.run(
        ["bash", "scripts/install-hooks.sh", "--uninstall"],
        cwd=repo, env=env, capture_output=True, text=True, check=False,
    )

    assert result.returncode == 0, result.stderr
    assert (hooks / "pre-commit").read_text(encoding="utf-8") == "#!/bin/sh\necho custom\n"
    assert not (hooks / "pre-commit.legacy").exists()


def test_devcontainer_bootstrap_migrates_git_hooks() -> None:
    """Every container start replaces hooks the image can no longer run."""
    content = DEVCONTAINER_BOOTSTRAP.read_text(encoding="utf-8")
    assert 'bash "${installer}" --migrate' in content
    assert "\nmigrate_git_hooks\n" in content


def test_markdown_lint_hook_uses_rumdl(pre_commit_config: dict) -> None:
    """The Rust markdown linter is the only staged-file markdown authority."""
    hook = _hook_by_id(pre_commit_config, "rumdl")
    assert hook["entry"] == "python scripts/hooks/rumdl.py"
    assert hook["types"] == ["markdown"]
    assert not any(
        candidate["id"] == "markdownlint" for candidate in _all_hooks(pre_commit_config)
    )
    assert (REPO_ROOT / "rumdl.toml").is_file()


def test_slow_hooks_are_manual_only(pre_commit_config: dict) -> None:
    """Slow full-repository checks must not block commit or push."""
    for hook_id in sorted(MANUAL_DOC_HOOK_IDS):
        hook = _hook_by_id(pre_commit_config, hook_id)
        assert hook.get("stages") == ["manual"], (
            f"{hook_id} must stay manual-only; current stages={hook.get('stages')!r}"
        )


def test_pre_push_hooks_are_explicitly_allowlisted(pre_commit_config: dict) -> None:
    """Pre-push must stay lightweight and opt-in per hook."""
    pre_push_hooks = {
        hook["id"]
        for hook in _all_hooks(pre_commit_config)
        if hook.get("stages") == ["pre-push"]
    }

    assert pre_push_hooks <= PRE_PUSH_ALLOWLIST


def test_wire_golden_hook_checks_the_staged_diff_every_commit(
    pre_commit_config: dict,
) -> None:
    """Deletion, rename, and partial staging must not bypass wire immutability."""
    hook = _hook_by_id(pre_commit_config, "wire-golden-immutable")
    assert hook["entry"] == (
        "python scripts/hooks/check-wire-golden-immutable.py --cached"
    )
    assert hook["pass_filenames"] is False
    assert hook["always_run"] is True


def test_workspace_lock_structure_hook_is_fast_and_surface_scoped(
    pre_commit_config: dict,
) -> None:
    hook = _hook_by_id(pre_commit_config, "workspace-lock-structure")

    assert hook["entry"] == (
        "python scripts/release/workspace_locks.py check-structure"
    )
    assert hook["pass_filenames"] is False
    assert "Cargo\\.(toml|lock)" in hook["files"]
    assert "scripts/release/" in hook["files"]
    assert hook.get("stages", ["pre-commit"]) == ["pre-commit"]


@pytest.mark.parametrize("path", [DOCS_CONTRIBUTING])
def test_docs_install_both_framework_hooks(path: Path) -> None:
    """Contributor docs must install both managed hook types."""
    content = path.read_text(encoding="utf-8")

    assert "prek install --hook-type pre-commit --hook-type pre-push" in content
    assert "prek install\n" not in content
    assert "pre-commit install" not in content
    assert f"pip install prek=={PREK_VERSION}" in content


def test_install_script_uses_prek_for_both_hooks() -> None:
    """The helper installer must not reinstall the old standalone hook."""
    content = INSTALL_HOOKS.read_text(encoding="utf-8")

    install_command = "prek install --hook-type pre-commit --hook-type pre-push"
    assert install_command in content
    # --force would delete custom hooks instead of keeping them in migration mode.
    assert f"{install_command} --force" not in content
    assert f"{install_command} -f" not in content
    assert "pre-commit install" not in content
    assert f"pip install prek=={PREK_VERSION}" in content
    # Hooks generated by either framework are managed, not custom.
    assert "File generated by prek" in content
    assert "File generated by pre-commit" in content
    assert 'HOOK_SOURCE="$SCRIPT_DIR/pre-commit"' not in content
    assert 'cp "$HOOK_SOURCE" "$HOOK_DEST"' not in content
    assert "pre-commit install --hook-type pre-commit --hook-type pre-push --overwrite" not in content
    assert "Preserved custom $hook hook" in content
    assert "Removed legacy Fortress Rollback $hook hook" in content
    assert "Pre-commit hook for Fortress Rollback" in content


def test_legacy_pre_commit_fails_cargo_bump_with_unstaged_work(tmp_path: Path) -> None:
    """The legacy hook must not auto-stage unrelated unstaged files."""
    repo = tmp_path / "repo"
    scripts_dir = repo / "scripts"
    scripts_dir.mkdir(parents=True)
    (scripts_dir / "pre-commit").write_text(
        LEGACY_PRE_COMMIT.read_text(encoding="utf-8"),
        encoding="utf-8",
    )
    sync_stub = scripts_dir / "sync-version.sh"
    sync_stub.write_text(
        "#!/bin/sh\n"
        "echo 'sync-version.sh should not run when unstaged changes exist' >&2\n"
        "exit 99\n",
        encoding="utf-8",
    )
    sync_stub.chmod(0o755)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "1.2.3"\n',
        encoding="utf-8",
    )
    subprocess.run(["git", "init"], cwd=repo, check=True, capture_output=True, text=True)
    subprocess.run(
        ["git", "config", "user.email", "tests@example.com"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )
    subprocess.run(
        ["git", "config", "user.name", "Hook Tests"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )
    subprocess.run(["git", "add", "."], cwd=repo, check=True, capture_output=True, text=True)
    subprocess.run(
        ["git", "commit", "-m", "init"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "1.2.4"\n',
        encoding="utf-8",
    )
    subprocess.run(
        ["git", "add", "Cargo.toml"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )
    (repo / "README.md").write_text("unstaged work\n", encoding="utf-8")

    result = subprocess.run(
        ["bash", "scripts/pre-commit"],
        cwd=repo,
        capture_output=True,
        text=True,
        check=False,
    )

    combined = result.stdout + result.stderr
    assert result.returncode == 1, combined
    assert (
        "Unstaged or untracked changes are present while Cargo.toml has a staged version bump"
        in combined
    )
    assert "sync-version.sh should not run" not in combined


def test_cargo_hack_local_excludes_match_ci_slow_features() -> None:
    """Local cargo-hack runs must avoid bundled Z3 builds."""
    content = CARGO_HACK_WRAPPER.read_text(encoding="utf-8")

    assert "z3-verification,z3-verification-bundled" in content
    assert "graphical-examples" not in content


def test_rust_formatter_wrapper_is_file_scoped() -> None:
    """Fast Rust formatting must not mutate unrelated Rust files."""
    content = RUSTFMT_WRAPPER.read_text(encoding="utf-8")

    assert '"rustfmt"' in content
    assert "skip_children=true" in content
    assert '["cargo", "fmt"]' not in content
    assert "Run cargo fmt to auto-fix" not in content
    assert "Failed to run cargo fmt" not in content


@pytest.mark.parametrize("path", [DOCS_CONTRIBUTING])
def test_manual_hook_docs_run_against_all_files(path: Path) -> None:
    """Manual safety-net commands must not silently skip unstaged checks."""
    content = path.read_text(encoding="utf-8")

    for hook_id in sorted(MANUAL_DOC_HOOK_IDS):
        assert (
            f"prek run --hook-stage manual {hook_id} --all-files" in content
        ), f"{path} does not document --all-files for {hook_id}"


def test_ci_docs_enforces_manual_policy_checks() -> None:
    """Checks removed from fast hooks must still have CI coverage."""
    content = CI_DOCS_WORKFLOW.read_text(encoding="utf-8")

    assert "python3 scripts/ci/check-doc-claims.py" in content
    assert "python3 scripts/ci/check-derive-bounds.py" in content
    assert "bash scripts/sync-version.sh --check" not in content


def test_ci_docs_trigger_paths_are_scoped() -> None:
    """Docs CI must not include broad non-doc globs introduced for version sync."""
    workflow = _load_yaml(CI_DOCS_WORKFLOW)

    for event in ("push", "pull_request"):
        paths = _workflow_paths(workflow, event)
        assert DOCS_WORKFLOW_REQUIRED_PATHS <= paths
        assert DOCS_WORKFLOW_FORBIDDEN_PATHS.isdisjoint(paths)


def test_version_sync_workflow_handles_broad_version_globs() -> None:
    """Broad extension globs belong in the dedicated version-sync workflow."""
    content = CI_VERSION_SYNC_WORKFLOW.read_text(encoding="utf-8")
    workflow = _load_yaml(CI_VERSION_SYNC_WORKFLOW)

    assert "bash scripts/sync-version.sh --check" in content
    for event in ("push", "pull_request"):
        paths = _workflow_paths(workflow, event)
        assert VERSION_SYNC_REQUIRED_PATH_GLOBS <= paths
        assert VERSION_SYNC_REQUIRED_PATHS <= paths


def test_version_sync_workflow_enforces_committed_wire_golden_diff() -> None:
    """PR CI must compare immutable fixtures against the actual base commit."""
    content = CI_VERSION_SYNC_WORKFLOW.read_text(encoding="utf-8")

    assert "fetch-depth: 0" in content
    assert "if: github.event_name == 'pull_request'" in content
    assert "BASE_SHA: ${{ github.event.pull_request.base.sha }}" in content
    assert (
        'python3 scripts/hooks/check-wire-golden-immutable.py --base-ref "$BASE_SHA"'
        in content
    )
