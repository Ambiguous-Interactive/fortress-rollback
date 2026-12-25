#!/usr/bin/env python3
"""Offline invariants for release preparation and publishing workflows."""

import ast
import json
import re
import sys
from pathlib import Path

import pytest
import yaml

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python 3.10 fallback
    import tomli as tomllib  # type: ignore[no-redef]

REPO_ROOT = Path(__file__).resolve().parents[2]
PREPARE = REPO_ROOT / ".github" / "workflows" / "release-prepare.yml"
PUBLISH = REPO_ROOT / ".github" / "workflows" / "publish.yml"
VERSION_SYNC = REPO_ROOT / ".github" / "workflows" / "ci-version-sync.yml"
VERIFICATION = REPO_ROOT / ".github" / "workflows" / "ci-verification.yml"
RUST_CI = REPO_ROOT / ".github" / "workflows" / "ci-rust.yml"
DOCS_CI = REPO_ROOT / ".github" / "workflows" / "ci-docs.yml"
PUBLISHING_SKILL = REPO_ROOT / ".agents" / "skills" / "publishing" / "SKILL.md"
SYNC_ISSUE_TEMPLATE = REPO_ROOT / ".github" / "workflows" / "sync-issue-template.yml"
RELEASE_STATE_CI = REPO_ROOT / ".github" / "workflows" / "ci-release-state.yml"
CARGO_MANIFEST = REPO_ROOT / "Cargo.toml"
RELEASE_TOOLCHAIN = REPO_ROOT / ".github" / "actions" / "install-pinned-release" / "toolchain"
RELEASE_REQUIREMENTS = REPO_ROOT / "scripts" / "release" / "requirements.txt"
AGENT_PREFLIGHT = REPO_ROOT / "scripts" / "ci" / "agent-preflight.py"
CONFTEST = REPO_ROOT / "scripts" / "tests" / "conftest.py"


def test_prepare_workflow_opens_ci_capable_release_pr() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    assert "workflow_dispatch:" in text
    assert "type: choice" in text
    for bump in ("patch", "minor", "major"):
        assert f"- {bump}" in text
    assert "actions/create-github-app-token@" in text
    assert "Select release App credentials" in text
    assert "AUTO_COMMIT_APP_PRIVATE_KEY" in text
    assert "RELEASE_APP_PRIVATE_KEY" in text
    assert "steps.app-credentials.outputs.app_id" in text
    assert "steps.app-credentials.outputs.private_key" in text
    assert "installation/repositories" in text
    assert "steps.app-token.outputs.token" in text
    assert "scripts/release/prepare_release.py" in text
    assert 'refs/heads/${DEFAULT_BRANCH}' in text
    assert "scripts/release/release_branch.py resolve" in text
    assert "scripts/release/release_branch.py ensure-pr" in text
    assert "credential.helper" in text
    assert "credential.https://github.com.username" in text
    assert "http.https://github.com/.extraheader" not in text
    assert "--head-sha \"${head_sha}\"" in text


def test_prepare_workflow_uses_canonical_lock_transaction_and_summary() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    tooling_test_command = "python3 -m pytest scripts/tests/test_workspace_locks.py"
    assert text.index(tooling_test_command) < text.index(
        "python3 scripts/release/prepare_release.py"
    )
    for test_file in (
        "test_prepare_release.py",
        "test_release_policy.py",
        "test_release_state.py",
        "test_release_state_ci.py",
        "test_release_checkpoint.py",
        "test_publish_state.py",
        "test_release_branch.py",
        "test_main_ruleset.py",
        "test_sync_issue_template_versions.py",
        "test_issue_template_versions_wiring.py",
        "test_release_workflows.py",
    ):
        assert text.count(test_file) == 2
    assert (
        AGENT_PREFLIGHT.read_text(encoding="utf-8").count(
            '"scripts/tests/test_main_ruleset.py"'
        )
        >= 2
    )
    assert "scripts/release/workspace_locks.py sync" in text
    assert "scripts/release/workspace_locks.py check" in text
    assert "git diff --binary -- ." in text
    assert "cmp -s" in text
    assert "Release preparation omitted canonical synchronizer output" in text
    assert "--no-deps" not in text
    assert "git --no-pager diff --cached --binary -- ." in text
    assert 'git --no-pager diff --binary "${BASE_SHA}..HEAD" -- .' in text
    assert "GITHUB_STEP_SUMMARY" in text
    assert "current_version=" in text
    assert "prepared_version=" in text
    assert "workspace_root=" in text
    assert "s/^workspace_root=//p" in text
    assert 'printf -- "- \\`%s\\`\\n" "${workspace_root}"' in text
    assert "--dry-run" in text


def test_publish_workflow_has_one_manual_entrypoint() -> None:
    text = PUBLISH.read_text(encoding="utf-8")
    on_block = text.split("permissions:", maxsplit=1)[0]

    assert "workflow_dispatch:" in on_block
    assert "push:" not in on_block
    assert "concurrency:" in text
    assert "group: release-${{ github.event.inputs.release_version }}" in text
    assert "Require default branch dispatch" in text


def test_release_workflows_pin_external_actions_and_rust_compiler() -> None:
    external_use = re.compile(
        r"(?m)^\s+uses:\s+(?!\./)(?P<action>[^@\s]+)@(?P<ref>[^\s#]+)"
    )

    for workflow in (PREPARE, PUBLISH, SYNC_ISSUE_TEMPLATE, RELEASE_STATE_CI, WEEKLY):
        text = workflow.read_text(encoding="utf-8")
        uses = list(external_use.finditer(text))
        assert uses, f"{workflow.name} has no external action references"
        for match in uses:
            assert re.fullmatch(r"[0-9a-f]{40}", match.group("ref")), (
                f"{workflow.name} must pin {match.group('action')} to a full commit SHA"
            )

    prepare = PREPARE.read_text(encoding="utf-8")
    publish = PUBLISH.read_text(encoding="utf-8")
    release_state_ci = RELEASE_STATE_CI.read_text(encoding="utf-8")
    assert "uses: ./.github/actions/install-pinned-release" in prepare
    assert "uses: ./trusted/.github/actions/install-pinned-release" in publish
    assert (
        "uses: ./verifier/.github/actions/install-pinned-release"
        in release_state_ci
    )
    assert RELEASE_TOOLCHAIN.read_text(encoding="utf-8").strip() == "1.96.1"
    for text in (prepare, publish, release_state_ci):
        assert "dtolnay/rust-toolchain@" not in text
        assert "toolchain: stable" not in text
        assert "toolchain: 1.96.1" not in text

    assert "steps.release-rust.outputs.toolchain" in publish


