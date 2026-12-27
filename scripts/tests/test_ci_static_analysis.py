"""Contract tests for blocking static-analysis workflows."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
from typing import Any

import pytest
import yaml

try:
    import tomllib
except ImportError:  # pragma: no cover - Python < 3.11
    import tomli as tomllib


REPO_ROOT = Path(__file__).resolve().parents[2]
WORKFLOW_DIRECTORY = REPO_ROOT / ".github" / "workflows"
QUALITY_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-quality.yml"
LINT_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-lint.yml"
CODEQL_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-codeql.yml"
CODEQL_LANGUAGE_SELECTOR = REPO_ROOT / "scripts" / "ci" / "codeql-languages.sh"
VERIFICATION_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-verification.yml"
DOCS_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-docs.yml"
SCRIPT_TESTS_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-script-tests.yml"
DEVCONTAINER_DOCKERFILE = REPO_ROOT / ".devcontainer" / "Dockerfile"
DEPENDABOT_CONFIG = REPO_ROOT / ".github" / "dependabot.yml"
RUFF_CONFIG = REPO_ROOT / "ruff.toml"
RUFF_ACTION = "astral-sh/ruff-action"
SHELLCHECK_SHA256 = (
    "8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198"
)
ACTIONLINT_SHA256 = (
    "8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8"
)
CARGO_SHEAR_SHA256 = (
    "21ba04662e0eaa6059ca7e1adf48f3bdf1c6656b613b926f3bda0dc6f5b38f82"
)
# Actions maintained by GitHub use moving major tags; every other third-party
# action must reference a full commit SHA so a moved tag cannot change what CI
# runs. Dependabot rewrites the SHA and keeps the trailing version comment, so
# these checks intentionally validate shape instead of pinning exact commits.
# `Ambiguous-Interactive/.github` hosts this organization's shared reusable
# workflows (for example the OpenAI review). They are first-party, not
# third-party supply-chain surface, and are maintained by the same owners.
FIRST_PARTY_ACTION_PREFIXES = ("actions/", "github/", "Ambiguous-Interactive/")
_FULL_SHA = re.compile(r"[0-9a-f]{40}")
_ACTION_REFERENCE = re.compile(
    r"^\s*(?:-\s*)?uses:\s*(?P<reference>[^\s#]+)"
    r"(?:\s*#\s*(?P<comment>\S.*))?$",
    re.MULTILINE,
)

# A shell or interpreter that runs what curl or wget prints: `curl … | bash`,
# `bash <(curl …)`, `bash -c "$(curl …)"`, `eval "$(curl …)"`, `. <(curl …)`.
_INTERPRETER = r"(?:(?:ba|da|z|k)?sh|python3?|perl|ruby|node|eval|source|\.)"
_DOWNLOADED_SCRIPT = re.compile(
    rf"""\b(?:curl|wget)\b(?:'[^']*'|"[^"]*"|[^;&'"\n])*\|&?\s*
        (?:sudo\s+(?:-\S+\s+)*)?(?:(?:/\S*/)?env\s+)?(?:/\S*/)?{_INTERPRETER}(?=[\s;)"']|$)
      | (?:^|[\s/;&|(]){_INTERPRETER}\s[^;&|\n]*?(?:<\(|\$\(|`)\s*(?:curl|wget)\b""",
    re.VERBOSE | re.MULTILINE,
)


def _downloaded_scripts(text: str) -> list[str]:
    """Return each command in ``text`` that runs a script straight from a download."""
    code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
    code = re.sub(r"\\\n\s*", " ", code)
    code = re.sub(r"\|\s*\n\s*", "| ", code)
    return [match.group(0).strip() for match in _DOWNLOADED_SCRIPT.finditer(code)]


def _assert_sha_pinned(reference: str, action: str) -> None:
    """Require ``action`` to resolve through an immutable 40-hex commit pin."""
    assert reference.startswith(f"{action}@"), reference
    digest = reference.removeprefix(f"{action}@")
    assert _FULL_SHA.fullmatch(digest), f"{action} is not SHA-pinned: {reference}"


def _load_workflow(path: Path) -> dict[str, Any]:
    document = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert isinstance(document, dict)
    return document


def _steps(workflow: dict[str, Any], job_name: str) -> list[dict[str, Any]]:
    steps = workflow["jobs"][job_name]["steps"]
    assert isinstance(steps, list)
    return steps


def _triggers(workflow: dict[str, Any]) -> dict[str, Any]:
    triggers = workflow.get("on", workflow.get(True))
    assert isinstance(triggers, dict)
    return triggers


def _step_by_name(steps: list[dict[str, Any]], name: str) -> dict[str, Any]:
    return next(step for step in steps if step.get("name") == name)


def _codeql_jq_predicate() -> str:
    workflow = _load_workflow(CODEQL_WORKFLOW)
    run = _step_by_name(
        _steps(workflow, "analyze"), "Fail on CodeQL findings"
    )["run"]
    prefix = "jq -s -e '\n"
    suffix = '\n\' "${reports[@]}"'
    assert prefix in run and suffix in run
    return run.split(prefix, 1)[1].split(suffix, 1)[0]


def _select_codeql_languages(
    tmp_path: Path,
    event_name: str | None,
    *,
    as_argument: bool = True,
) -> tuple[subprocess.CompletedProcess[str], dict[str, str]]:
    """Run the real event-to-language selector and return its GITHUB_OUTPUT."""
    tmp_path.mkdir(parents=True, exist_ok=True)
    output = tmp_path / "github-output"
    output.write_text("", encoding="utf-8")
    environment = {
        key: value for key, value in os.environ.items() if key != "GITHUB_EVENT_NAME"
    }
    environment["GITHUB_OUTPUT"] = str(output)
    arguments = ["bash", str(CODEQL_LANGUAGE_SELECTOR)]
    if event_name is not None:
        if as_argument:
            arguments.append(event_name)
        else:
            environment["GITHUB_EVENT_NAME"] = event_name
    result = subprocess.run(
        arguments,
        env=environment,
        check=False,
        capture_output=True,
        text=True,
    )
    values: dict[str, str] = {}
    for line in output.read_text(encoding="utf-8").splitlines():
        key, separator, value = line.partition("=")
        assert separator, line
        values[key] = value
    return result, values


@pytest.mark.parametrize(
    ("job_name", "expected_fragment"),
    [
        ("python-static-analysis", "astral-sh/ruff-action@"),
        ("unused-deps-fast", "cargo shear --locked --deny-warnings"),
    ],
)
def test_quality_analyzers_are_blocking(
    job_name: str,
    expected_fragment: str,
) -> None:
    workflow = _load_workflow(QUALITY_WORKFLOW)
    job = workflow["jobs"][job_name]
    assert job.get("continue-on-error") is not True

    serialized_steps = yaml.safe_dump(job["steps"])
    assert expected_fragment in serialized_steps
    assert "|| true" not in serialized_steps
    assert "or true" not in serialized_steps


def test_every_blocking_static_step_rejects_advisory_bypasses() -> None:
    blocking_jobs = (
        (_load_workflow(LINT_WORKFLOW), "validate-yaml"),
        (_load_workflow(QUALITY_WORKFLOW), "python-static-analysis"),
        (_load_workflow(QUALITY_WORKFLOW), "unused-deps-fast"),
        (_load_workflow(CODEQL_WORKFLOW), "analyze"),
    )
    for workflow, job_name in blocking_jobs:
        job = workflow["jobs"][job_name]
        assert job.get("continue-on-error") is not True
        assert "if" not in job
        for step in _steps(workflow, job_name):
            assert step.get("continue-on-error") is not True
            command = step.get("run", "")
            assert "|| true" not in command
            assert "or true" not in command
            if step.get("name") != "Upload shear report":
                assert "if" not in step


def test_static_workflows_have_read_only_contents_permission() -> None:
    for path in (LINT_WORKFLOW, QUALITY_WORKFLOW):
        workflow = _load_workflow(path)
        assert workflow["permissions"] == {"contents": "read"}


def test_every_workflow_declares_least_privilege_permissions() -> None:
    for path in sorted(WORKFLOW_DIRECTORY.glob("*.yml")):
        workflow = _load_workflow(path)
        assert "permissions" in workflow, path


def test_third_party_actions_use_reviewed_immutable_pins() -> None:
    action_files = [
        *sorted((REPO_ROOT / ".github").rglob("*.yml")),
        *sorted((REPO_ROOT / ".github").rglob("*.yaml")),
    ]
    action_source = "\n".join(
        path.read_text(encoding="utf-8") for path in action_files
    )

    references = [
        (match.group("reference"), match.group("comment"))
        for match in _ACTION_REFERENCE.finditer(action_source)
    ]
    assert references
    for reference, comment in references:
        if reference.startswith(("./", "docker://")):
            continue
        if reference.startswith(FIRST_PARTY_ACTION_PREFIXES):
            continue
        assert _FULL_SHA.fullmatch(reference.rpartition("@")[2]), (
            f"third-party action must be SHA-pinned: {reference}"
        )
        assert comment, f"SHA pin must keep a readable version comment: {reference}"


def test_spellcheck_scopes_pull_requests_to_changed_rust_files() -> None:
    """PRs check changed Rust files; full sweeps stay on push/schedule/queue."""
    workflow = _load_workflow(QUALITY_WORKFLOW)
    steps = _steps(workflow, "spellcheck")
    checkout = _step_by_name(steps, "Checkout code")
    assert checkout["with"]["fetch-depth"] == 2

    collector = _step_by_name(steps, "Collect changed documentation inputs")
    assert collector["if"] == "github.event_name == 'pull_request'"
    collect_run = collector["run"]
    assert "git diff -z --name-only" in collect_run
    assert "mapfile -d ''" in collect_run
    assert "README.md" in collect_run
    assert "changed-rust-files.bin" in collect_run

    run = _step_by_name(steps, "Check spelling in documentation")["run"]
    assert "changed-rust-files.bin" in run
    assert "mapfile -d ''" in run
    assert '"${targets[@]}"' in run
    assert 'SCOPE="${{ steps.changed-rust.outputs.scope }}"' in run


def test_quality_tools_are_immutable_and_version_pinned() -> None:
    workflow = _load_workflow(QUALITY_WORKFLOW)

    ruff = _step_by_name(
        _steps(workflow, "python-static-analysis"), "Check Python scripts"
    )
    _assert_sha_pinned(ruff["uses"], RUFF_ACTION)
    assert ruff["with"]["version"] == "0.16.5"
    assert ruff.get("continue-on-error") is not True

    shear = _step_by_name(
        _steps(workflow, "unused-deps-fast"), "Install cargo-shear"
    )
    shear_install = shear["run"]
    executable_lines = [
        line.strip()
        for line in shear_install.splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]
    executable_install = "\n".join(executable_lines)
    assert executable_lines[0] == "set -euo pipefail"
    assert 'cargo_shear_version="1.13.3"' in shear_install
    assert (
        '"https://github.com/Boshen/cargo-shear/releases/download/'
        'v${cargo_shear_version}/cargo-shear-x86_64-unknown-linux-musl.tar.gz"'
        in executable_install
    )
    assert CARGO_SHEAR_SHA256 in executable_install
    checksum_input = f'echo "{CARGO_SHEAR_SHA256}  $cargo_shear_archive" \\'
    checksum_input_index = executable_lines.index(checksum_input)
    assert executable_lines[checksum_input_index + 1] == "| sha256sum --check"
    ordered_install_markers = [
        "curl --fail --location --retry 3",
        "| sha256sum --check",
        'tar -xzf "$cargo_shear_archive"',
        'sudo install -m 0755 "$RUNNER_TEMP/cargo-shear"',
    ]
    marker_positions = [executable_install.index(marker) for marker in ordered_install_markers]
    assert marker_positions == sorted(marker_positions)
    assert shear.get("continue-on-error") is not True
    command = _step_by_name(
        _steps(workflow, "unused-deps-fast"), "Check for unused dependencies"
    )
    assert command.get("continue-on-error") is not True
    assert "scripts/release/workspace_locks.py list" in command["run"]
    assert 'for workspace_root in "${workspace_roots[@]}"' in command["run"]
    assert '"$workspace_root"' in command["run"]


def test_shellcheck_is_warning_denied_and_blocking() -> None:
    workflow = _load_workflow(LINT_WORKFLOW)
    job = workflow["jobs"]["validate-yaml"]
    assert job.get("continue-on-error") is not True

    steps = _steps(workflow, "validate-yaml")
    install = _step_by_name(steps, "Install ShellCheck")
    assert "shellcheck-v${shellcheck_version}.linux.x86_64.tar.xz" in install["run"]
    assert 'shellcheck_version="0.11.0"' in install["run"]
    assert SHELLCHECK_SHA256 in install["run"]
    assert "sha256sum --check" in install["run"]
    assert install.get("continue-on-error") is not True

    check = _step_by_name(steps, "Check shell scripts")
    assert "git ls-files -z -- '*.sh'" in check["run"]
    assert 'shellcheck --severity=warning "${shell_scripts[@]}"' in check["run"]
    assert check.get("continue-on-error") is not True


def test_actionlint_is_a_fixed_checked_release() -> None:
    steps = _steps(_load_workflow(LINT_WORKFLOW), "validate-yaml")
    install = _step_by_name(steps, "Install actionlint")
    assert 'actionlint_version="1.7.12"' in install["run"]
    assert "curl --fail --location --retry 3" in install["run"]
    assert ACTIONLINT_SHA256 in install["run"]
    assert "sha256sum --check" in install["run"]
    assert install.get("continue-on-error") is not True

    # The devcontainer runs the same release, so local and CI results agree.
    dockerfile = DEVCONTAINER_DOCKERFILE.read_text(encoding="utf-8")
    assert 'ACTIONLINT_VERSION="1.7.12"' in dockerfile
    assert ACTIONLINT_SHA256 in dockerfile


def test_nothing_runs_a_script_straight_from_a_download() -> None:
    tracked = subprocess.run(
        ["git", "ls-files", "-z", "--", ".github", "*.sh", "*Dockerfile*"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split("\0")
    files = [
        REPO_ROOT / name
        for name in tracked
        if name.endswith((".yml", ".yaml", ".sh")) or "Dockerfile" in name
    ]
    assert LINT_WORKFLOW in files
    assert DEVCONTAINER_DOCKERFILE in files
    found = [
        f"{path.relative_to(REPO_ROOT)}: {command}"
        for path in files
        if path.is_file()
        for command in _downloaded_scripts(path.read_text(encoding="utf-8"))
    ]
    assert not found, "Download a fixed release and check its SHA-256:\n" + "\n".join(found)


@pytest.mark.parametrize(
    "command",
    [
        "bash <(curl -s https://example.com/x.bash)",
        "curl -sSf https://example.com/x.sh | sh",
        "curl -sSf 'https://example.com/x.sh?a&b' | sudo -E bash -s -- -y",
        "curl -sSf https://example.com/x.sh \\\n  | bash",
        "curl -sSf https://example.com/x.sh | /usr/bin/env bash",
        "curl -sSf https://example.com/x.sh |\n  /usr/bin/python3 -",
        "wget -qO- https://example.com/x.sh | tee log | bash",
        'bash -c "$(curl -fsSL https://example.com/x.sh)"',
        'eval "$(wget -qO- https://example.com/x.sh)"',
        ". <(curl -s https://example.com/x.sh)",
    ],
)
def test_downloaded_script_scanner_finds_direct_runs(command: str) -> None:
    assert len(_downloaded_scripts(command)) == 1


@pytest.mark.parametrize(
    "command",
    [
        "curl --fail --output x.tar.gz https://example.com/x.tar.gz",
        "curl -sfL https://example.com/x.tar.gz | sudo tar xz -C /usr/local/bin vale",
        "curl -s https://example.com/version | python-config",
        "curl -o x https://example.com/x.sh; bash build.sh",
        'version="$(curl -s https://example.com/version)"',
        "# bash <(curl -s https://example.com/x.bash)",
    ],
)
def test_downloaded_script_scanner_accepts_plain_downloads(command: str) -> None:
    assert _downloaded_scripts(command) == []


def test_script_tests_workflow_runs_ai_backend_regression_suite() -> None:
    triggers = _triggers(_load_workflow(DOCS_WORKFLOW))
    for event in ("push", "pull_request"):
        assert {
            ".devcontainer/Dockerfile",
            ".devcontainer/ai-backends.sh",
        }.issubset(triggers[event]["paths"])

    job = _load_workflow(SCRIPT_TESTS_WORKFLOW)["jobs"]["run"]
    assert job.get("continue-on-error") is not True
    step = _step_by_name(job["steps"], "Validate AI backend launchers")
    assert step["run"] == "bash scripts/tests/test-ai-backends.sh"
    assert step.get("continue-on-error") is not True


_PYTEST_XDIST_PIN = re.compile(r"\bpytest-xdist==(?P<version>\d+(?:\.\d+)+)\b")
_PYTEST_PIN = re.compile(r"(?<![-\w])pytest==(?P<version>\d+(?:\.\d+)+)\b")


def test_script_tests_run_in_parallel_with_pinned_xdist() -> None:
    """The repository script suite runs across workers (issue #889).

    Run serially, ``pytest scripts/tests`` was the slowest non-Rust CI job
    (199s). pytest and pytest-xdist must stay installed at one pinned version
    in both CI and the devcontainer, so a local run measures what CI runs.
    """
    job = _load_workflow(SCRIPT_TESTS_WORKFLOW)["jobs"]["run"]
    install = _step_by_name(job["steps"], "Install test dependencies")["run"]
    xdist_pins = _PYTEST_XDIST_PIN.findall(install)
    pytest_pins = _PYTEST_PIN.findall(install)
    assert len(xdist_pins) == 1, f"script-tests must pin pytest-xdist once: {install!r}"
    assert len(pytest_pins) == 1, f"script-tests must pin pytest once: {install!r}"

    step = _step_by_name(job["steps"], "Run script tests")
    assert job.get("continue-on-error") is not True
    assert step.get("continue-on-error") is not True
    # The exact argument list: `-n 0`, `-p no:xdist`, or a later `--dist`
    # would silently restore the serial run. Uneven durations (milliseconds
    # to ~19s) leave a tail on one worker under `load`; worksteal rebalances.
    assert step["run"].split() == [
        "python",
        "-m",
        "pytest",
        "scripts/tests/",
        "-n",
        "auto",
        "--dist",
        "worksteal",
        "-v",
    ], step["run"]
    for scope in (job, step):
        assert "PYTEST_ADDOPTS" not in (scope.get("env") or {}), scope.get("env")

    dockerfile = DEVCONTAINER_DOCKERFILE.read_text(encoding="utf-8")
    assert _PYTEST_XDIST_PIN.findall(dockerfile) == xdist_pins, (
        "the devcontainer must pin the pytest-xdist version CI installs"
    )
    assert _PYTEST_PIN.findall(dockerfile) == pytest_pins, (
        "the devcontainer must pin the pytest version CI installs"
    )


def test_static_workflow_paths_cover_all_relevant_sources() -> None:
    lint = _triggers(_load_workflow(LINT_WORKFLOW))
    codeql = _triggers(_load_workflow(CODEQL_WORKFLOW))
    quality = _triggers(_load_workflow(QUALITY_WORKFLOW))

    for event in ("push", "pull_request"):
        assert "**/*.sh" in lint[event]["paths"]
        assert "scripts/**/*.py" in quality[event]["paths"]
        assert ".github/**/*.py" in quality[event]["paths"]
        assert {"Cargo.toml", "tests/**", "fuzz/**", "loom-tests/**"}.issubset(
            quality[event]["paths"]
        )
    assert "schedule" in codeql, "the full CodeQL matrix stays scheduled"
    assert set(codeql["pull_request"]["paths"]) == {"scripts/**", ".github/**"}


def test_verification_wrapper_changes_trigger_the_owning_lanes() -> None:
    """Wrapper and shared-contract edits must run the lanes that test them.

    GitHub's path filter documents ``sub-project/**`` as covering both direct
    and nested files, so the directory glob is the coverage assertion; an
    enumerated list would not cover a wrapper added later.
    """
    verification = _triggers(_load_workflow(VERIFICATION_WORKFLOW))
    docs = _triggers(_load_workflow(DOCS_WORKFLOW))
    for workflow_name, triggers in (
        ("ci-verification.yml", verification),
        ("ci-docs.yml", docs),
    ):
        for event in ("push", "pull_request"):
            paths = triggers[event]["paths"]
            assert "scripts/verification/**" in paths, (
                f"{workflow_name} must watch scripts/verification/** on {event}"
            )
    for event in ("push", "pull_request"):
        assert "scripts/tests/test_verify_*.py" in verification[event]["paths"], (
            f"ci-verification.yml must watch the wrapper tests on {event}"
        )


def test_z3_verification_uses_pinned_compatible_solver() -> None:
    workflow = _load_workflow(VERIFICATION_WORKFLOW)
    assert workflow["env"]["Z3_VERSION"] == "5.1.0"

    steps = _steps(workflow, "z3-verification")
    install = _step_by_name(steps, "Install pinned Z3 library")
    install_command = install["run"]
    assert '"z3-solver==${Z3_VERSION}.0"' in install_command
    assert "apt-get install -y libz3-dev" not in install_command
    assert "Z3_LIBRARY_PATH_OVERRIDE" in install_command
    assert "LD_LIBRARY_PATH" in install_command
    assert "Z3_SYS_Z3_VERSION" in install_command
    assert 'z3.get_version_string() == os.environ["Z3_VERSION"]' in install_command
    assert install.get("continue-on-error") is not True

    verification = _step_by_name(
        steps, "Run Z3 verification tests (nextest)"
    )
    assert "cargo nextest run --locked" in verification["run"]
    assert verification.get("continue-on-error") is not True

    dockerfile = DEVCONTAINER_DOCKERFILE.read_text(encoding="utf-8")
    assert "z3-solver==5.1.0.0" in dockerfile
    assert "/etc/ld.so.conf.d/z3-solver.conf" in dockerfile
    assert "ldconfig" in dockerfile


def test_codeql_covers_all_repository_languages_and_fails_on_findings(
    tmp_path: Path,
) -> None:
    workflow = _load_workflow(CODEQL_WORKFLOW)
    job = workflow["jobs"]["analyze"]
    assert job.get("continue-on-error") is not True
    # Rust analysis compiles the whole crate and has been observed within a
    # few minutes of a 30-minute cap, so keep a margin above that boundary.
    assert job["timeout-minutes"] >= 45
    selected, values = _select_codeql_languages(tmp_path, "schedule")
    assert selected.returncode == 0, selected.stderr
    assert set(json.loads(values["languages"])) == {"actions", "python", "rust"}

    steps = _steps(workflow, "analyze")
    initialize = _step_by_name(steps, "Initialize CodeQL")
    assert initialize["with"]["build-mode"] == "none"
    assert initialize["with"]["queries"] == "security-extended"
    assert initialize.get("continue-on-error") is not True

    analyze = _step_by_name(steps, "Analyze")
    assert analyze["id"] == "codeql"
    assert analyze["with"]["output"] == "codeql-results"
    assert analyze.get("continue-on-error") is not True

    sarif_upload = _step_by_name(steps, "Upload CodeQL SARIF")
    assert sarif_upload["uses"] == "actions/upload-artifact@v7"
    assert sarif_upload["with"] == {
        "name": "codeql-sarif-${{ matrix.language }}",
        "path": "codeql-results/*.sarif",
        "if-no-files-found": "error",
        "retention-days": 7,
    }
    assert sarif_upload.get("continue-on-error") is not True

    enforcement = _step_by_name(steps, "Fail on CodeQL findings")
    assert enforcement["env"]["SARIF_DIRECTORY"] == (
        "${{ steps.codeql.outputs.sarif-output }}"
    )
    run = enforcement["run"]
    assert "acknowledged_release_state_boundary" in run
    assert "all(.[];" in run
    assert '.runs | type == "array"' in run
    assert "(.runs | length) > 0" in run
    assert 'type == "object"' in run
    assert '.results | type == "array"' in run
    assert "feef20c4e42596ef:1" in run
    assert "8d4fae92413ae178:1" in run
    assert "911ca217a17b7b20:1" in run
    assert "3a1085a4c6a85ca1:1" in run
    assert "unique | length" in run
    assert enforcement.get("continue-on-error") is not True


@pytest.mark.parametrize(
    ("event_name", "expected"),
    (
        ("pull_request", ["actions", "python"]),
        ("push", ["actions", "python"]),
        ("schedule", ["actions", "python", "rust"]),
        ("workflow_dispatch", ["actions", "python", "rust"]),
    ),
)
def test_codeql_language_selection_scales_with_event_cost(
    tmp_path: Path, event_name: str, expected: list[str]
) -> None:
    result, values = _select_codeql_languages(tmp_path, event_name)
    assert result.returncode == 0, result.stderr
    assert values == {"languages": json.dumps(expected, separators=(",", ":"))}


def test_codeql_language_selection_reads_the_github_event_name(
    tmp_path: Path,
) -> None:
    # The workflow calls the selector without an argument, so the
    # GITHUB_EVENT_NAME fallback is the production path.
    result, values = _select_codeql_languages(
        tmp_path, "schedule", as_argument=False
    )
    assert result.returncode == 0, result.stderr
    assert json.loads(values["languages"]) == ["actions", "python", "rust"]


def test_codeql_language_selection_fails_closed(tmp_path: Path) -> None:
    unknown, unknown_values = _select_codeql_languages(tmp_path / "unknown", "issues")
    assert unknown.returncode == 1
    assert unknown_values == {}
    assert "error:" in unknown.stderr
    assert "issues" in unknown.stderr

    missing, missing_values = _select_codeql_languages(tmp_path / "missing", None)
    assert missing.returncode == 1
    assert missing_values == {}
    assert "error:" in missing.stderr


def test_codeql_pull_requests_analyze_cheap_languages() -> None:
    workflow = _load_workflow(CODEQL_WORKFLOW)
    triggers = _triggers(workflow)
    expected_paths = {"scripts/**", ".github/**"}
    assert triggers["pull_request"]["branches"] == ["main"]
    assert set(triggers["pull_request"]["paths"]) == expected_paths
    # A merge that slipped past the non-required PR check must be visible in
    # minutes instead of on the next weekly schedule.
    assert triggers["push"]["branches"] == ["main"]
    assert set(triggers["push"]["paths"]) == expected_paths
    assert "schedule" in triggers
    assert "workflow_dispatch" in triggers

    jobs = workflow["jobs"]
    languages = jobs["languages"]
    assert languages["outputs"] == {
        "languages": "${{ steps.select.outputs.languages }}"
    }
    selector = _step_by_name(languages["steps"], "Select CodeQL languages")
    assert selector["run"] == "bash scripts/ci/codeql-languages.sh"

    analyze = jobs["analyze"]
    assert analyze["needs"] == "languages"
    assert analyze["strategy"]["matrix"] == {
        "language": "${{ fromJSON(needs.languages.outputs.languages) }}"
    }


def test_codeql_change_runs_cannot_cancel_the_full_matrix() -> None:
    workflow = _load_workflow(CODEQL_WORKFLOW)
    concurrency = workflow["concurrency"]
    # A push to main shares refs/heads/main with the weekly schedule. Grouping
    # by event tier keeps cheap runs cancelling cheap runs while a full-
    # matrix (Rust-covering) run proceeds.
    assert concurrency["group"] == (
        "codeql-${{ (github.event_name == 'pull_request' || "
        "github.event_name == 'push') && 'changes' || 'full' }}-${{ github.ref }}"
    )
    assert concurrency["cancel-in-progress"] is True


def test_codeql_pull_request_analysis_skips_sarif_upload() -> None:
    workflow = _load_workflow(CODEQL_WORKFLOW)
    analyze = _step_by_name(_steps(workflow, "analyze"), "Analyze")
    # Fork and Dependabot pull requests receive a read-only GITHUB_TOKEN, so a
    # default SARIF upload fails the job. The artifact plus the fail-closed jq
    # gate remain the PR signal; push and scheduled runs still upload.
    assert analyze["with"]["upload"] == (
        "${{ github.event_name == 'pull_request' && 'never' || 'always' }}"
    )


@pytest.mark.parametrize(
    ("documents", "should_pass"),
    [
        ((r'{"runs":[{"results":[]}]}',), True),
        ((r'{"runs":[{}]}',), True),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
            ),
            True,
        ),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/untrusted-checkout/medium",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"3a1085a4c6a85ca1:1"}}]}]}',
            ),
            True,
        ),
        ((r'{"runs":[{"results":[{"ruleId":"finding"}]}]}',), False),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"unexpected"}}]}]}',
            ),
            False,
        ),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
            ),
            False,
        ),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/different-rule",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
            ),
            False,
        ),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}},{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/ci-release-state.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
            ),
            False,
        ),
        (
            (
                r'{"runs":[{"results":[{'
                r'"ruleId":"actions/cache-poisoning/poisonable-step",'
                r'"locations":[{"physicalLocation":{"artifactLocation":{'
                r'"uri":".github/workflows/other.yml"}}}],'
                r'"partialFingerprints":{'
                r'"primaryLocationLineHash":"feef20c4e42596ef:1"}}]}]}',
            ),
            False,
        ),
        ((r'{"runs":[]}',), False),
        (("{malformed",), False),
        (("null",), False),
        ((r'{"runs":{}}',), False),
        ((r'{"runs":[{"results":{}}]}',), False),
        ((r'{"runs":[{"results":null}]}',), False),
        ((r'{"runs":[null]}',), False),
        (
            (
                r'{"runs":[{"results":[]}]}',
                r'{"runs":[]}',
            ),
            False,
        ),
    ],
    ids=(
        "clean",
        "clean-default-results",
        "acknowledged-trust-boundary",
        "acknowledged-untrusted-checkout-boundary",
        "finding",
        "trust-boundary-wrong-fingerprint",
        "trust-boundary-cross-report-duplicate",
        "trust-boundary-wrong-rule",
        "trust-boundary-duplicate-fingerprint",
        "trust-boundary-wrong-path",
        "empty",
        "malformed",
        "null-report",
        "runs-object",
        "results-object",
        "null-results",
        "null-run",
        "mixed",
    ),
)
def test_codeql_jq_predicate(
    tmp_path: Path,
    documents: tuple[str, ...],
    should_pass: bool,
) -> None:
    reports = []
    for index, document in enumerate(documents):
        report = tmp_path / f"report-{index}.sarif"
        report.write_text(document, encoding="utf-8")
        reports.append(report)

    result = subprocess.run(
        ["jq", "-s", "-e", _codeql_jq_predicate(), *map(str, reports)],
        check=False,
        capture_output=True,
        text=True,
    )
    assert (result.returncode == 0) is should_pass, result.stderr


def test_dependabot_tracks_devcontainer_images_and_features() -> None:
    config = _load_workflow(DEPENDABOT_CONFIG)
    docker_entries = [
        update
        for update in config["updates"]
        if update.get("package-ecosystem") == "docker"
        and update.get("directory") == "/.devcontainer"
    ]
    feature_entries = [
        update
        for update in config["updates"]
        if update.get("package-ecosystem") == "devcontainers"
        and update.get("directory") == "/"
    ]
    all_feature_entries = [
        update
        for update in config["updates"]
        if update.get("package-ecosystem") == "devcontainers"
    ]
    assert len(docker_entries) == 1
    assert len(feature_entries) == 1
    assert all_feature_entries == feature_entries
    assert all(
        entry["schedule"]["interval"] == "weekly"
        for entry in [*docker_entries, *feature_entries]
    )


def test_ruff_subprocess_exceptions_are_scoped() -> None:
    with RUFF_CONFIG.open("rb") as config_file:
        config = tomllib.load(config_file)

    global_ignores = set(config["lint"]["ignore"])
    assert global_ignores.isdisjoint({"S603", "S607"})

    per_file = config["lint"]["per-file-ignores"]
    assert {"S603", "S607"}.issubset(per_file["scripts/tests/**/*.py"])
    for pattern, ignored_rules in per_file.items():
        scoped_rules = {"S603", "S607"}.intersection(ignored_rules)
        if not scoped_rules or pattern.startswith("scripts/tests/"):
            continue
        assert "*" not in pattern
        assert (REPO_ROOT / pattern).is_file()
