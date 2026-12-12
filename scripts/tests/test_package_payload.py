"""Contracts for the crates.io source archive allowlist."""

from __future__ import annotations

import re
import shutil
import subprocess
from pathlib import Path

import pytest

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python 3.10 fallback
    import tomli as tomllib  # type: ignore[no-redef]

ROOT = Path(__file__).resolve().parents[2]

EXPECTED_INCLUDE = [
    "/src/**/*.rs",
    "!/src/**/tests.rs",
    "!/src/**/*_tests.rs",
    "!/src/**/kani_*.rs",
    "!/src/**/*golden*.rs",
    "!/src/test_config.rs",
    "/README.md",
    "/LICENSE-APACHE",
    "/LICENSE-MIT",
]
GENERATED_ROOT_FILES = {
    ".cargo_vcs_info.json",
    "Cargo.lock",
    "Cargo.toml",
    "Cargo.toml.orig",
}
PUBLISHED_ROOT_FILES = {"README.md", "LICENSE-APACHE", "LICENSE-MIT"}
# #871: the archive ships the library only. These modules compile only under
# cfg(test) or cfg(kani), so consumers never build them.
TEST_AND_PROOF_SOURCE = re.compile(
    r"(^|/)(tests|[a-z0-9_]+_tests|kani_[a-z0-9_]+|[a-z0-9_]*golden[a-z0-9_]*|test_config)\.rs$"
)


def test_manifest_uses_one_anchored_package_allowlist() -> None:
    with (ROOT / "Cargo.toml").open("rb") as manifest_file:
        package = tomllib.load(manifest_file)["package"]

    assert package["include"] == EXPECTED_INCLUDE
    assert "exclude" not in package
    assert all(pattern.lstrip("!").startswith("/") for pattern in package["include"])


def test_packaged_readme_does_not_link_to_excluded_paths() -> None:
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    relative_targets = {
        match.group(1).split("#", 1)[0]
        for match in re.finditer(r"\]\((?!https?://|#|mailto:)([^) ]+)", readme)
    }
    assert relative_targets == {"LICENSE-MIT", "LICENSE-APACHE"}
    assert all(
        target.startswith(("https://", "http://"))
        for target in re.findall(r'(?:src|href)="([^"]+)"', readme)
    )


@pytest.mark.skipif(shutil.which("cargo") is None, reason="cargo is required")
def test_cargo_package_list_contains_only_runtime_sources_and_metadata() -> None:
    result = subprocess.run(
        ["cargo", "package", "--list", "--allow-dirty"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr

    paths = {line for line in result.stdout.splitlines() if line}
    root_files = {path for path in paths if "/" not in path}
    source_files = {path for path in paths if path.startswith("src/")}

    assert root_files == GENERATED_ROOT_FILES | PUBLISHED_ROOT_FILES
    assert {"src/lib.rs", "src/proof_vec.rs"} <= source_files
    assert paths == root_files | source_files
    assert sorted(path for path in source_files if TEST_AND_PROOF_SOURCE.search(path)) == []
    excluded = {
        path.relative_to(ROOT).as_posix()
        for path in (ROOT / "src").rglob("*.rs")
        if TEST_AND_PROOF_SOURCE.search(path.relative_to(ROOT).as_posix())
    }
    assert {
        "src/sessions/p2p_session/tests.rs",
        "src/input_queue/input_queue_tests.rs",
        "src/sync_layer/kani_sync_layer_proofs.rs",
        "src/network/released_wire_goldens.rs",
        "src/test_config.rs",
    } <= excluded