def test_publish_cache_is_scoped_to_pinned_release_toolchain() -> None:
    publish = PUBLISH.read_text(encoding="utf-8")
    prefix = (
        "publish-${{ runner.os }}-rust-"
        "${{ steps.release-rust.outputs.toolchain }}-cargo-"
    )

    assert f"key: {prefix}${{{{ hashFiles('candidate/**/Cargo.lock') }}}}" in publish
    assert f"restore-keys: |\n            {prefix}\n" in publish
    assert publish.count(prefix) == 2
    assert "publish-${{ runner.os }}-cargo-" not in publish
    assert "candidate/target" in publish


def test_prepare_uses_exact_python_and_hash_locked_test_dependencies() -> None:
    text = PREPARE.read_text(encoding="utf-8")
    requirements = RELEASE_REQUIREMENTS.read_text(encoding="utf-8")

    assert re.search(r"actions/setup-python@[0-9a-f]{40} # v[0-9]", text)
    assert 'python-version: "3.13.5"' in text
    assert "--require-hashes" in text
    assert "--only-binary=:all:" in text
    assert "--requirement scripts/release/requirements.txt" in text
    assert "pip install pytest" not in text
    assert "pytest==" in requirements
    # Every logical requirement line must be a pin carrying at least one
    # sha256 hash. The shared parser rejects unpinned directives, orphaned
    # hashes, interrupted continuations, and pins without hashes.
    pinned = _hash_locked_requirements(requirements)
    assert pinned
    assert {name for name, _ in _requirement_entries(requirements)} == pinned


RELEASE_LANE_DISTRIBUTIONS = {"yaml": "pyyaml"}
# Python 3.10 fallback for the stdlib tomllib; the release lane pins 3.13.5.
# Both branches of the try/except are walked statically, so tomllib must be
# optional even though it is stdlib on 3.11+.
RELEASE_LANE_OPTIONAL_IMPORTS = {"tomli", "tomllib"}


def _release_lane_test_files() -> set[Path]:
    text = PREPARE.read_text(encoding="utf-8")
    commands = re.findall(r"python3 -m pytest ([^\n]+) --no-header -q", text)
    assert len(commands) == 2, commands
    file_sets = [frozenset(command.split()) for command in commands]
    assert file_sets[0] == file_sets[1]
    # pytest auto-loads conftest.py from the test directory even though the
    # lane command does not list it, so a third-party import there must also be
    # hash-locked.
    return {REPO_ROOT / token for token in file_sets[0]} | {CONFTEST}


def _top_level_imports(path: Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf-8"))
    imports: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imports.update(alias.name.split(".")[0] for alias in node.names)
        elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
            imports.add(node.module.split(".")[0])
    return imports


def _logical_requirement_lines(requirements: str) -> list[list[str]]:
    """Group physical requirement lines into pip logical lines.

    A physical line ending in a backslash continues onto the next line. The
    group ends at the first line without a trailing backslash (or at EOF), so
    an indented ``--hash`` line that follows a pin without a backslash stays a
    separate group and cannot be credited to that pin.
    """
    groups: list[list[str]] = []
    current: list[str] = []
    for raw in requirements.splitlines():
        if current:
            current.append(raw)
        else:
            current = [raw]
        if raw.rstrip().endswith("\\"):
            continue
        groups.append(current)
        current = []
    if current:
        groups.append(current)
    return groups


_COMMENT_RE = re.compile(r"(^|\s+)#.*$")
_SHA256_HASH_RE = re.compile(r"--hash=sha256:[0-9a-fA-F]{64}")
# Valid 64-hex digest fixtures for the requirements-parser tests.
_HASH_A = "a" * 64
_HASH_B = "b" * 64


def _logical_requirement_tokens(group: list[str]) -> list[str]:
    """Return one logical line's tokens.

    Pip joins physical continuations before stripping comments, so a backslash
    that appears after a ``#`` cannot expose a hash to the pin.
    """
    joined = " ".join(line.strip().rstrip("\\").strip() for line in group)
    line = _COMMENT_RE.sub("", joined).strip()
    return line.split() if line else []


def _requirement_entries(requirements: str) -> list[tuple[str, int]]:
    """Parse requirement pins and their sha256 hash counts.

    Every logical line must be a ``name==version`` pin; pip directives such as
    ``-r``/``-e``, unpinned names, and orphaned ``--hash`` lines are rejected
    because ``--require-hashes`` would reject them too.
    """
    entries: list[tuple[str, int]] = []
    for group in _logical_requirement_lines(requirements):
        tokens = _logical_requirement_tokens(group)
        if not tokens:
            continue
        requirement = tokens[0]
        assert "==" in requirement, f"unpinned or directive requirement: {requirement}"
        hashes = 0
        for token in tokens[1:]:
            if token.startswith("--hash=sha256:"):
                assert _SHA256_HASH_RE.fullmatch(
                    token
                ), f"malformed sha256 hash: {token}"
                hashes += 1
        entries.append((requirement.split("==", 1)[0].strip().lower(), hashes))
    return entries


def _hash_locked_requirements(requirements: str) -> set[str]:
    """Return pinned distributions; every pin must carry a sha256 hash."""
    locked: set[str] = set()
    for name, hashes in _requirement_entries(requirements):
        assert hashes >= 1, f"pin without any --hash: {name}"
        locked.add(name)
    return locked


def _unlocked_release_lane_imports(stdlib_modules: set[str]) -> list[str]:
    """Return third-party lane imports with no hash-locked requirement."""
    pinned = _hash_locked_requirements(RELEASE_REQUIREMENTS.read_text(encoding="utf-8"))
    third_party: set[str] = set()
    for path in _release_lane_test_files():
        third_party |= _top_level_imports(path) - stdlib_modules
    return sorted(
        RELEASE_LANE_DISTRIBUTIONS.get(module, module)
        for module in third_party - RELEASE_LANE_OPTIONAL_IMPORTS
        if RELEASE_LANE_DISTRIBUTIONS.get(module, module) not in pinned
    )


def test_release_lane_scan_covers_auto_loaded_conftest() -> None:
    # pytest auto-loads conftest.py; the scan must not silently drop it.
    assert CONFTEST in _release_lane_test_files()


def test_release_lane_test_imports_are_hash_locked() -> None:
    missing = _unlocked_release_lane_imports(set(sys.stdlib_module_names))
    assert missing == [], (
        "release-lane test imports are not hash-locked in "
        f"scripts/release/requirements.txt: {missing}"
    )


def test_release_lane_import_coverage_handles_python310_tomllib_fallback() -> None:
    # Python 3.10 does not expose tomllib in sys.stdlib_module_names; the
    # release-lane tests import tomllib and fall back to tomli there.
    python310_stdlib = set(sys.stdlib_module_names) - {"tomllib"}
    assert _unlocked_release_lane_imports(python310_stdlib) == []


def test_release_lane_import_coverage_requires_a_hash() -> None:
    assert _hash_locked_requirements(
        f"pytest==9.2.0 \\\n    --hash=sha256:{_HASH_A}\n"
    ) == {"pytest"}

    # A pin without a hash is rejected, not silently omitted.
    with pytest.raises(AssertionError, match="pin without any --hash"):
        _hash_locked_requirements("pyyaml==6.0.3\n")

    # A malformed digest is not a hash, even when it has the right prefix.
    with pytest.raises(AssertionError, match="malformed sha256 hash"):
        _hash_locked_requirements(
            "pytest==9.2.0 \\\n    --hash=sha256:abc\n"
        )

    # An indented --hash line is only part of the preceding pin when that pin
    # ends with a backslash; pip rejects the orphaned hash.
    with pytest.raises(AssertionError, match="unpinned or directive requirement"):
        _hash_locked_requirements(
            f"pyyaml==6.0.3\n    --hash=sha256:{_HASH_A}\n"
        )

    # The same applies to a hash stranded after an already-hashed pin.
    with pytest.raises(AssertionError, match="unpinned or directive requirement"):
        _hash_locked_requirements(
            f"pytest==9.2.0 \\\n    --hash=sha256:{_HASH_A}\n"
            f"    --hash=sha256:{_HASH_B}\n"
        )

    # A blank or comment line breaks the continuation, leaving the hash
    # orphaned.
    with pytest.raises(AssertionError, match="unpinned or directive requirement"):
        _hash_locked_requirements(
            f"pyyaml==6.0.3 \\\n\n    --hash=sha256:{_HASH_A}\n"
        )
    with pytest.raises(AssertionError, match="unpinned or directive requirement"):
        _hash_locked_requirements(
            f"pyyaml==6.0.3 \\\n# interrupted\n    --hash=sha256:{_HASH_A}\n"
        )

    # An inline comment cannot contribute a hash.
    with pytest.raises(AssertionError, match="pin without any --hash"):
        _hash_locked_requirements(
            f"pytest==9.2.0 # --hash=sha256:{_HASH_A}\n"
        )

    # A backslash inside a comment still comments out the following hash:
    # pip joins continuations before stripping comments.
    with pytest.raises(AssertionError, match="pin without any --hash"):
        _hash_locked_requirements(
            f"pytest==9.2.0 # note \\\n    --hash=sha256:{_HASH_A}\n"
        )

    # Dependency directives are rejected, never silently skipped.
    with pytest.raises(AssertionError, match="unpinned or directive requirement"):
        _hash_locked_requirements("-e git+https://example.invalid/pkg.git#egg=pkg\n")


def test_release_lane_import_coverage_rejects_unhashed_duplicate_pin() -> None:
    # A hashed pin must not mask a later, unhashed pin for the same package.
    with pytest.raises(AssertionError, match="pin without any --hash"):
        _hash_locked_requirements(
            f"pytest==9.2.0 \\\n    --hash=sha256:{_HASH_A}\npytest==9.1.0\n"
        )


def test_required_release_workflows_pin_python_runtime() -> None:
    for workflow in (PREPARE, PUBLISH, RELEASE_STATE_CI, WEEKLY):
        text = workflow.read_text(encoding="utf-8")
        assert (
            len(re.findall(r"actions/setup-python@[0-9a-f]{40} # v[0-9]", text))
            >= 1
        )
        assert text.count('python-version: "3.13.5"') == text.count(
            "actions/setup-python@"
        )


def test_release_workflows_pin_a_runner_image_supporting_the_pinned_python() -> None:
    """The dated Python pin requires a runner image that publishes it.

    ``actions/setup-python`` has no 3.13.5 build for ``ubuntu-26.04``, which
    ``ubuntu-latest`` now resolves to, so these release gates must pin the
    Ubuntu 24.04 image to keep the exact interpreter available.
    """
    for workflow in (PREPARE, PUBLISH, RELEASE_STATE_CI, WEEKLY):
        text = workflow.read_text(encoding="utf-8")
        assert "runs-on: ubuntu-24.04" in text
        assert "runs-on: ubuntu-latest" not in text


def test_prepare_dry_run_executes_complete_ephemeral_release() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    # App credential steps and the branch/PR write step are suppressed.
    assert text.count("if: ${{ !inputs.dry_run }}") == 4
    assert "token: ${{ steps.app-token.outputs.token || github.token }}" in text
    for required in (
        "scripts/release/workspace_locks.py sync",
        "sync-issue-template-versions.py",
        "--local-only",
        "release_state.py generate",
        "release_state.py verify",
        "Test release tooling after preparation",
        "cargo publish --dry-run --locked --allow-dirty",
        "Stage and show complete prepared diff",
        "git --no-pager diff --cached --binary",
    ):
        assert required in text
    assert text.index("release_branch.py resolve") < text.index("Prepare release files")
    assert text.index("release_state.py generate") < text.index(
        "cargo publish --dry-run --locked --allow-dirty"
    )


def test_prepare_verifies_candidate_against_trusted_base_before_push() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    assert "scripts/release/release_state.py verify-candidate" in text
    assert "trusted-release-base" in text
    assert text.index("verify-candidate") < text.index("release_branch.py push")


def test_prepare_rerun_recovers_branch_and_pull_request() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    assert "Resolve release branch recovery" in text
    assert "steps.recovery.outputs.exists != 'true'" in text
    assert "steps.recovery.outputs.release_date" in text
    assert "steps.recovery.outputs.replace_sha" in text
    assert "steps.recovery.outputs.branch_sha" in text
    assert "git reset --soft" in text
    assert "release_branch.py verify-default" in text
    assert "release_branch.py push" in text
    assert '--expected-base-sha "${BASE_SHA}"' in text
    assert '--expected-branch-sha "${expected_branch_sha}"' in text
    assert text.index("release_branch.py verify-default") < text.rindex(
        'git commit -m "Prepare v${VERSION} release"'
    )
    assert text.index('git commit -m "Prepare v${VERSION} release"') < text.index(
        "release_branch.py push"
    )
    assert 'git push origin "HEAD:refs/heads/${BRANCH}"' not in text
    assert "release_branch.py ensure-pr" in text


def test_release_branch_state_check_has_no_path_filter_escape() -> None:
    text = RELEASE_STATE_CI.read_text(encoding="utf-8")
    trigger = text.split("permissions:", maxsplit=1)[0]

    assert "pull_request_target:" in trigger
    assert "merge_group:" in trigger
    assert "types: [checks_requested]" in trigger
    assert "\n  pull_request:\n" not in trigger
    assert "paths:" not in trigger
    assert "paths-ignore:" not in trigger
    assert "Checkout trusted base verifier" in text
    assert "verifier/scripts/release/release_state_ci.py" in text
    assert "github.event.pull_request.head.ref" in text
    assert "github.event.pull_request.head.sha" in text
    assert "github.event.pull_request.base.sha" in text
    assert "github.event.merge_group.head_sha" in text
    assert "github.event.merge_group.base_sha" in text
    assert (
        "repository: ${{ github.event.pull_request.head.repo.full_name || "
        "github.repository }}" in text
    )
    assert "repository: ${{ github.repository }}" in text
    assert "name: Verify prepared release state" in text
    assert text.count("steps.gate.outputs.reconstruction_required == 'true'") == 2
    assert "verifier/scripts/release/release_state.py" in text
    assert "verify-candidate" in text
    assert "verify-prospective" in text
    assert '--candidate-root "${GITHUB_WORKSPACE}/candidate"' in text
    assert '--trusted-base-root "${GITHUB_WORKSPACE}/verifier"' in text
    assert (
        "ref: ${{ github.event.pull_request.head.sha || "
        "github.event.merge_group.head_sha || inputs.head_sha }}" in text
    )
    assert "candidate/scripts/" not in text


def test_publishing_guidance_uses_supported_strict_ruleset_policy() -> None:
    text = PUBLISHING_SKILL.read_text(encoding="utf-8")

    assert ".github/rulesets/main-protection.json" in text
    assert "merge queue" in text
    assert "release PR must merge alone" in text
    assert "bound to the GitHub Actions integration" in text
    assert "main_ruleset.py check --repo wallstop/fortress-rollback" in text
    assert "merge queue (preferred)" not in text


def test_issue_template_sync_is_manual_repair_only() -> None:
    text = SYNC_ISSUE_TEMPLATE.read_text(encoding="utf-8")
    trigger_block = text.split("permissions:", maxsplit=1)[0]

    assert "workflow_dispatch:" in trigger_block
    assert "release:" not in trigger_block


def test_publish_workflow_packages_and_verifies_release_artifact() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "cargo package --locked" in text
    assert "sha256sum" in text
    assert "actions/upload-artifact@" in text
    assert "gh release create" in text
    assert (
        'package_path="${GITHUB_WORKSPACE}/candidate/target/package/'
        '${CRATE_NAME}-${CARGO_VERSION}.crate"'
    ) in text
    assert "${{ steps.package.outputs.path }}.sha256" in text
    assert text.index("trusted/scripts/release/workspace_locks.py") < text.index(
        "cargo package --locked"
    )


def test_publish_workflow_is_safe_to_retry_after_crates_io_publish() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "scripts/release/publish_state.py" in text
    assert "--checksum \"${LOCAL_CHECKSUM}\"" in text
    assert "CARGO_REGISTRY_TOKEN: ${{ secrets.CRATES_IO_TOKEN }}" in text
    changelog_workflow = (
        REPO_ROOT / ".github" / "workflows" / "ci-changelog.yml"
    ).read_text(encoding="utf-8")
    assert "startsWith(github.head_ref, 'release/v')" in changelog_workflow
    assert "steps.skip-check.outputs.skip != 'true'" in changelog_workflow
    assert "rust-lang/crates-io-auth-action@" not in text
    assert text.index("Create immutable release checkpoint") < text.index(
        "scripts/release/publish_state.py"
    )
    assert "trusted/scripts/release/release_checkpoint.py" in text
    assert '--state-file "${RUNNER_TEMP}/release-checkpoint.json"' in text
    assert "--candidate \"${GITHUB_WORKSPACE}/candidate\"" in text


def test_release_state_is_generated_in_pr_and_verified_before_package() -> None:
    prepare = PREPARE.read_text(encoding="utf-8")
    publish = PUBLISH.read_text(encoding="utf-8")

    assert "scripts/release/release_state.py generate" in prepare
    assert "--previous-version \"${CURRENT_VERSION}\"" in prepare
    assert "--target-version \"${PREPARED_VERSION}\"" in prepare
    assert "--date \"${RELEASE_DATE}\"" in prepare
    assert "scripts/release/release_state.py verify" in prepare
    assert "trusted/scripts/release/release_state.py" in publish
    assert '--repo-root "${GITHUB_WORKSPACE}/candidate" verify' in publish
    assert text_order(publish, "Verify immutable reviewed release state", "cargo package --locked")
    with CARGO_MANIFEST.open("rb") as manifest_file:
        package = tomllib.load(manifest_file)["package"]
    assert all("release-state.json" not in pattern for pattern in package["include"])


def text_order(text: str, first: str, second: str) -> bool:
    """Return whether both workflow commands occur in the required order."""
    return text.index(first) < text.index(second)


def test_publish_never_mutates_default_branch_after_publication() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "git commit" not in text
    assert 'git push origin "HEAD:' not in text
    assert "--stamp-release-date" not in text
    assert "sync-issue-template-versions.py" not in text


def test_target_tag_is_checked_before_irreversible_publish() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "Resolve trusted candidate source" in text
    assert "Create immutable release checkpoint" in text
    assert text_order(text, "Resolve trusted candidate source", "Verify immutable reviewed release state")
    assert text_order(text, "Verify immutable reviewed release state", "cargo package --locked")
    assert text_order(text, "cargo package --locked", "Create immutable release checkpoint")
    assert text_order(text, "Create immutable release checkpoint", "publish_state.py")


def test_retry_uses_tagged_source_after_default_branch_advances() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "release_checkpoint.py" in text
    assert "--trusted-sha \"$TRUSTED_DISPATCH_SHA\"" in text
    assert text_order(text, "Resolve trusted candidate source", "Verify immutable reviewed release state")
    assert text_order(text, "Verify immutable reviewed release state", "cargo package --locked")


def test_partial_failure_retry_reuses_pre_publish_checkpoint() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert text_order(text, "cargo package --locked", "Create immutable release checkpoint")
    assert text_order(text, "Create immutable release checkpoint", "publish_state.py")
    assert "resolve" in text
    assert "create" in text


def test_publish_separates_trusted_helpers_from_candidate_source() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "Checkout trusted dispatch helpers" in text
    assert "ref: ${{ github.sha }}" in text
    assert "path: trusted" in text
    assert "persist-credentials: false" in text
    assert "TRUSTED_DISPATCH_SHA: ${{ github.sha }}" in text
    assert "Require the exact expected source revision" in text
    assert "steps.checkpoint.outputs.candidate_sha" in text
    assert "--candidate \"${GITHUB_WORKSPACE}/candidate\"" in text
    assert "python3 trusted/scripts/release/release_state.py" in text
    assert "python3 trusted/scripts/release/workspace_locks.py" in text
    assert "python3 ../trusted/scripts/release/publish_state.py" in text
    assert "python3 candidate/scripts/release" not in text


def test_publish_revalidates_exact_checkpoint_at_irreversible_boundaries() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert text.count("release_checkpoint.py") == 4
    pre_publish = "Revalidate checkpoint immediately before crates.io"
    pre_release = "Revalidate checkpoint immediately before GitHub Release"
    assert text_order(text, pre_publish, "Publish or reconcile crates.io state")
    assert text_order(text, pre_release, "Create or update GitHub Release")
    assert "verify\n\n      - name: Publish or reconcile crates.io state" in text
    assert "verify\n\n      - name: Attest packaged crate provenance" in text


def test_publish_is_explicitly_bound_to_crates_io() -> None:
    manifest = CARGO_MANIFEST.read_text(encoding="utf-8")
    helper = (REPO_ROOT / "scripts" / "release" / "publish_state.py").read_text(
        encoding="utf-8"
    )

    assert 'publish = ["crates-io"]' in manifest
    assert '["cargo", "publish", "--locked", "--registry", "crates-io"]' in helper


def test_publish_workflow_updates_existing_github_release() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert 'releases/tags/${TAG}' in text
    assert "gh release upload" in text
    assert "--clobber" in text
    assert "gh release edit" in text


def test_publish_workflow_release_commands_are_repository_explicit() -> None:
    text = PUBLISH.read_text(encoding="utf-8")
    release_step = text.split(
        "- name: Create or update GitHub Release", maxsplit=1
    )[1]
    logical_lines = release_step.replace("\\\n", " ").splitlines()
    release_commands = [
        line.strip() for line in logical_lines if line.strip().startswith("gh release ")
    ]

    assert len(release_commands) == 3
    assert {command.split()[2] for command in release_commands} == {
        "create",
        "edit",
        "upload",
    }
    assert all('--repo "${GITHUB_REPOSITORY}"' in command for command in release_commands)


def test_version_sync_preserves_check_name_and_runs_full_lock_checker() -> None:
    text = VERSION_SYNC.read_text(encoding="utf-8")

    assert "name: Version Sync Check" in text
    assert '"**/Cargo.lock"' in text
    assert '"scripts/release/**"' in text
    assert "scripts/release/workspace_locks.py check" in text
    assert "--no-deps" not in text

    # The lock checker runs cargo, so the job installs stable Rust from a
    # full-SHA action pin first. Check that shape, not one SHA: Dependabot
    # bumps the pin in every workflow but cannot edit a literal here.
    (steps,) = [
        job["steps"]
        for job in _load_workflow(text)["jobs"].values()
        if any(
            "workspace_locks.py check" in str(step.get("run", ""))
            for step in job.get("steps", [])
        )
    ]
    lock_check = next(
        index
        for index, step in enumerate(steps)
        if "workspace_locks.py check" in str(step.get("run", ""))
    )
    toolchain = [
        index
        for index, step in enumerate(steps)
        if str(step.get("uses", "")).startswith("dtolnay/rust-toolchain@")
    ]
    assert len(toolchain) == 1, "the job installs Rust exactly once"
    assert toolchain[0] < lock_check, "Rust is installed before the lock check"
    install = steps[toolchain[0]]
    assert re.fullmatch(r"dtolnay/rust-toolchain@[0-9a-f]{40}", install["uses"])
    assert install.get("with", {}).get("toolchain") == "stable"


def test_loom_ci_enforces_locked_release_test() -> None:
    text = VERIFICATION.read_text(encoding="utf-8")

    assert "run: cargo test --release --locked" in text


def test_godot_ci_retains_locked_clippy_gate() -> None:
    text = RUST_CI.read_text(encoding="utf-8")

    assert (
        "cargo +nightly-2026-08-26 clippy --manifest-path "
        "tests/godot-emscripten/Cargo.toml --locked --all-targets "
        "--all-features -- -D warnings"
    ) in text


def test_release_changes_trigger_existing_script_test_lane() -> None:
    text = DOCS_CI.read_text(encoding="utf-8")

    assert text.count('"scripts/release/**"') == 2
    assert text.count('".github/actions/install-pinned-release/**"') == 2
    for workflow in (
        "release-prepare.yml",
        "ci-release-state.yml",
        "publish.yml",
        "ci-version-sync.yml",
        "ci-verification.yml",
    ):
        assert text.count(f'".github/workflows/{workflow}"') == 2


def test_publishing_skill_matches_reviewed_workflow_contract() -> None:
    skill = PUBLISHING_SKILL.read_text(encoding="utf-8")

    assert "Release - Prepare PR" in skill
    assert "Release - Publish Crate" in skill
    assert "green CI" in skill
    assert "sole manual publication entrypoint" in skill
    assert "workspace_locks.py check" in skill


WEEKLY = REPO_ROOT / ".github" / "workflows" / "release-weekly.yml"
RELEASE_TAGS_RULESET = REPO_ROOT / ".github" / "rulesets" / "release-tags.json"


def test_weekly_conductor_is_scheduled_and_serialized() -> None:
    text = WEEKLY.read_text(encoding="utf-8")

    assert 'cron: "17 9 * * 0"' in text
    assert "workflow_dispatch:" in text
    assert "group: release-pipeline" in text
    assert "cancel-in-progress: false" in text
    assert "uses: ./.github/workflows/release-prepare.yml" in text
    assert "weekly_release.py decide" in text
    assert "weekly_delivery.py wait" in text
    assert "weekly_delivery.py merge" in text
    assert "weekly_delivery.py dispatch" in text
    assert "RELEASE_AUTOMATION_MODE" not in text
    assert "dry_run" not in text
    assert "inputs.mode" not in text
    assert "create-github-app-token" in text
    assert "Select release App credentials" in text
    assert "steps.app-credentials.outputs.app_id" in text
    assert "app_login:" in text
    assert "needs.decide.outputs.app_login" in text
    assert "steps.automation.outputs.enabled == 'true'" in text
    assert "steps.app-token.outputs.token || github.token" in text
    assert "trigger-checks" not in text
    assert "environment: release" not in text
    assert "pull_request_target" not in text
    assert "push:" not in text


PREPARE_CALL_PATH = "./.github/workflows/release-prepare.yml"
PREPARE_WRITE_SCOPES = {"contents": "write", "pull-requests": "write"}


class _UniqueKeyLoader(yaml.SafeLoader):
    """SafeLoader that rejects duplicate mapping keys instead of keeping the last."""


def _construct_unique_mapping(
    loader: yaml.SafeLoader, node: yaml.MappingNode, deep: bool = False
) -> dict:
    loader.flatten_mapping(node)
    mapping: dict = {}
    for key_node, value_node in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in mapping:
            raise yaml.constructor.ConstructorError(
                "while constructing a mapping",
                node.start_mark,
                f"found duplicate key {key!r}",
                key_node.start_mark,
            )
        mapping[key] = loader.construct_object(value_node, deep=deep)
    return mapping


_UniqueKeyLoader.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _construct_unique_mapping
)


def _load_workflow(text: str) -> dict:
    # SafeLoader subclass: only safe tags, plus duplicate-key rejection.
    workflow = yaml.load(text, Loader=_UniqueKeyLoader)  # noqa: S506
    assert isinstance(workflow, dict)
    return workflow


RELEASE_AUTOMATION_DOC = REPO_ROOT / "docs" / "release-automation.md"
CONTRIBUTING = REPO_ROOT / "docs" / "contributing.md"
RELEASE_CONTROLS_HEADING = "## Controls and kill switches"


def _release_automation_table_controls(text: str) -> tuple[set[str], set[str]]:
    """Return the repository variables and dispatch inputs named by the table."""
    assert RELEASE_CONTROLS_HEADING in text, (
        "release-automation docs lost the controls section"
    )
    section = text.split(RELEASE_CONTROLS_HEADING, 1)[1].split("\n## ", 1)[0]
    variables: set[str] = set()
    inputs: set[str] = set()
    for line in section.splitlines():
        if not line.startswith("|"):
            continue
        first_cell = line.strip().strip("|").split("|", 1)[0].strip()
        variables.update(re.findall(r"`(RELEASE_AUTOMATION_[A-Z0-9_]+)`", first_cell))
        dispatch_input = re.fullmatch(r"`workflow_dispatch` `([a-z0-9_]+)`", first_cell)
        if dispatch_input is not None:
            inputs.add(dispatch_input.group(1))
    return variables, inputs


def _weekly_conductor_controls() -> tuple[set[str], set[str]]:
    """Return the repository variables and dispatch inputs the conductor reads."""
    text = WEEKLY.read_text(encoding="utf-8")
    workflow = _load_workflow(text)
    triggers = workflow.get("on", workflow.get(True))
    assert isinstance(triggers, dict), "release-weekly.yml has no trigger mapping"
    dispatch = triggers.get("workflow_dispatch")
    assert isinstance(dispatch, dict), (
        "release-weekly.yml has no workflow_dispatch trigger"
    )
    inputs = dispatch.get("inputs")
    assert isinstance(inputs, dict), "release-weekly.yml has no dispatch inputs"
    variables = set(re.findall(r"\bvars\.(RELEASE_AUTOMATION_[A-Z0-9_]+)", text))
    return variables, set(inputs)


def test_release_automation_docs_match_the_weekly_conductor_controls() -> None:
    implemented = _weekly_conductor_controls()

    assert implemented == ({"RELEASE_AUTOMATION_ENABLED"}, {"bump"}), implemented
    for path in (RELEASE_AUTOMATION_DOC,):
        documented = _release_automation_table_controls(
            path.read_text(encoding="utf-8")
        )
        assert documented == implemented, (
            f"{path} documents {documented}, code has {implemented}"
        )


def test_release_automation_prose_does_not_advertise_unimplemented_controls() -> None:
    stale_markers = (
        "RELEASE_AUTOMATION_MODE",
        "`workflow_dispatch` `mode`",
        "`workflow_dispatch` `dry_run`",
        "`full` mode",
        "Scheduled mode",
        "`shadow`",
    )

    for path in (
        RELEASE_AUTOMATION_DOC,
        CONTRIBUTING,
        PUBLISHING_SKILL,
    ):
        text = path.read_text(encoding="utf-8")
        for marker in stale_markers:
            assert marker not in text, (
                f"{path} still advertises unimplemented control {marker}"
            )


def _prepare_permission_violations(weekly_text: str, prepare_text: str) -> list[str]:
    """Return every violation of the weekly -> reusable prepare permission contract.

    A called workflow can only keep or reduce the caller's GITHUB_TOKEN scope.
    The release branch push and PR creation need both write scopes granted on
    the calling job; the called job's request cannot elevate. Both mappings are
    read structurally so an adjacent job cannot satisfy the caller assertion.
    """
    weekly = _load_workflow(weekly_text)
    prepare = _load_workflow(prepare_text)
    weekly_jobs = weekly.get("jobs")
    prepare_jobs = prepare.get("jobs")
    caller_job = weekly_jobs.get("prepare") if isinstance(weekly_jobs, dict) else None
    called_job = prepare_jobs.get("prepare") if isinstance(prepare_jobs, dict) else None

    violations: list[str] = []
    if not isinstance(caller_job, dict):
        violations.append("release-weekly.yml has no jobs.prepare mapping")
        caller_job = {}
    if not isinstance(called_job, dict):
        violations.append("release-prepare.yml has no jobs.prepare mapping")
        called_job = {}

    if caller_job.get("uses") != PREPARE_CALL_PATH:
        violations.append(
            f"caller jobs.prepare.uses is {caller_job.get('uses')!r}, "
            f"expected {PREPARE_CALL_PATH!r}"
        )
    caller = caller_job.get("permissions")
    called = called_job.get("permissions")
    if caller != PREPARE_WRITE_SCOPES:
        violations.append(
            f"caller jobs.prepare.permissions is {caller!r}, "
            f"expected {PREPARE_WRITE_SCOPES!r}"
        )
    if called != PREPARE_WRITE_SCOPES:
        violations.append(
            f"called jobs.prepare.permissions is {called!r}, "
            f"expected {PREPARE_WRITE_SCOPES!r}"
        )
    if (
        isinstance(caller, dict)
        and isinstance(called, dict)
        and not called.items() <= caller.items()
    ):
        violations.append(
            f"called jobs.prepare.permissions {called!r} is not a subset of "
            f"the caller grant {caller!r}"
        )
    if prepare.get("permissions") != {"contents": "read"}:
        violations.append(
            "release-prepare.yml workflow-level permissions is "
            f"{prepare.get('permissions')!r}, expected {{'contents': 'read'}}"
        )
    return violations


def test_weekly_prepare_caller_grants_reusable_workflow_write_scope() -> None:
    violations = _prepare_permission_violations(
        WEEKLY.read_text(encoding="utf-8"),
        PREPARE.read_text(encoding="utf-8"),
    )

    assert violations == []


def test_weekly_prepare_permission_contract_rejects_adjacent_decoy_job() -> None:
    weekly = _load_workflow(WEEKLY.read_text(encoding="utf-8"))
    jobs = weekly["jobs"]
    decoy_permissions = jobs["prepare"].pop("permissions")
    reordered: dict[str, object] = {}
    for name, job in jobs.items():
        reordered[name] = job
        if name == "prepare":
            reordered["decoy"] = {
                "runs-on": "ubuntu-24.04",
                "permissions": decoy_permissions,
                "steps": [{"run": "true"}],
            }
    weekly["jobs"] = reordered

    violations = _prepare_permission_violations(
        yaml.safe_dump(weekly, sort_keys=False),
        PREPARE.read_text(encoding="utf-8"),
    )

    assert (
        f"caller jobs.prepare.permissions is None, "
        f"expected {PREPARE_WRITE_SCOPES!r}"
    ) in violations, violations


def test_weekly_prepare_permission_contract_rejects_called_scope_drift() -> None:
    prepare = _load_workflow(PREPARE.read_text(encoding="utf-8"))
    prepare["jobs"]["prepare"]["permissions"]["issues"] = "write"
    drifted = {**PREPARE_WRITE_SCOPES, "issues": "write"}

    violations = _prepare_permission_violations(
        WEEKLY.read_text(encoding="utf-8"),
        yaml.safe_dump(prepare, sort_keys=False),
    )

    assert (
        f"called jobs.prepare.permissions is {drifted!r}, "
        f"expected {PREPARE_WRITE_SCOPES!r}"
    ) in violations, violations


def test_weekly_prepare_permission_contract_rejects_called_block_removal() -> None:
    prepare = _load_workflow(PREPARE.read_text(encoding="utf-8"))
    del prepare["jobs"]["prepare"]["permissions"]

    violations = _prepare_permission_violations(
        WEEKLY.read_text(encoding="utf-8"),
        yaml.safe_dump(prepare, sort_keys=False),
    )

    assert (
        f"called jobs.prepare.permissions is None, "
        f"expected {PREPARE_WRITE_SCOPES!r}"
    ) in violations, violations


def test_weekly_prepare_permission_contract_rejects_duplicate_permissions_key() -> None:
    text = WEEKLY.read_text(encoding="utf-8")
    prepare_start = text.index("  prepare:\n")
    trigger_start = text.index("\n  wait:", prepare_start)
    segment = text[prepare_start:trigger_start]
    block = (
        "    permissions:\n"
        "      contents: write\n"
        "      pull-requests: write\n"
    )
    assert segment.count(block) == 1
    mutated = (
        text[:prepare_start]
        + segment.replace(block, block + "    permissions:\n      contents: read\n", 1)
        + text[trigger_start:]
    )

    with pytest.raises(yaml.constructor.ConstructorError, match="duplicate key"):
        _prepare_permission_violations(mutated, PREPARE.read_text(encoding="utf-8"))


def test_weekly_prepare_permission_contract_reports_missing_called_job() -> None:
    prepare = _load_workflow(PREPARE.read_text(encoding="utf-8"))
    del prepare["jobs"]["prepare"]

    violations = _prepare_permission_violations(
        WEEKLY.read_text(encoding="utf-8"),
        yaml.safe_dump(prepare, sort_keys=False),
    )

    assert "release-prepare.yml has no jobs.prepare mapping" in violations, violations
    assert (
        f"called jobs.prepare.permissions is None, "
        f"expected {PREPARE_WRITE_SCOPES!r}"
    ) in violations, violations


def test_weekly_prepare_permission_contract_rejects_caller_subset_drift() -> None:
    weekly = _load_workflow(WEEKLY.read_text(encoding="utf-8"))
    del weekly["jobs"]["prepare"]["permissions"]["contents"]
    caller_grant = {"pull-requests": "write"}

    violations = _prepare_permission_violations(
        yaml.safe_dump(weekly, sort_keys=False),
        PREPARE.read_text(encoding="utf-8"),
    )

    assert (
        f"caller jobs.prepare.permissions is {caller_grant!r}, "
        f"expected {PREPARE_WRITE_SCOPES!r}"
    ) in violations, violations
    assert (
        f"called jobs.prepare.permissions {PREPARE_WRITE_SCOPES!r} is not a subset of "
        f"the caller grant {caller_grant!r}"
    ) in violations, violations


def test_weekly_conductor_enqueues_the_release_pr_with_the_release_app() -> None:
    """GITHUB_TOKEN can create a merge-queue entry but starts no merge_group
    CI, so v0.14.0's entry sat unvalidated until a person enqueued it again.
    Only the enqueue uses a freshly minted App token; reads keep GITHUB_TOKEN."""
    steps = _load_workflow(WEEKLY.read_text(encoding="utf-8"))["jobs"]["merge"][
        "steps"
    ]
    names = [step.get("name") for step in steps]
    credentials = steps[names.index("Select release App credentials")]
    token = steps[names.index("Generate release App token")]
    merge = steps[names.index("Merge through the queue")]
    assert names.index("Generate release App token") < names.index(
        "Merge through the queue"
    )

    run = credentials["run"]
    assert run.index("AUTO_COMMIT_APP_ID") < run.index("RELEASE_APP_ID")
    assert "exit 1" in run, "a missing App fails the merge instead of stalling it"
    assert str(token["uses"]).startswith(
        "actions/create-github-app-token@acaece7d8da19e4b5d04e168913c70a76932682e"
    )
    permissions = {
        key: value for key, value in token["with"].items() if key.startswith("permission-")
    }
    assert permissions == {
        "permission-contents": "write",
        "permission-pull-requests": "write",
    }
    assert token["with"]["repositories"] == "${{ github.event.repository.name }}"
    assert "owner" not in token["with"]
    env = merge["env"]
    assert env["ENQUEUE_GH_TOKEN"] == "${{ steps.app-token.outputs.token }}"  # noqa: S105
    assert env["GH_TOKEN"] == "${{ github.token }}"  # noqa: S105


def test_weekly_conductor_dispatches_publication_after_verified_merge() -> None:
    text = WEEKLY.read_text(encoding="utf-8")

    assert "--workflow publish.yml" in text
    assert "--source \"${SOURCE}\"" in text
    assert "--version \"${VERSION}\"" in text
    assert "trigger-checks" not in text
    assert "actions: read" in text
    assert "checks: read" in text
    assert "statuses: read" in text
    assert "needs.decide.outputs.app_login" in text
    assert "needs.merge.outputs.source_sha" in text
    assert "needs.merge.outputs.version" in text
    assert "needs.merge.result == 'success'" in text
    assert "always()" in text
    assert "GH_TOKEN: ${{ github.token }}" in text


def test_publish_uses_existing_token_and_attestation_without_environment() -> None:
    text = PUBLISH.read_text(encoding="utf-8")

    assert "environment: release" not in text
    assert "id-token: write" in text
    assert "attestations: write" in text
    assert "expected_source_revision" in text
    assert "rust-lang/crates-io-auth-action@" not in text
    assert "attest-build-provenance@" in text
    assert "CARGO_REGISTRY_TOKEN: ${{ secrets.CRATES_IO_TOKEN }}" in text


def test_prepare_workflow_supports_auto_refresh_and_effective_bump() -> None:
    text = PREPARE.read_text(encoding="utf-8")

    assert "workflow_call:" in text
    assert "automated:" in text
    assert "- auto" in text
    assert "- refresh" in text
    assert "--previous-version" in text
    assert 'resolved_bump="$(sed -n' in text
    assert '"bump=${resolved_bump}"' in text
    assert "BUMP: ${{ steps.plan.outputs.bump }}" in text
    assert "pr_number:" in text


def test_release_tags_ruleset_protects_immutable_tags() -> None:
    document = json.loads(RELEASE_TAGS_RULESET.read_text(encoding="utf-8"))

    assert document["target"] == "tag"
    assert document["enforcement"] == "active"
    assert document["conditions"]["ref_name"]["include"] == ["refs/tags/v*"]
    assert {rule["type"] for rule in document["rules"]} >= {
        "deletion",
        "update",
    }
    assert "non_fast_forward" not in {
        rule["type"] for rule in document["rules"]
    }
