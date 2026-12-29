#!/usr/bin/env python3
"""Unit tests for scripts/verification/model-impact.py.

Each test builds a tiny synthetic repository (Rust sources, fake verification
registration scripts, a manifest, and the generated docs block) so the checker
is exercised on the failure modes that matter: missing artifacts, stale
residual reviews, code drift without a model/proof update, waivers, and a
non-stable render.
"""

from __future__ import annotations

import datetime as dt
import importlib.util
import re
import subprocess
import sys
from pathlib import Path

import pytest

scripts_dir = Path(__file__).parent.parent
spec = importlib.util.spec_from_file_location(
    "model_impact",
    scripts_dir / "verification" / "model-impact.py",
)
model_impact = importlib.util.module_from_spec(spec)
sys.modules["model_impact"] = model_impact
spec.loader.exec_module(model_impact)

TODAY = dt.date.today()
FUTURE = (TODAY + dt.timedelta(days=90)).isoformat()
PAST = "2000-01-01"


def _manifest(
    *,
    status: str = "modeled",
    specs: str = '["specs/tla/Demo.tla"]',
    kani: str = '["proof_demo"]',
    z3: str = '["z3_proof_demo"]',
    tests: str = '["demo::tests::demo_test"]',
    residual: str = "",
    waiver: str = "",
) -> str:
    return f"""schema_version = 1

[[component]]
id = "demo"
status = "{status}"
owner = "maintainer"
last_reviewed = "{TODAY.isoformat()}"
paths = ["src/demo.rs", "src/other.rs"]
symbols = ["src/demo.rs::mapped_fn"]
specs = {specs}
kani = {kani}
z3 = {z3}
tests = {tests}
scope = "fixture"
residuals = [{residual}]

{waiver}

[z3_proof_strength]
code_linked = []
model_only = ["z3_proof_demo"]
witness_only = []
tautology = []
"""


def _git(repo: Path, *args: str) -> None:
    subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        capture_output=True,
        text=True,
    )


def build_repo(
    tmp_path: Path, manifest: str | None = None, subdir: str | None = None
) -> Path:
    """Create a consistent synthetic repository and commit it.

    When *subdir* is set the project lives below the Git root, so a run with
    ``--root`` pointing at the project exercises the repository-prefix path.
    """
    repository = tmp_path / "repo"
    repo = repository / subdir if subdir else repository
    (repo / "src").mkdir(parents=True)
    (repo / "specs" / "tla").mkdir(parents=True)
    (repo / "scripts" / "verification").mkdir(parents=True)
    (repo / "tests" / "verification").mkdir(parents=True)
    (repo / "docs" / "specs").mkdir(parents=True)

    (repo / "src" / "demo.rs").write_text(
        "pub fn mapped_fn() -> u32 {\n    1\n}\n\n"
        "#[kani::proof]\n"
        "fn proof_demo() {\n"
        "    assert!(true);\n"
        "}\n\n"
        "#[cfg(test)]\nmod tests {\n"
        "    #[test]\n"
        "    fn demo_test() {\n"
        "        assert_eq!(super::mapped_fn(), 1);\n"
        "    }\n"
        "}\n",
        encoding="utf-8",
    )
    (repo / "src" / "other.rs").write_text("pub fn other() {}\n", encoding="utf-8")
    (repo / "specs" / "tla" / "Demo.tla").write_text(
        "---- MODULE Demo ----\n====\n", encoding="utf-8"
    )
    (repo / "scripts" / "verification" / "verify-tla.sh").write_text(
        '#!/bin/bash\nSPECS=(\n    "Demo"\n)\n'
        "EXPECTED_FAILURE_CHECKS=()\n"
        "ADDITIONAL_CHECKS=()\n"
        "TRACE_CHECKS=()\n",
        encoding="utf-8",
    )
    (repo / "scripts" / "verification" / "verify-kani.sh").write_text(
        '#!/bin/bash\nTIER1_PROOFS=(\n    "proof_demo"\n)\n'
        "TIER2_PROOFS=()\nTIER3_PROOFS=()\n",
        encoding="utf-8",
    )
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "fn z3_proof_demo() {}\n", encoding="utf-8"
    )
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    manifest_text = manifest if manifest is not None else _manifest()
    (repo / "docs" / "specs" / "verification-manifest.toml").write_text(
        manifest_text, encoding="utf-8"
    )
    (repo / "docs" / "specs" / "spec-divergences.md").write_text(
        "# Divergences\n\n"
        f"{model_impact.BEGIN_MARKER}\n"
        f"{model_impact.END_MARKER}\n",
        encoding="utf-8",
    )

    _git(repository, "init", "-q")
    _git(repository, "config", "user.name", "Fixture")
    _git(repository, "config", "user.email", "fixture@example.invalid")
    _git(repository, "add", ".")
    _git(repository, "commit", "-q", "-m", "fixture baseline")

    # The generated block must match the committed manifest.
    parsed = model_impact.load_manifest(repo / model_impact.MANIFEST_REL)
    model_impact.write_render(parsed, repo)
    _git(repository, "add", ".")
    _git(repository, "commit", "-q", "-m", "render fixture table")
    return repo


def run_check(repo: Path) -> model_impact.Report:
    manifest = model_impact.load_manifest(repo / model_impact.MANIFEST_REL)
    return model_impact.check_manifest(manifest, repo)


def run_affected(repo: Path) -> model_impact.ImpactReport:
    manifest = model_impact.load_manifest(repo / model_impact.MANIFEST_REL)
    return model_impact.affected_components(manifest, repo, base="HEAD")


# --- check: valid baseline -------------------------------------------------


def test_complete_manifest_passes(tmp_path: Path) -> None:
    report = run_check(build_repo(tmp_path))
    assert report.errors == [], report.errors
    assert report.warnings == []


def test_missing_mapped_path_fails_closed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest().replace("src/other.rs", "src/missing.rs"))
    report = run_check(repo)
    assert any("mapped path does not exist: src/missing.rs" in error for error in report.errors)


# --- check: missing artifacts fail closed ----------------------------------


def test_missing_spec_fails_closed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(specs='["specs/tla/Missing.tla"]'))
    report = run_check(repo)
    assert any("TLA spec does not exist" in error for error in report.errors)


def test_unregistered_kani_harness_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(kani='["proof_missing"]'))
    report = run_check(repo)
    assert any("Kani harness 'proof_missing' is not registered" in error for error in report.errors)


def test_missing_kani_harness_definition_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "#[kani::proof]\nfn proof_demo() {\n    assert!(true);\n}\n\n", ""
        ),
        encoding="utf-8",
    )
    report = run_check(repo)
    assert any("has no #[kani::proof] definition" in error for error in report.errors)


def test_duplicate_kani_harness_definition_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "src" / "other_proof.rs").write_text(
        "#[kani::proof]\nfn proof_demo() {}\n", encoding="utf-8"
    )
    report = run_check(repo)
    assert any("defined in multiple files" in error for error in report.errors)


def test_missing_rust_test_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["demo::tests::missing_test"]'))
    report = run_check(repo)
    assert any("has no #[test] definition" in error for error in report.errors)


def test_mislocated_rust_test_name_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["missing::module::tests::demo_test"]'))
    report = run_check(repo)
    assert any("has no #[test] definition" in error for error in report.errors)


@pytest.mark.parametrize("name", ["tests::demo_test", "demo_test"])
def test_underqualified_rust_test_name_fails(tmp_path: Path, name: str) -> None:
    repo = build_repo(tmp_path, _manifest(tests=f'["{name}"]'))
    report = run_check(repo)
    assert any("has no #[test] definition" in error for error in report.errors)


def test_duplicate_test_name_across_files_fails(tmp_path: Path) -> None:
    # The same reported name can come from a library module and an integration
    # crate's inline module; the exact-name contract must see both files.
    repo = build_repo(tmp_path, _manifest(tests='["collide::same::shared_test"]'))
    (repo / "src" / "lib.rs").write_text("mod collide;\n", encoding="utf-8")
    (repo / "src" / "collide.rs").write_text(
        "mod same {\n    #[test]\n    fn shared_test() {}\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "collide.rs").write_text(
        "mod collide {\n    mod same {\n        #[test]\n        fn shared_test() {}\n"
        "    }\n}\n",
        encoding="utf-8",
    )
    report = run_check(repo)
    assert any("defined in multiple files" in error for error in report.errors)


def test_test_index_qualifies_nested_inline_modules(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    nested = repo / "src" / "nested.rs"
    nested.write_text(
        "mod outer {\n    mod tests {\n        #[test]\n        fn nested_test() {}\n    }\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("nested::outer::tests::nested_test") == (nested,)


def test_integration_root_test_uses_the_bare_name(tmp_path: Path) -> None:
    # A test at an integration crate root is reported without any module path.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[test]\nfn root_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("root_test") == (repo / "tests" / "demo.rs",)
    assert "demo::root_test" not in index


def test_shared_module_in_two_targets_is_indexed_once(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    for target in ("alpha", "beta"):
        (repo / "tests" / f"{target}.rs").write_text(
            '#[path = "common/mod.rs"]\nmod common;\n', encoding="utf-8"
        )
    (repo / "tests" / "common").mkdir()
    (repo / "tests" / "common" / "mod.rs").write_text(
        "pub mod shared;\n", encoding="utf-8"
    )
    (repo / "tests" / "common" / "shared.rs").write_text(
        "mod tests {\n    #[test]\n    fn shared_test() {}\n}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("common::shared::tests::shared_test") == (
        repo / "tests" / "common" / "shared.rs",
    )
    assert not [name for name in index if name.startswith(("alpha::", "beta::"))]


def test_path_attribute_uses_the_declared_module_name(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "fixtures/renamed.rs"]\nmod public_name;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    (repo / "tests" / "fixtures" / "renamed.rs").write_text(
        "#[test]\nfn renamed_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("public_name::renamed_test") == (
        repo / "tests" / "fixtures" / "renamed.rs",
    )
    assert "fixtures::renamed::renamed_test" not in index


def test_path_loaded_file_children_resolve_from_the_file_parent(tmp_path: Path) -> None:
    # rustc: `#[path = "fixtures/renamed.rs"] mod public_name;` then
    # `mod child;` in renamed.rs loads `fixtures/child.rs`, not
    # `fixtures/renamed/child.rs`.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "fixtures/renamed.rs"]\nmod public_name;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    (repo / "tests" / "fixtures" / "renamed.rs").write_text(
        "mod child;\n", encoding="utf-8"
    )
    child = repo / "tests" / "fixtures" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "fixtures" / "renamed").mkdir()
    (repo / "tests" / "fixtures" / "renamed" / "child.rs").write_text(
        "#[test]\nfn uncompiled_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("public_name::child::child_test") == (child,)
    assert "public_name::child::uncompiled_test" not in index


def test_ordinary_child_module_resolves_from_the_module_directory(tmp_path: Path) -> None:
    # `tests/foo.rs` is both a target root and `mod foo` of `tests/demo.rs`.
    # As a module, `mod child;` loads `tests/foo/child.rs`.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text("mod foo;\n", encoding="utf-8")
    (repo / "tests" / "foo.rs").write_text("mod child;\n", encoding="utf-8")
    (repo / "tests" / "foo").mkdir()
    child = repo / "tests" / "foo" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "child.rs").write_text(
        "#[test]\nfn decoy_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("foo::child::child_test") == (child,)
    assert "foo::child::decoy_test" not in index


def test_same_file_with_two_child_directory_rules_is_traversed_twice(
    tmp_path: Path,
) -> None:
    # The optional `#[path]` and the conventional resolution both select
    # `tests/foo.rs`; the file has a different child directory under each rule,
    # so both must be traversed.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[cfg_attr(feature = "alternate", path = "foo.rs")]\nmod foo;\n',
        encoding="utf-8",
    )
    (repo / "tests" / "foo.rs").write_text("mod child;\n", encoding="utf-8")
    (repo / "tests" / "foo").mkdir()
    child = repo / "tests" / "foo" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    # Under the optional `#[path]` rule the child directory is `tests/`, so
    # this file is `foo::child::explicit_test`; the conventional rule must not
    # replace that traversal.
    explicit = repo / "tests" / "child.rs"
    explicit.write_text("#[test]\nfn explicit_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("foo::child::child_test") == (child,)
    assert index.get("foo::child::explicit_test") == (explicit,)


def test_outside_inline_path_keeps_in_repository_children(tmp_path: Path) -> None:
    # rustc compiles an in-repository child reached through an explicit path
    # even when the inline module's directory is outside the repository; the
    # file-level containment check still rejects an outside conventional child.
    repo = build_repo(tmp_path)
    outside = tmp_path / "outside-dir"
    outside.mkdir()
    (outside / "child.rs").write_text(
        "#[test]\nfn outside_test() {}\n", encoding="utf-8"
    )
    child = repo / "tests" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "demo.rs").write_text(
        f'#[path = "{outside}"]\n'
        "mod suite {\n"
        f'    #[path = "{child}"]\n'
        "    mod inside;\n"
        "    mod child;\n"
        "}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("suite::inside::child_test") == (child,)
    # `test_index` only walks in-repo files, so an outside file cannot add a
    # name regardless of containment; the meaningful evidence is the in-repo
    # child above. The outside conventional child is not a resolver key.
    assert child.relative_to(repo) in model_impact._integration_module_paths(repo)


def test_missing_inline_path_still_resolves_explicit_children(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    child = repo / "tests" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "missing"]\n'
        "mod suite {\n"
        f'    #[path = "{child}"]\n'
        "    mod child;\n"
        "}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("suite::child::child_test") == (child,)


def test_cfg_disabled_inline_module_functions_are_not_indexed(tmp_path: Path) -> None:
    # `cfg(not(test))` is false for the test build, so the inline module's
    # functions must not be extracted even though the file is reached.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[cfg(not(test))]\nmod hidden {\n    #[test]\n    fn hidden_test() {}\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "hidden::hidden_test" not in index


def test_kani_proof_index_does_not_assume_cfg_test(tmp_path: Path) -> None:
    # `cargo kani` does not set `cfg(test)`, so a proof under
    # `#[cfg(not(test))]` is compiled and must be indexed.
    repo = build_repo(tmp_path)
    (repo / "src" / "hidden_proofs.rs").write_text(
        "#[cfg(not(test))]\n"
        "mod proofs {\n"
        "    #[kani::proof]\n"
        "    fn proof_hidden() {}\n"
        "}\n",
        encoding="utf-8",
    )
    assert "proof_hidden" in model_impact.kani_proof_index(repo)


def test_z3_proof_index_uses_the_test_build(tmp_path: Path) -> None:
    # The Z3 proofs live in the `verification` integration-test target, where
    # `cfg(test)` is true; `cargo kani` is the only build that does not set it.
    repo = build_repo(tmp_path)
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "#[cfg(test)]\n"
        "mod included {\n"
        "    fn z3_included() {}\n"
        "}\n"
        "#[cfg(not(test))]\n"
        "mod hidden {\n"
        "    fn z3_hidden() {}\n"
        "}\n",
        encoding="utf-8",
    )
    names = model_impact.z3_test_names(repo)
    assert "z3_included" in names
    assert "z3_hidden" not in names


def test_relative_path_escape_fails_closed(tmp_path: Path) -> None:
    # The outside file points back at an in-repo file; without the containment
    # check its tests would gain an `outside::...` alias.
    repo = build_repo(tmp_path)
    (repo / "tests" / "fixtures").mkdir()
    (repo / "tests" / "fixtures" / "inside.rs").write_text(
        "#[test]\nfn inside_test() {}\n", encoding="utf-8"
    )
    outside = repo.parent / "outside.rs"
    outside.write_text(
        f'#[path = "{repo / "tests" / "fixtures" / "inside.rs"}"]\nmod inside;\n',
        encoding="utf-8",
    )
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "../../outside.rs"]\nmod outside;\n', encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "outside::inside::inside_test" not in index


def test_unknown_cfg_attr_inline_path_keeps_both_directories(tmp_path: Path) -> None:
    # The feature may be off, so the default `suite/` directory is still
    # compiled; both directories must be indexed.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[cfg_attr(feature = "alternate", path = "alternate")]\n'
        "mod suite {\n    mod child;\n}\n",
        encoding="utf-8",
    )
    (repo / "tests" / "suite").mkdir()
    suite_child = repo / "tests" / "suite" / "child.rs"
    suite_child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "alternate").mkdir()
    alternate_child = repo / "tests" / "alternate" / "child.rs"
    alternate_child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert set(index["suite::child::child_test"]) == {suite_child, alternate_child}


def test_inline_module_path_sets_the_child_directory(tmp_path: Path) -> None:
    # rustc: `#[path = "dir"] mod suite { mod child; }` loads
    # `tests/dir/child.rs`, not `tests/suite/child.rs`.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "dir"]\nmod suite {\n    mod child;\n}\n', encoding="utf-8"
    )
    (repo / "tests" / "dir").mkdir()
    child = repo / "tests" / "dir" / "child.rs"
    child.write_text("#[test]\nfn child_test() {}\n", encoding="utf-8")
    (repo / "tests" / "suite").mkdir()
    (repo / "tests" / "suite" / "child.rs").write_text(
        "#[test]\nfn uncompiled_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("suite::child::child_test") == (child,)
    assert "suite::child::uncompiled_test" not in index


def test_absolute_path_outside_the_repository_fails_closed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    outside = tmp_path / "outside.rs"
    outside.write_text("#[test]\nfn outside_test() {}\n", encoding="utf-8")
    (repo / "tests" / "demo.rs").write_text(
        f'#[path = "{outside}"]\nmod outside;\n', encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "outside::outside_test" not in index


def test_cfg_test_is_true_for_test_indexing(tmp_path: Path) -> None:
    # `test_index` describes the test build, where `cfg(test)` is true.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[cfg(not(test))]\nmod hidden;\n#[cfg(test)]\nmod included;\n",
        encoding="utf-8",
    )
    (repo / "tests" / "hidden").mkdir()
    (repo / "tests" / "hidden" / "mod.rs").write_text(
        "#[test]\nfn hidden_test() {}\n", encoding="utf-8"
    )
    (repo / "tests" / "included").mkdir()
    included = repo / "tests" / "included" / "mod.rs"
    included.write_text("#[test]\nfn included_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "hidden::hidden_test" not in index
    assert index.get("included::included_test") == (included,)


def test_inline_module_directory_resolves_child_files(tmp_path: Path) -> None:
    # `tests/demo/main.rs` is the crate root; `mod suite` puts children under
    # `tests/demo/suite/`, which a path-derived name (`demo::suite::cases`)
    # would miss.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo").mkdir()
    (repo / "tests" / "demo" / "main.rs").write_text(
        "mod suite {\n    pub mod cases;\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "demo" / "suite").mkdir()
    cases = repo / "tests" / "demo" / "suite" / "cases.rs"
    cases.write_text("#[test]\nfn case_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("suite::cases::case_test") == (cases,)


def test_braces_in_strings_do_not_end_an_inline_module(tmp_path: Path) -> None:
    # A literal body is blanked before the brace scan, so a `}` in a string
    # cannot pop the inline module and misplace the next declaration.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "mod suite {\n"
        '    fn marker() -> &\'static str { "}" }\n'
        "    pub mod cases;\n"
        "}\n",
        encoding="utf-8",
    )
    (repo / "tests" / "suite").mkdir()
    (repo / "tests" / "suite" / "cases.rs").write_text(
        "#[test]\nfn case_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("suite::cases::case_test") == (
        repo / "tests" / "suite" / "cases.rs",
    )


def test_macro_definition_body_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "macro_rules! dormant {\n    () => { mod phantom; };\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "phantom.rs").write_text(
        "#[test]\nfn phantom_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "phantom::phantom_test" not in index


def test_macro_invocation_body_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "dormant! {\n    mod phantom;\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "phantom.rs").write_text(
        "#[test]\nfn phantom_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "phantom::phantom_test" not in index


def test_statically_disabled_module_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[cfg(any())]\nmod hidden;\n", encoding="utf-8"
    )
    (repo / "tests" / "hidden.rs").write_text(
        "#[test]\nfn hidden_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "hidden::hidden_test" not in index


def test_disabled_inline_module_skips_its_children(tmp_path: Path) -> None:
    # The child lives where the inline module would resolve it, so this fails
    # if the `cfg` skip is removed.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[cfg(any())]\nmod hidden {\n    mod child;\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "hidden").mkdir()
    (repo / "tests" / "hidden" / "child.rs").write_text(
        "#[test]\nfn child_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "hidden::child::child_test" not in index


def test_cfg_attr_path_is_followed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[cfg_attr(unix, path = "unix.rs")]\nmod platform;\n', encoding="utf-8"
    )
    (repo / "tests" / "unix.rs").write_text(
        "#[test]\nfn platform_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("platform::platform_test") == (repo / "tests" / "unix.rs",)


def test_statically_false_cfg_attr_path_is_ignored(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[cfg_attr(any(), path = "hidden.rs")]\nmod platform;\n', encoding="utf-8"
    )
    (repo / "tests" / "hidden.rs").write_text(
        "#[test]\nfn hidden_test() {}\n", encoding="utf-8"
    )
    (repo / "tests" / "platform.rs").write_text(
        "#[test]\nfn platform_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("platform::platform_test") == (repo / "tests" / "platform.rs",)
    assert "platform::hidden_test" not in index


def test_affected_prefers_the_longest_module_alias(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["alias::shared_test"]'))
    shared = repo / "tests" / "shared.rs"
    shared.write_text(
        "#[test]\nfn shared_test() {\n    assert!(true);\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "shared.rs"]\nmod alias;\n', encoding="utf-8"
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "shared root and alias")

    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1),
        encoding="utf-8",
    )
    shared.write_text(
        shared.read_text(encoding="utf-8").replace("assert!(true);", "assert!(1 + 1 == 2);"),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_affected_tries_each_nested_alias(tmp_path: Path) -> None:
    # The fqn `a::b::inner_test` comes from an inline `mod b` under alias `a`.
    # The longer alias `a::b` also prefixes the fqn but has no inline suffix,
    # so `affected` must fall back to the shorter alias.
    repo = build_repo(tmp_path, _manifest(tests='["a::b::inner_test"]'))
    (repo / "tests" / "alpha.rs").write_text(
        '#[path = "fixtures/shared.rs"]\nmod a;\n', encoding="utf-8"
    )
    (repo / "tests" / "beta.rs").write_text(
        '#[path = "fixtures/wrapper.rs"]\nmod a;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    (repo / "tests" / "fixtures" / "wrapper.rs").write_text(
        '#[path = "shared.rs"]\nmod b;\n', encoding="utf-8"
    )
    shared = repo / "tests" / "fixtures" / "shared.rs"
    shared.write_text(
        "mod b {\n    #[test]\n    fn inner_test() {\n        assert!(true);\n"
        "    }\n}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "nested aliases")

    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1),
        encoding="utf-8",
    )
    shared.write_text(
        shared.read_text(encoding="utf-8").replace("assert!(true);", "assert!(1 + 1 == 2);"),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_missing_explicit_path_does_not_fall_back(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "missing.rs"]\nmod child;\n', encoding="utf-8"
    )
    (repo / "tests" / "child.rs").write_text(
        "#[test]\nfn child_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert "child::child_test" not in index


def test_statically_enabled_and_unknown_cfg_modules_are_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        "#[cfg(all())]\nmod always;\n"
        '#[cfg(feature = "hot-join")]\nmod conditional;\n'
        "#[cfg(not(any()))]\nmod enabled;\n",
        encoding="utf-8",
    )
    for name in ("always", "conditional", "enabled"):
        (repo / "tests" / f"{name}.rs").write_text(
            "#[test]\nfn cfg_test() {}\n", encoding="utf-8"
        )
    index = model_impact.test_index(repo)
    for name in ("always", "conditional", "enabled"):
        assert index.get(f"{name}::cfg_test") == (repo / "tests" / f"{name}.rs",)


def test_parent_relative_path_attribute_is_normalized(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo").mkdir()
    (repo / "tests" / "demo" / "main.rs").write_text(
        '#[path = "../fixtures/shared.rs"]\nmod shared;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    shared = repo / "tests" / "fixtures" / "shared.rs"
    shared.write_text("#[test]\nfn shared_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("shared::shared_test") == (shared,)


def test_raw_string_path_attribute_is_honored(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '#[path = r#"fixtures/renamed.rs"#]\nmod public_name;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    renamed = repo / "tests" / "fixtures" / "renamed.rs"
    renamed.write_text("#[test]\nfn renamed_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("public_name::renamed_test") == (renamed,)


def test_inline_path_attribute_resolves_from_the_inline_directory(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo").mkdir()
    (repo / "tests" / "demo" / "main.rs").write_text(
        'mod suite {\n    #[path = "custom.rs"]\n    mod cases;\n}\n', encoding="utf-8"
    )
    (repo / "tests" / "demo" / "suite").mkdir()
    custom = repo / "tests" / "demo" / "suite" / "custom.rs"
    custom.write_text("#[test]\nfn case_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("suite::cases::case_test") == (custom,)


def test_affected_uses_the_selected_module_alias(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["second::tests::shared_test"]'))
    for target, alias in (("alpha", "first"), ("beta", "second")):
        (repo / "tests" / f"{target}.rs").write_text(
            f'#[path = "fixtures/shared.rs"]\nmod {alias};\n', encoding="utf-8"
        )
    (repo / "tests" / "fixtures").mkdir()
    shared = repo / "tests" / "fixtures" / "shared.rs"
    shared.write_text(
        "mod tests {\n    #[test]\n    fn shared_test() {\n        assert!(true);\n"
        "    }\n}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "two aliases")

    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1),
        encoding="utf-8",
    )
    shared.write_text(
        shared.read_text(encoding="utf-8").replace("assert!(true);", "assert!(1 + 1 == 2);"),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_commented_path_attribute_is_not_honored(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo.rs").write_text(
        '// #[path = "fixtures/bogus.rs"]\nmod real;\n', encoding="utf-8"
    )
    (repo / "tests" / "real.rs").write_text(
        "#[test]\nfn real_test() {}\n", encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    (repo / "tests" / "fixtures" / "bogus.rs").write_text(
        "#[test]\nfn bogus_test() {}\n", encoding="utf-8"
    )
    index = model_impact.test_index(repo)
    assert index.get("real::real_test") == (repo / "tests" / "real.rs",)
    assert "real::bogus_test" not in index


def test_file_included_under_two_module_names_keeps_both(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "alpha.rs").write_text(
        '#[path = "fixtures/shared.rs"]\nmod first;\n', encoding="utf-8"
    )
    (repo / "tests" / "beta.rs").write_text(
        '#[path = "fixtures/shared.rs"]\nmod second;\n', encoding="utf-8"
    )
    (repo / "tests" / "fixtures").mkdir()
    shared = repo / "tests" / "fixtures" / "shared.rs"
    shared.write_text("#[test]\nfn shared_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("first::shared_test") == (shared,)
    assert index.get("second::shared_test") == (shared,)


def test_unreachable_shared_module_is_not_indexed(tmp_path: Path) -> None:
    # A file that no integration target declares is not compiled, so a manifest
    # entry naming its test must fail instead of resolving through a fallback.
    repo = build_repo(tmp_path, _manifest(tests='["orphan::tests::orphan_test"]'))
    (repo / "tests" / "orphan").mkdir()
    (repo / "tests" / "orphan" / "mod.rs").write_text(
        "mod tests {\n    #[test]\n    fn orphan_test() {}\n}\n", encoding="utf-8"
    )
    assert "orphan::tests::orphan_test" not in model_impact.test_index(repo)
    report = run_check(repo)
    assert any(
        "Rust test 'orphan::tests::orphan_test' has no #[test] definition" in error
        for error in report.errors
    )


def test_target_prefixed_integration_root_name_fails_check(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["demo::root_test"]'))
    (repo / "tests" / "demo.rs").write_text(
        "#[test]\nfn root_test() {}\n", encoding="utf-8"
    )
    report = run_check(repo)
    assert any(
        "Rust test 'demo::root_test' has no #[test] definition" in error
        for error in report.errors
    )


def test_affected_sees_a_shared_module_test_change(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(tests='["common::shared::tests::shared_test"]'))
    (repo / "tests" / "demo.rs").write_text(
        '#[path = "common/mod.rs"]\nmod common;\n', encoding="utf-8"
    )
    (repo / "tests" / "common").mkdir()
    (repo / "tests" / "common" / "mod.rs").write_text(
        "pub mod shared;\n", encoding="utf-8"
    )
    shared = repo / "tests" / "common" / "shared.rs"
    shared.write_text(
        "mod tests {\n    #[test]\n    fn shared_test() {\n        assert!(true);\n"
        "    }\n}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "shared module test")

    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1),
        encoding="utf-8",
    )
    shared.write_text(
        shared.read_text(encoding="utf-8").replace("assert!(true);", "assert!(1 + 1 == 2);"),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_test_index_does_not_reuse_a_preceding_test_attribute(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\nfn actual_test() {}\n\nfn helper() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::actual_test" in index
    assert "helpers::helper" not in index


def test_macro_template_fn_is_not_indexed_as_a_test(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    config = repo / "src" / "config.rs"
    config.write_text(
        "#[test]\nfn real_test() {}\n\n"
        "pastey::paste! {\n    #[test]\n    fn [<test_ $ty>]() {}\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "config::real_test" in index
    assert "config::test_" not in index


def test_macro_rules_template_is_not_indexed_as_a_test(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    macros = repo / "src" / "macros.rs"
    macros.write_text(
        "macro_rules! make_test {\n    () => {\n        #[test]\n        fn phantom() {}\n    };\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "macros::phantom" not in index


def test_explicit_wrapper_for_a_name_literal_macro_is_indexed(tmp_path: Path) -> None:
    # Replacing a data-driven test macro with an explicit `#[test]` wrapper
    # makes the reported name visible to the exact-name index (issue #736).
    repo = build_repo(
        tmp_path, _manifest(tests='["config::test_sync_config_new_equals_default"]')
    )
    config = repo / "src" / "config.rs"
    config.write_text(
        "macro_rules! make_test {\n    ($name:ident) => {\n        #[test]\n"
        "        fn $name() {}\n    };\n}\n\n"
        "#[test]\nfn test_sync_config_new_equals_default() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "config::test_sync_config_new_equals_default" in index
    assert "make_test::test_sync_config_new_equals_default" not in index
    report = run_check(repo)
    assert report.errors == [], report.errors


@pytest.mark.parametrize("opening,closing", [("{", "}"), ("(", ")"), ("[", "]")])
def test_macro_invocation_template_is_not_indexed_as_a_test(
    tmp_path: Path, opening: str, closing: str
) -> None:
    repo = build_repo(tmp_path)
    macros = repo / "src" / "macros.rs"
    macros.write_text(
        f"consume!{opening}#[test] fn phantom() {{{closing}}};\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "macros::phantom" not in index


def test_same_line_test_attribute_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text("#[test] fn same_line_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "helpers::same_line_test" in index


def test_one_line_test_attribute_before_helper_does_not_leak(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text("#[test] fn actual_test() {}\n\nfn helper() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "helpers::helper" not in index
    assert "helper" not in index


def test_multiline_attribute_block_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\n"
        "#[cfg_attr(\n"
        '    feature = "slow",\n'
        "    ignore\n"
        ")]\n"
        "fn attributed_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::attributed_test" in index


def test_multiline_attribute_block_does_not_leak_from_a_previous_item(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[cfg_attr(\n"
        '    feature = "slow",\n'
        "    ignore\n"
        ")]\n"
        "fn helper() {}\n\n"
        "#[test]\n"
        "fn actual_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::helper" not in index
    assert "helpers::actual_test" in index


def test_multiline_kani_attribute_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "#[kani::proof]\nfn proof_demo()",
            "#[kani::proof]\n#[kani::unwind(\n    4\n)]\nfn proof_demo()",
        ),
        encoding="utf-8",
    )
    assert "proof_demo" in model_impact.kani_proof_index(repo)


@pytest.mark.parametrize(
    ("relative", "expected"),
    [
        ("src/lib.rs", ()),
        ("src/demo.rs", ("demo",)),
        ("src/bin/tool.rs", ("tool",)),
        ("src/bin/tool/main.rs", ("tool",)),
        ("src/bin/tool/helper.rs", ("tool", "helper")),
        ("src/bin/my-tool.rs", ("my_tool",)),
        ("src/bin/my-tool/main.rs", ("my_tool",)),
        ("src/main.rs", ("fixture",)),
    ],
)
def test_module_path_uses_the_cargo_target_root(
    tmp_path: Path, relative: str, expected: tuple[str, ...]
) -> None:
    repo = build_repo(tmp_path)
    assert model_impact._module_path(repo / relative, repo) == expected


@pytest.mark.parametrize(
    "relative",
    [
        "tests/demo.rs",
        "tests/lib.rs",
        "tests/main.rs",
        "tests/mod.rs",
        "tests/my-tool.rs",
        "tests/my-tool/main.rs",
    ],
)
def test_integration_target_roots_have_no_module_prefix(
    tmp_path: Path, relative: str
) -> None:
    # libtest reports an integration test as `<module path>::<name>`; the Cargo
    # target name is not part of the ID, so a target root's module path is empty.
    repo = build_repo(tmp_path)
    target = repo / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("", encoding="utf-8")
    assert model_impact._module_path(target, repo) == ()


def test_integration_module_paths_follow_mod_declarations(tmp_path: Path) -> None:
    # The directory is `demo/`, but the module path is `suite::cases`; a
    # path-derived name would be `demo::suite::cases`.
    repo = build_repo(tmp_path)
    (repo / "tests" / "demo").mkdir()
    (repo / "tests" / "demo" / "main.rs").write_text(
        "mod suite {\n    pub mod cases;\n}\n", encoding="utf-8"
    )
    (repo / "tests" / "demo" / "suite").mkdir()
    (repo / "tests" / "demo" / "suite" / "cases.rs").write_text(
        "", encoding="utf-8"
    )
    assert model_impact._module_path(
        repo / "tests" / "demo" / "suite" / "cases.rs", repo
    ) == ("suite", "cases")


def test_src_path_attribute_uses_the_declared_module_name(tmp_path: Path) -> None:
    # `src/codec.rs` loads `wire_golden_v1.rs` as `released_wire_golden_v1`;
    # the file stem is not the reported module name (issue #735).
    repo = build_repo(tmp_path)
    (repo / "src" / "lib.rs").write_text("mod codec;\n", encoding="utf-8")
    (repo / "src" / "codec.rs").write_text(
        '#[cfg(test)]\n#[path = "wire_golden_v1.rs"]\nmod released_wire_golden_v1;\n',
        encoding="utf-8",
    )
    golden = repo / "src" / "wire_golden_v1.rs"
    golden.write_text("#[test]\nfn golden_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("codec::released_wire_golden_v1::golden_test") == (golden,)
    assert "wire_golden_v1::golden_test" not in index


def test_src_cfg_disabled_module_is_not_indexed(tmp_path: Path) -> None:
    # `#[cfg(not(test))]` modules are not compiled into the test binary, so a
    # path-derived name must not satisfy a manifest entry (issue #744).
    repo = build_repo(tmp_path)
    (repo / "src" / "lib.rs").write_text(
        "#[cfg(test)]\nmod included;\n#[cfg(not(test))]\nmod hidden;\n",
        encoding="utf-8",
    )
    included = repo / "src" / "included.rs"
    included.write_text("#[test]\nfn included_test() {}\n", encoding="utf-8")
    hidden = repo / "src" / "hidden.rs"
    hidden.write_text("#[test]\nfn hidden_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("included::included_test") == (included,)
    assert "hidden::hidden_test" not in index


def test_workspace_member_crate_tests_are_indexed(tmp_path: Path) -> None:
    # Cargo integration targets under the root package do not reach workspace
    # members nested below `tests/`; their own crate roots must (issue #738).
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[workspace]\nmembers = [".", "tests/member", "tests/nested"]\n\n'
        '[package]\nname = "fixture"\nversion = "0.1.0"\n',
        encoding="utf-8",
    )
    member = repo / "tests" / "member"
    (member / "src").mkdir(parents=True)
    (member / "Cargo.toml").write_text(
        '[package]\nname = "member-test"\nversion = "0.1.0"\n\n'
        '[[bin]]\nname = "renamed_peer"\npath = "src/main.rs"\n',
        encoding="utf-8",
    )
    member_main = member / "src" / "main.rs"
    member_main.write_text(
        "mod tests {\n    #[test]\n    fn member_test() {}\n}\n",
        encoding="utf-8",
    )
    nested = repo / "tests" / "nested"
    (nested / "src").mkdir(parents=True)
    (nested / "Cargo.toml").write_text(
        '[package]\nname = "nested-fixture"\nversion = "0.1.0"\n',
        encoding="utf-8",
    )
    nested_lib = nested / "src" / "lib.rs"
    nested_lib.write_text(
        "mod tests {\n    #[test]\n    fn nested_test() {}\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    # libtest omits the Cargo target name, even when [[bin]] renames it.
    assert index.get("tests::member_test") == (member_main,)
    assert index.get("tests::nested_test") == (nested_lib,)
    assert "renamed_peer::tests::member_test" not in index


def test_nested_main_rs_is_an_automatic_integration_target(tmp_path: Path) -> None:
    # Cargo auto-discovers `tests/<name>/main.rs` as an integration target.
    repo = build_repo(tmp_path)
    nested = repo / "tests" / "helper" / "main.rs"
    nested.parent.mkdir()
    nested.write_text("#[test]\nfn helper_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("helper_test") == (nested,)


def test_explicit_test_target_outside_tests_is_indexed(tmp_path: Path) -> None:
    # Cargo compiles a [[test]] target even when its path is outside tests/.
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[test]]\nname = "contract"\npath = "checks/contract.rs"\n',
        encoding="utf-8",
    )
    contract = repo / "checks" / "contract.rs"
    contract.parent.mkdir()
    contract.write_text("#[test]\nfn contract_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("contract_test") == (contract,)


def test_autotests_false_skips_conventional_targets_but_keeps_declared(
    tmp_path: Path,
) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nautotests = false\n\n'
        '[[test]]\nname = "declared"\npath = "tests/declared.rs"\n',
        encoding="utf-8",
    )
    declared = repo / "tests" / "declared.rs"
    declared.write_text("#[test]\nfn declared_test() {}\n", encoding="utf-8")
    extra = repo / "tests" / "extra.rs"
    extra.write_text("#[test]\nfn extra_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("declared_test") == (declared,)
    assert "extra_test" not in index


def test_custom_lib_path_is_indexed_as_a_crate_root(tmp_path: Path) -> None:
    # A [lib] path replaces the conventional src/lib.rs root and its test IDs
    # have no module prefix.
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[lib]\nname = "fixture"\npath = "src/custom.rs"\n',
        encoding="utf-8",
    )
    custom = repo / "src" / "custom.rs"
    custom.write_text("#[test]\nfn custom_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("custom_test") == (custom,)
    assert "custom::custom_test" not in index


def test_autobins_false_keeps_declared_binary_tests_only(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nautobins = false\n\n'
        '[[bin]]\nname = "tool"\npath = "tools/tool.rs"\n',
        encoding="utf-8",
    )
    default = repo / "src" / "main.rs"
    default.write_text("#[test]\nfn default_bin_test() {}\n", encoding="utf-8")
    tool = repo / "tools" / "tool.rs"
    tool.parent.mkdir()
    tool.write_text("#[test]\nfn tool_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("tool_test") == (tool,)
    assert "default_bin_test" not in index


def test_autolib_false_does_not_index_the_default_library(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nautolib = false\n',
        encoding="utf-8",
    )
    lib = repo / "src" / "lib.rs"
    lib.write_text("#[test]\nfn lib_test() {}\n", encoding="utf-8")
    main = repo / "src" / "main.rs"
    main.write_text("fn main() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "lib_test" not in index


def test_workspace_exclude_skips_matching_member_packages(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[workspace]\nmembers = [".", "tests/*"]\nexclude = ["tests/excluded"]\n\n'
        '[package]\nname = "fixture"\nversion = "0.1.0"\n',
        encoding="utf-8",
    )
    included = repo / "tests" / "included"
    (included / "src").mkdir(parents=True)
    (included / "Cargo.toml").write_text(
        '[package]\nname = "included"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    included_lib = included / "src" / "lib.rs"
    included_lib.write_text(
        "mod tests {\n    #[test]\n    fn included_test() {}\n}\n",
        encoding="utf-8",
    )
    excluded = repo / "tests" / "excluded"
    (excluded / "src").mkdir(parents=True)
    (excluded / "Cargo.toml").write_text(
        '[package]\nname = "excluded"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    (excluded / "src" / "lib.rs").write_text(
        "mod tests {\n    #[test]\n    fn excluded_test() {}\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("tests::included_test") == (included_lib,)
    assert "tests::excluded_test" not in index


def test_targets_with_test_false_are_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[lib]\npath = "src/lib.rs"\ntest = false\n\n'
        '[[bin]]\nname = "tool"\npath = "tools/tool.rs"\ntest = false\n',
        encoding="utf-8",
    )
    lib = repo / "src" / "lib.rs"
    lib.write_text("#[test]\nfn lib_test() {}\n", encoding="utf-8")
    tool = repo / "tools" / "tool.rs"
    tool.parent.mkdir()
    tool.write_text("#[test]\nfn tool_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "lib_test" not in index
    assert "tool_test" not in index


def test_virtual_workspace_root_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["member"]\n', encoding="utf-8"
    )
    member = repo / "member"
    (member / "src").mkdir(parents=True)
    (member / "Cargo.toml").write_text(
        '[package]\nname = "member"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    member_lib = member / "src" / "lib.rs"
    member_lib.write_text(
        "mod tests {\n    #[test]\n    fn member_test() {}\n}\n", encoding="utf-8"
    )
    stray = repo / "tests" / "stray.rs"
    stray.write_text("#[test]\nfn stray_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("tests::member_test") == (member_lib,)
    assert "stray_test" not in index


def test_package_with_only_an_example_does_not_fall_back(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[example]]\nname = "demo"\npath = "examples/demo.rs"\n',
        encoding="utf-8",
    )
    (repo / "examples").mkdir()
    (repo / "examples" / "demo.rs").write_text("fn main() {}\n", encoding="utf-8")
    hidden = repo / "src" / "hidden.rs"
    hidden.write_text("#[test]\nfn hidden_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "hidden::hidden_test" not in index


def test_workspace_exclude_glob_does_not_cross_directories(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["crates/**"]\nexclude = ["crates/*"]\n',
        encoding="utf-8",
    )
    excluded = repo / "crates" / "fixture"
    (excluded / "src").mkdir(parents=True)
    (excluded / "Cargo.toml").write_text(
        '[package]\nname = "excluded"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    (excluded / "src" / "lib.rs").write_text(
        "mod tests {\n    #[test]\n    fn excluded_test() {}\n}\n",
        encoding="utf-8",
    )
    included = repo / "crates" / "tools" / "cli"
    (included / "src").mkdir(parents=True)
    (included / "Cargo.toml").write_text(
        '[package]\nname = "included"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    included_lib = included / "src" / "lib.rs"
    included_lib.write_text(
        "mod tests {\n    #[test]\n    fn included_test() {}\n}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("tests::included_test") == (included_lib,)
    assert "tests::excluded_test" not in index


def test_pathless_explicit_test_target_is_inferred(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nautotests = false\n\n'
        '[[test]]\nname = "contract"\n',
        encoding="utf-8",
    )
    contract = repo / "tests" / "contract.rs"
    contract.write_text("#[test]\nfn contract_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("contract_test") == (contract,)


def test_disabled_automatic_bin_target_is_filtered(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[bin]]\nname = "fixture"\npath = "src/main.rs"\ntest = false\n',
        encoding="utf-8",
    )
    main = repo / "src" / "main.rs"
    main.write_text("#[test]\nfn default_bin_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "default_bin_test" not in index


def test_item_level_cfg_not_test_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "src" / "lib.rs").write_text("mod cfg_tests;\n", encoding="utf-8")
    cfg_tests = repo / "src" / "cfg_tests.rs"
    cfg_tests.write_text(
        "#[cfg(test)]\n#[test]\nfn included_test() {}\n\n"
        "#[cfg(not(test))]\n#[test]\nfn hidden_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert index.get("cfg_tests::included_test") == (cfg_tests,)
    assert "cfg_tests::hidden_test" not in index


def test_virtual_workspace_src_file_does_not_fall_back(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["member"]\n', encoding="utf-8"
    )
    member = repo / "member"
    (member / "src").mkdir(parents=True)
    (member / "Cargo.toml").write_text(
        '[package]\nname = "member"\nversion = "0.1.0"\n', encoding="utf-8"
    )
    (member / "src" / "lib.rs").write_text("pub fn member() {}\n", encoding="utf-8")
    orphan = repo / "src" / "orphan.rs"
    orphan.write_text("#[test]\nfn phantom() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "orphan::phantom" not in index


def test_lib_harness_false_is_not_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[lib]\npath = "src/lib.rs"\nharness = false\n',
        encoding="utf-8",
    )
    lib = repo / "src" / "lib.rs"
    lib.write_text("#[test]\nfn hidden_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "hidden_test" not in index


def test_test_enabled_example_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[example]]\nname = "demo"\npath = "examples/demo.rs"\ntest = true\n',
        encoding="utf-8",
    )
    demo = repo / "examples" / "demo.rs"
    demo.parent.mkdir()
    demo.write_text("fn main() {}\n\n#[test]\nfn example_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("example_test") == (demo,)


def test_explicit_lib_table_overrides_autolib_false(tmp_path: Path) -> None:
    # An explicit [lib] section is a target even without a path, and Cargo
    # builds the conventional src/lib.rs even when autolib = false.
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nautolib = false\n\n'
        '[lib]\nname = "fixture"\n',
        encoding="utf-8",
    )
    lib = repo / "src" / "lib.rs"
    lib.write_text("#[test]\nfn lib_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("lib_test") == (lib,)


def test_build_script_only_package_does_not_fall_back(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\nbuild = "build.rs"\n',
        encoding="utf-8",
    )
    (repo / "build.rs").write_text("fn main() {}\n", encoding="utf-8")
    orphan = repo / "src" / "orphan.rs"
    orphan.write_text("#[test]\nfn phantom() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "orphan::phantom" not in index


def test_default_example_is_not_indexed(tmp_path: Path) -> None:
    # Cargo examples default to test = false; `cargo test`/nextest do not run
    # their #[test] functions unless the target opts in.
    repo = build_repo(tmp_path)
    demo = repo / "examples" / "demo.rs"
    demo.parent.mkdir()
    demo.write_text("fn main() {}\n\n#[test]\nfn example_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "example_test" not in index


def test_pathless_example_infers_nested_main(tmp_path: Path) -> None:
    # Cargo infers examples/<name>/main.rs for a pathless [[example]].
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[example]]\nname = "demo"\ntest = true\n',
        encoding="utf-8",
    )
    demo = repo / "examples" / "demo" / "main.rs"
    demo.parent.mkdir(parents=True)
    demo.write_text("fn main() {}\n\n#[test]\nfn example_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert index.get("example_test") == (demo,)


def test_multiline_attribute_with_braces_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\n"
        "#[marker {\n"
        "    key = 1\n"
        "}]\n"
        "fn attributed_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::attributed_test" in index


def test_multiline_attribute_with_a_brace_in_a_string_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\n"
        "#[should_panic(\n"
        '    expected = "boom {"\n'
        ")]\n"
        "fn attributed_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::attributed_test" in index


def test_multiline_attribute_closing_on_the_fn_line_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\n"
        "#[should_panic(\n"
        '    expected = "boom"\n'
        ")] fn attributed_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::attributed_test" in index


def test_long_multiline_attribute_is_indexed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    interior = "".join(f"    key{index} = {index},\n" for index in range(70))
    helpers.write_text(
        "#[test]\n" f"#[marker {{\n{interior}}}]\n" "fn attributed_test() {}\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::attributed_test" in index


def test_module_path_uses_explicit_binary_target_names(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "fixture"\nversion = "0.1.0"\n\n'
        '[[bin]]\nname = "server"\npath = "./src/main.rs"\n\n'
        '[[bin]]\nname = "renamed-tool"\npath = "src/bin/tool.rs"\n\n'
        '[[bin]]\nname = "directory-tool"\npath = "src/bin/tool/main.rs"\n',
        encoding="utf-8",
    )
    assert model_impact._module_path(repo / "src" / "main.rs", repo) == ("server",)
    assert model_impact._module_path(repo / "src" / "bin" / "tool.rs", repo) == (
        "renamed_tool",
    )
    assert model_impact._module_path(repo / "src" / "bin" / "tool" / "main.rs", repo) == (
        "directory_tool",
    )
    assert model_impact._module_path(repo / "src" / "bin" / "tool" / "helper.rs", repo) == (
        "directory_tool",
        "helper",
    )


def test_test_attribute_does_not_cross_a_same_line_item_boundary(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text(
        "#[test]\nfn actual_test() {} fn helper() { assert!(true); }\n",
        encoding="utf-8",
    )
    index = model_impact.test_index(repo)
    assert "helpers::actual_test" in index
    assert "helpers::helper" not in index


def test_attribute_after_a_same_line_item_still_binds_forward(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text("fn helper() {} #[test] fn actual_test() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "helpers::actual_test" in index
    assert "helpers::helper" not in index


def test_two_functions_on_one_line_bind_attributes_separately(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    helpers = repo / "src" / "helpers.rs"
    helpers.write_text("#[test] fn actual_test() {} fn helper() {}\n", encoding="utf-8")
    index = model_impact.test_index(repo)
    assert "helpers::actual_test" in index
    assert "helpers::helper" not in index


def _two_module_demo(repo: Path) -> Path:
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        "pub fn mapped_fn() -> u32 {\n    1\n}\n\n"
        "#[cfg(test)]\nmod other {\n    #[test]\n    fn demo_test() {}\n}\n\n"
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn demo_test() {\n"
        "        assert_eq!(super::mapped_fn(), 1);\n    }\n}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "two modules with the same test name")
    return demo


def test_same_named_test_in_another_module_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = _two_module_demo(repo)
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1)
    demo.write_text(
        text.replace(
            "mod other {\n    #[test]\n    fn demo_test() {}",
            "mod other {\n    #[test]\n    fn demo_test() {\n        let _ = 1;\n    }",
        ),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_mapped_test_body_is_compared_in_its_own_module(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = _two_module_demo(repo)
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1)
    demo.write_text(
        text.replace(
            "assert_eq!(super::mapped_fn(), 1);",
            "assert_eq!(super::mapped_fn(), 2);",
        ),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_missing_z3_proof_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(z3='["z3_proof_missing"]'))
    report = run_check(repo)
    assert any("is not defined in tests/verification/z3.rs" in error for error in report.errors)


def test_z3_proof_strength_requires_every_test(tmp_path: Path) -> None:
    manifest = _manifest().replace(
        'model_only = ["z3_proof_demo"]', "model_only = []"
    )
    repo = build_repo(tmp_path, manifest)
    report = run_check(repo)
    assert any(
        "z3-proof-strength: missing classification for 'z3_proof_demo'" in error
        for error in report.errors
    )


def test_z3_proof_strength_detects_qualified_functions(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "fn z3_proof_demo() {}\npub async fn z3_proof_async() {}\n",
        encoding="utf-8",
    )
    report = run_check(repo)
    assert any(
        "z3-proof-strength: missing classification for 'z3_proof_async'" in error
        for error in report.errors
    )


def test_z3_proof_strength_detects_same_line_attribute(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "#[test] fn z3_proof_inline() {}\nfn z3_proof_demo() {}\n",
        encoding="utf-8",
    )
    report = run_check(repo)
    assert any(
        "z3-proof-strength: missing classification for 'z3_proof_inline'" in error
        for error in report.errors
    )


def test_z3_proof_strength_ignores_comments_and_literals(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "/* fn z3_proof_comment_fake() {} */\n"
        'const S: &str = "fn z3_proof_literal_fake() {}";\n'
        "fn z3_proof_demo() {}\n",
        encoding="utf-8",
    )
    report = run_check(repo)
    assert report.errors == [], report.errors


def test_z3_summary_total_must_match_the_source(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    manifest = _manifest().replace(
        'model_only = ["z3_proof_demo"]',
        'model_only = ["z3_proof_demo", "z3_verified_properties_summary"]',
    )
    (repo / "docs" / "specs" / "verification-manifest.toml").write_text(
        manifest, encoding="utf-8"
    )
    (repo / "tests" / "verification" / "z3.rs").write_text(
        "fn z3_proof_demo() {}\n"
        'fn z3_verified_properties_summary() {\n'
        '    println!("Total: 99 non-summary Z3 tests");\n'
        "}\n",
        encoding="utf-8",
    )
    report = run_check(repo)
    assert any(
        "summary says 99 non-summary Z3 tests, the file has 1" in error
        for error in report.errors
    )


def test_z3_proof_strength_rejects_unknown_test(tmp_path: Path) -> None:
    manifest = _manifest().replace(
        'model_only = ["z3_proof_demo"]',
        'model_only = ["z3_proof_demo", "z3_proof_ghost"]',
    )
    repo = build_repo(tmp_path, manifest)
    report = run_check(repo)
    assert any(
        "z3-proof-strength: unknown Z3 test 'z3_proof_ghost'" in error
        for error in report.errors
    )


def test_z3_proof_strength_rejects_duplicate_classification(tmp_path: Path) -> None:
    manifest = _manifest().replace(
        "witness_only = []", 'witness_only = ["z3_proof_demo"]'
    )
    repo = build_repo(tmp_path, manifest)
    report = run_check(repo)
    assert any(
        "z3-proof-strength: duplicate classification for z3_proof_demo" in error
        for error in report.errors
    )


def test_z3_proof_strength_rejects_unknown_strength() -> None:
    manifest = _manifest().replace(
        "witness_only = []", 'not_a_strength = ["z3_proof_demo"]'
    )
    with pytest.raises(model_impact.ManifestError, match="unknown keys"):
        model_impact.parse_manifest_text(manifest)


def test_z3_proof_strength_table_is_required(tmp_path: Path) -> None:
    manifest = _manifest().replace(
        "[z3_proof_strength]\n"
        "code_linked = []\n"
        'model_only = ["z3_proof_demo"]\n'
        "witness_only = []\n"
        "tautology = []\n",
        "",
    )
    repo = build_repo(tmp_path, manifest)
    report = run_check(repo)
    assert any(
        "missing [z3_proof_strength] classification table" in error
        for error in report.errors
    )


def test_code_linked_proof_must_be_mapped_to_a_component(tmp_path: Path) -> None:
    manifest = _manifest(z3="[]").replace(
        "code_linked = []", 'code_linked = ["z3_proof_demo"]'
    ).replace('model_only = ["z3_proof_demo"]', "model_only = []")
    repo = build_repo(tmp_path, manifest)
    report = run_check(repo)
    assert any(
        "code_linked proof 'z3_proof_demo' must be mapped" in error
        for error in report.errors
    )


def test_unregistered_tla_check_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "scripts" / "verification" / "verify-tla.sh").write_text(
        '#!/bin/bash\nSPECS=(\n    "Other"\n)\n', encoding="utf-8"
    )
    report = run_check(repo)
    assert any("is not registered in scripts/verification/verify-tla.sh" in error for error in report.errors)


# --- check: stale residual review fails ------------------------------------


def test_modeled_component_without_artifacts_fails(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(specs="[]", kani="[]", z3="[]", tests="[]"))
    assert any("requires a mapped verification artifact" in error for error in run_check(repo).errors)


def test_stale_residual_review_by_fails(tmp_path: Path) -> None:
    residual = (
        '{ id = "gap", description = "known gap", '
        f'review_by = "{PAST}" }}'
    )
    repo = build_repo(tmp_path, _manifest(residual=residual))
    report = run_check(repo)
    assert any("review_by" in error and "has expired" in error for error in report.errors)


def test_missing_alignment_document_fails_check(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / model_impact.DIVERGENCES_REL).unlink()
    assert any("cannot read" in error for error in run_check(repo).errors)


def test_deletion_inside_mapped_symbol_is_flagged(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", ""), encoding="utf-8")
    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_change_outside_the_mapped_symbols_of_a_scoped_path_is_not_impact(
    tmp_path: Path,
) -> None:
    # `src/demo.rs` lists `mapped_fn`, so only that symbol's range counts;
    # `src/other.rs` lists none, so any edit to it still counts (#821).
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8") + "\npub fn unmapped_helper() -> u32 {\n    3\n}\n",
        encoding="utf-8",
    )
    assert run_affected(repo).impacts == ()

    other = repo / "src" / "other.rs"
    other.write_text("pub fn other() -> u8 {\n    1\n}\n", encoding="utf-8")
    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]
    assert report.impacts[0].reasons == ("src/other.rs (mapped path)",)


def test_unmodeled_component_test_update_satisfies_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path, _manifest(status="unmodeled"))
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8")
    demo.write_text(
        text.replace("    1\n", "    2\n").replace(
            "assert_eq!(super::mapped_fn(), 1);",
            "assert_eq!(super::mapped_fn(), 2);",
        ),
        encoding="utf-8",
    )
    report = run_affected(repo)
    assert report.drifted == ()
    assert report.impacts[0].verification_updated is True


# --- check: symbol regex is advisory ---------------------------------------


def test_unknown_symbol_warns_but_does_not_fail(tmp_path: Path) -> None:
    repo = build_repo(
        tmp_path,
        _manifest().replace("mapped_fn", "not_a_symbol"),
    )
    report = run_check(repo)
    assert report.errors == [], report.errors
    assert any("advisory" in warning for warning in report.warnings)


def test_untracked_mapped_path_is_flagged(tmp_path: Path) -> None:
    manifest = _manifest().replace('"src/other.rs"', '"src/new.rs"').replace(
        "src/demo.rs::mapped_fn", "src/new.rs::new_fn"
    )
    repo = build_repo(tmp_path, manifest)
    (repo / "src" / "new.rs").write_text("pub fn new_fn() {}\n", encoding="utf-8")
    report = run_affected(repo)
    assert any("new or untracked" in reason for reason in report.impacts[0].reasons)


# --- affected: mapped symbol drift -----------------------------------------


TYPE_ITEMS = (
    "\ntrait Earlier { type Mapped; }\n"
    "\npub trait Shape {\n    type Mapped;\n}\n"
    "\nconst TABLE: &[u8] = &[\n    1,\n    2,\n];\n"
    "\n/// Mapped wire type.\n"
    "#[cfg_attr(\n    test,\n    derive(Debug)\n)]\n"
    "#[derive(Clone)]\n"
    "pub struct Mapped {\n    pub field: u32,\n}\n"
    "\npub struct Wrapper(u32);\n"
    "pub struct Unmapped {\n    pub field: u32,\n}\n"
    "\npub const LIMIT: usize = 64;\n"
    "\nimpl Default for Mapped {\n    fn default() -> Self {\n        Self { field: 1 }\n    }\n}\n"
    "\nimpl Mapped {\n    pub fn get(&self) -> u32 {\n        self.field\n    }\n}\n"
    "\nimpl Default for Unmapped {\n    fn default() -> Self {\n        Self { field: 2 }\n    }\n}\n"
    "\npub const WIDE: usize = if cfg!(test) {\n    128\n} else {\n    64\n};\n"
    "\nimpl<T>\n    From<T> for Mapped\nwhere\n    T: Into<u32>,\n{\n"
    "    fn from(value: T) -> Self {\n        Self { field: value.into() }\n    }\n}\n"
    "\nimpl<T: Into<Vec<u8>>> From<T>\n    for Unmapped\n{\n"
    "    fn from(_: T) -> Self {\n        Self { field: 5 }\n    }\n}\n"
    "\nimpl<F: Fn() -> u32> Mapped {\n    fn hold(&self) -> u32 {\n        7\n    }\n}\n"
    "\nimpl Sized2<{ 1 + 1 }> for Mapped {\n    fn size(&self) -> usize {\n        9\n    }\n}\n"
    "\nstatic mut COUNTER: u32 = 0;\n"
)


def _type_symbol_repo(tmp_path: Path) -> Path:
    """A repository whose `src/demo.rs` maps type and constant items (#912)."""
    manifest = _manifest().replace(
        'symbols = ["src/demo.rs::mapped_fn"]',
        'symbols = ["src/demo.rs::mapped_fn", "src/demo.rs::Mapped", '
        '"src/demo.rs::Wrapper", "src/demo.rs::LIMIT", "src/demo.rs::WIDE", '
        '"src/demo.rs::COUNTER"]',
    )
    repo = build_repo(tmp_path, manifest)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8") + TYPE_ITEMS, encoding="utf-8")
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "add type items")
    return repo


def _edit_demo(repo: Path, old: str, new: str) -> model_impact.ImpactReport:
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8")
    assert text.count(old) == 1, old
    demo.write_text(text.replace(old, new), encoding="utf-8")
    return run_affected(repo)


def test_item_span_covers_outer_attributes_and_stops_at_the_item() -> None:
    lines = TYPE_ITEMS.split("\n")
    mapped = model_impact._item_range_text(TYPE_ITEMS, "Mapped")
    assert mapped is not None
    assert lines[mapped[0] - 1] == "#[cfg_attr("
    assert lines[mapped[1] - 1] == "}"
    wrapper = model_impact._item_range_text(TYPE_ITEMS, "Wrapper")
    assert wrapper is not None
    assert wrapper[0] == wrapper[1]
    assert lines[wrapper[0] - 1] == "pub struct Wrapper(u32);"
    limit = model_impact._item_range_text(TYPE_ITEMS, "LIMIT")
    assert limit is not None and lines[limit[0] - 1] == "pub const LIMIT: usize = 64;"
    # A function of the same name wins, as it did before type symbols.
    assert model_impact._symbol_range_text(
        "pub struct Twin;\nfn Twin() {\n}\n", "Twin"
    ) == (2, 3)


@pytest.mark.parametrize(
    ("old", "new", "symbol"),
    [
        ("    pub field: u32,\n}\n\npub struct Wrapper", "    pub field: u64,\n}\n\npub struct Wrapper", "Mapped"),
        ("#[derive(Clone)]", "#[derive(Clone, Copy)]", "Mapped"),
        ("    derive(Debug)", "    derive(Debug, Default)", "Mapped"),
        ("pub struct Wrapper(u32);", "pub struct Wrapper(u64);", "Wrapper"),
        ("LIMIT: usize = 64;", "LIMIT: usize = 65;", "LIMIT"),
        # A type symbol covers its trait and inherent `impl` blocks.
        ("Self { field: 1 }", "Self { field: 3 }", "Mapped"),
        ("        self.field\n", "        self.field + 1\n", "Mapped"),
        # A value item's span runs past a block in its initializer.
        ("} else {\n    64\n};", "} else {\n    32\n};", "WIDE"),
        # An `impl` header split across lines, with generics and a `where`.
        ("Self { field: value.into() }", "Self { field: value.into() + 1 }", "Mapped"),
        # A `->` in a generic bound is not a closing `>`.
        ("        7\n", "        8\n", "Mapped"),
        # Braces in a const generic argument do not open or close the body.
        ("        9\n", "        10\n", "Mapped"),
        ("static mut COUNTER: u32 = 0;", "static mut COUNTER: u32 = 1;", "COUNTER"),
    ],
)
def test_a_changed_mapped_type_item_is_impact(
    tmp_path: Path, old: str, new: str, symbol: str
) -> None:
    report = _edit_demo(_type_symbol_repo(tmp_path), old, new)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]
    assert report.impacts[0].reasons == (f"src/demo.rs ({symbol})",)


@pytest.mark.parametrize(
    ("old", "new"),
    [
        # An unmapped item beside the mapped ones.
        ("pub struct Unmapped {\n    pub field: u32,", "pub struct Unmapped {\n    pub field: u64,"),
        # The preceding item's array literal is not the mapped item's attribute.
        ("    1,\n    2,\n];", "    1,\n    3,\n];"),
        # A doc comment on a mapped item is not code.
        ("/// Mapped wire type.", "/// The mapped wire type."),
        # An `impl` block for an unmapped type whose name contains the mapped one.
        ("Self { field: 2 }", "Self { field: 4 }"),
        # A split-header `impl` for that unmapped type.
        ("Self { field: 5 }", "Self { field: 6 }"),
    ],
)
def test_a_change_beside_a_mapped_type_item_is_not_impact(
    tmp_path: Path, old: str, new: str
) -> None:
    assert _edit_demo(_type_symbol_repo(tmp_path), old, new).impacts == ()


def test_mapped_symbol_change_without_update_is_flagged(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")

    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.impacts] == ["demo"]
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]
    impact = report.impacts[0]
    assert impact.verification_updated is False
    assert "./scripts/verification/verify-tla.sh Demo" in impact.commands
    assert "cargo kani --harness proof_demo" in impact.commands
    assert "cargo test --features z3-verification --test verification z3" in impact.commands
    assert "MISSING" in model_impact.format_impact(report)



# --- affected: comment-only edits to mapped code (#821) ---------------------


@pytest.mark.parametrize(
    "replacement",
    [
        "    // why the value is one\n    1\n",
        "    /* why the value\n       is one */ 1\n",
        "    1 // why the value is one\n",
        "\n    1\n\n",
    ],
    ids=["line-comment", "block-comment", "trailing-comment", "whitespace"],
)
def test_comment_only_edit_inside_a_mapped_symbol_is_not_impact(
    tmp_path: Path, replacement: str
) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", replacement, 1), encoding="utf-8"
    )
    assert run_affected(repo).impacts == ()


def test_doc_comment_edit_on_a_mapped_symbol_is_not_impact(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        "/// Returns the demo value.\n" + demo.read_text(encoding="utf-8"), encoding="utf-8"
    )
    assert run_affected(repo).impacts == ()


def test_comment_only_edit_to_a_whole_file_mapping_is_not_impact(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    other = repo / "src" / "other.rs"
    other.write_text("/// Does nothing.\npub fn other() {} // yet\n", encoding="utf-8")
    assert run_affected(repo).impacts == ()


@pytest.mark.parametrize(
    ("path", "old", "new"),
    [
        ("src/demo.rs", "    1\n", "    // still one\n    2\n"),
        ("src/demo.rs", "pub fn mapped_fn() -> u32 {", "pub(crate) fn mapped_fn() -> u32 {"),
        ("src/other.rs", "pub fn other() {}", "/// Doc.\npub fn other() { let _ = 1; }"),
        ("src/other.rs", "pub fn other() {}", 'pub fn other() { let _ = "a"; }'),
    ],
    ids=["code-with-comment", "signature", "whole-file-code", "whole-file-literal"],
)
def test_a_code_edit_next_to_a_comment_is_still_impact(
    tmp_path: Path, path: str, old: str, new: str
) -> None:
    repo = build_repo(tmp_path)
    target = repo / path
    target.write_text(
        target.read_text(encoding="utf-8").replace(old, new, 1), encoding="utf-8"
    )
    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]



def _commit_demo(repo: Path, text: str) -> Path:
    demo = repo / "src" / "demo.rs"
    demo.write_text(text, encoding="utf-8")
    _git(repo, "commit", "-qam", "demo baseline")
    return demo


def _drifted(repo: Path) -> list[str]:
    return [impact.component.component_id for impact in run_affected(repo).drifted]


def test_a_comment_edit_does_not_hide_a_new_same_named_definition(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    // one\n    1\n", 1)
    demo.write_text(
        text + "\nstruct Shadow;\nimpl Shadow {\n    fn mapped_fn() -> u32 {\n        2\n    }\n}\n",
        encoding="utf-8",
    )
    assert _drifted(repo) == ["demo"]


def test_whitespace_that_changes_tokens_is_impact(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    original = (repo / "src" / "demo.rs").read_text(encoding="utf-8")
    demo = _commit_demo(repo, original.replace("    1\n", "    u32::from(a() && b())\n", 1))
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("a() && b()", "a() & &b()"), encoding="utf-8"
    )
    assert _drifted(repo) == ["demo"]


def test_a_string_spanning_into_the_fn_line_does_not_hide_a_body_edit(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    original = (repo / "src" / "demo.rs").read_text(encoding="utf-8")
    demo = _commit_demo(
        repo,
        original.replace(
            "pub fn mapped_fn() -> u32 {", 'const S: &str = "a\n/*"; pub fn mapped_fn() -> u32 {', 1
        ),
    )
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1), encoding="utf-8"
    )
    assert _drifted(repo) == ["demo"]


def test_a_string_after_an_escaped_quote_char_is_compared(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    original = (repo / "src" / "demo.rs").read_text(encoding="utf-8")
    demo = _commit_demo(
        repo,
        original.replace(
            "    1\n",
            "    let _ = matches!('x', '\\''|'\"'); let _ = \"http://localhost:8080\";\n    1\n",
            1,
        ),
    )
    # Misreading the escaped quote turns the URL's `//` into a comment.
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(":8080", ":9090"), encoding="utf-8"
    )
    assert _drifted(repo) == ["demo"]


def test_a_changed_literal_in_a_whole_file_mapping_is_impact(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    other = repo / "src" / "other.rs"
    other.write_text('pub fn other() { let _ = "a"; }\n', encoding="utf-8")
    _git(repo, "commit", "-qam", "other baseline")
    other.write_text('pub fn other() { let _ = "b"; }\n', encoding="utf-8")
    assert _drifted(repo) == ["demo"]


def test_an_unreadable_whole_file_mapping_fails_closed(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    other = repo / "src" / "other.rs"
    other.unlink()
    other.symlink_to(repo / "src" / "missing-target.rs")
    assert _drifted(repo) == ["demo"]

def test_a_changed_string_literal_in_a_mapped_symbol_is_impact(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace("    1\n", '    let _ = "a";\n    1\n', 1)
    demo.write_text(text, encoding="utf-8")
    _git(repo, "commit", "-qam", "literal baseline")
    demo.write_text(text.replace('"a"', '"b"'), encoding="utf-8")
    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]

def test_test_only_change_does_not_trigger_symbol_drift(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "assert_eq!(super::mapped_fn(), 1);",
            "assert_eq!(super::mapped_fn(), 1);\n        assert!(true);",
        ),
        encoding="utf-8",
    )
    report = run_affected(repo)
    assert report.impacts == ()
    assert report.drifted == ()


@pytest.mark.parametrize(
    "body",
    [
        '    let marker = "}";\n    do_work();\n',
        "    let marker = '}';\n    do_work();\n",
        "    let marker = 1; // }\n    do_work();\n",
        "    /* } */\n    do_work();\n",
        '    let marker = r#"}"#;\n    do_work();\n',
        '    let marker = cr#"a" } b"#;\n    do_work();\n',
        "    /* outer /* } */ still */\n    do_work();\n",
        "    fn inner<'a>(value: &'a u8) -> &'a u8 { value }\n    do_work();\n",
        "    let quote = matches!(c, '\\''|'\"'); let marker = \"}\";\n    do_work();\n",
    ],
    ids=[
        "string",
        "char",
        "line-comment",
        "block-comment",
        "raw-string",
        "c-raw-string",
        "nested-comment",
        "lifetime",
        "escaped-quote-char",
    ],
)
def test_fn_range_ignores_braces_in_literals_and_comments(body: str) -> None:
    text = f"fn mapped_fn() {{\n{body}}}\n"
    assert model_impact._fn_range_text(text, "mapped_fn") == (1, 4)


def test_string_brace_does_not_hide_a_later_mapped_change(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "pub fn mapped_fn() -> u32 {\n    1\n}",
            'pub fn mapped_fn() -> u32 {\n    let marker = "}";\n    1\n}',
        ),
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "add string brace")
    demo.write_text(
        demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8"
    )

    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_changed_path_without_symbol_mapping_is_flagged(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    (repo / "src" / "other.rs").write_text("pub fn other() { let _ = 1; }\n", encoding="utf-8")
    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]
    assert any("mapped path" in reason for reason in report.impacts[0].reasons)


def test_active_waiver_suppresses_drift(tmp_path: Path) -> None:
    waiver = (
        "[[waiver]]\n"
        'component = "demo"\n'
        'reason = "fixture approval"\n'
        'approver = "named-maintainer"\n'
        f'expires = "{FUTURE}"\n'
    )
    repo = build_repo(tmp_path, _manifest(waiver=waiver))
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")

    report = run_affected(repo)
    assert report.drifted == ()
    assert report.impacts[0].waiver is not None
    assert "waived by named-maintainer" in model_impact.format_impact(report)



def _waiver_entry(expires: dt.date, issue: str = "") -> str:
    return (
        "[[waiver]]\n"
        'component = "demo"\n'
        'reason = "fixture approval"\n'
        'approver = "named-maintainer"\n'
        f'expires = "{expires.isoformat()}"\n'
        f"{issue}"
    )


@pytest.mark.parametrize("days", [0, 10, 14])
def test_waiver_near_expiry_without_an_issue_fails_check(tmp_path: Path, days: int) -> None:
    waiver = _waiver_entry(TODAY + dt.timedelta(days=days))
    report = run_check(build_repo(tmp_path, _manifest(waiver=waiver)))
    assert any("within 14 days" in error for error in report.errors), report.errors


def test_waiver_near_expiry_with_an_issue_passes_check(tmp_path: Path) -> None:
    waiver = _waiver_entry(TODAY + dt.timedelta(days=10), "issue = 879\n")
    report = run_check(build_repo(tmp_path, _manifest(waiver=waiver)))
    assert report.errors == [], report.errors


def test_waiver_beyond_the_triage_window_passes_check(tmp_path: Path) -> None:
    waiver = _waiver_entry(TODAY + dt.timedelta(days=15))
    report = run_check(build_repo(tmp_path, _manifest(waiver=waiver)))
    assert report.errors == [], report.errors


@pytest.mark.parametrize("issue", ['issue = "879"\n', "issue = 0\n", "issue = true\n"])
def test_waiver_issue_must_be_a_positive_number(issue: str) -> None:
    waiver = _waiver_entry(TODAY + dt.timedelta(days=30), issue)
    with pytest.raises(model_impact.ManifestError, match="positive issue number"):
        model_impact.parse_manifest_text(_manifest(waiver=waiver))

def test_expired_waiver_does_not_suppress_drift(tmp_path: Path) -> None:
    waiver = (
        "[[waiver]]\n"
        'component = "demo"\n'
        'reason = "fixture approval"\n'
        'approver = "named-maintainer"\n'
        f'expires = "{PAST}"\n'
    )
    repo = build_repo(tmp_path, _manifest(waiver=waiver))
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")

    report = run_affected(repo)
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_spec_update_in_same_diff_satisfies_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    spec = repo / "specs" / "tla" / "Demo.tla"
    spec.write_text(spec.read_text(encoding="utf-8") + "\nVARIABLE reviewed\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


@pytest.mark.parametrize(
    "suffix",
    ["\n\\* comment-only touch\n", "\n(* comment-only touch *)\n", "\n\n   \n"],
    ids=["line-comment", "block-comment", "whitespace"],
)
def test_comment_only_spec_update_does_not_satisfy_gate(tmp_path: Path, suffix: str) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    spec = repo / "specs" / "tla" / "Demo.tla"
    spec.write_text(spec.read_text(encoding="utf-8") + suffix, encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


@pytest.mark.parametrize("body", ["\\* only a comment\n", "\n\n   \n"])
def test_new_comment_only_spec_does_not_satisfy_gate(tmp_path: Path, body: str) -> None:
    manifest = _manifest(specs='["specs/tla/Demo.tla", "specs/tla/New.tla"]')
    repo = build_repo(tmp_path, manifest)
    (repo / "specs" / "tla" / "New.tla").write_text(body, encoding="utf-8")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_new_substantive_spec_satisfies_gate(tmp_path: Path) -> None:
    manifest = _manifest(specs='["specs/tla/Demo.tla", "specs/tla/New.tla"]')
    repo = build_repo(tmp_path, manifest)
    (repo / "specs" / "tla" / "New.tla").write_text(
        "---- MODULE New ----\nVARIABLE ticks\n====\n", encoding="utf-8"
    )
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_internal_whitespace_spec_update_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    spec = repo / "specs" / "tla" / "Demo.tla"
    spec.write_text("---- MODULE Demo ----\nVARIABLE reviewed\n====\n", encoding="utf-8")
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "add variable")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    spec.write_text("---- MODULE Demo ----\nVARIABLE    reviewed\n====\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


# --- affected: repository prefix under a subdirectory root ------------------


def test_comment_only_spec_update_under_a_subdirectory_root_does_not_satisfy_gate(
    tmp_path: Path,
) -> None:
    repo = build_repo(tmp_path, subdir="nested")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    spec = repo / "specs" / "tla" / "Demo.tla"
    spec.write_text(spec.read_text(encoding="utf-8") + "\n\\* comment-only touch\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_substantive_spec_update_under_a_subdirectory_root_satisfies_gate(
    tmp_path: Path,
) -> None:
    repo = build_repo(tmp_path, subdir="nested")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    spec = repo / "specs" / "tla" / "Demo.tla"
    spec.write_text(spec.read_text(encoding="utf-8") + "\nVARIABLE reviewed\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_base_text_returns_none_only_when_the_path_is_absent_at_base(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    assert model_impact._base_text(repo, "HEAD", "src/new.rs", {}) is None
    assert "mapped_fn" in (model_impact._base_text(repo, "HEAD", "src/demo.rs", {}) or "")


def test_base_text_propagates_a_git_read_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = build_repo(tmp_path)
    real_git = model_impact._git

    def failing_show(root: Path, *args: str) -> str:
        if args and args[0] == "show":
            raise model_impact.GitError("simulated git failure")
        return real_git(root, *args)

    monkeypatch.setattr(model_impact, "_git", failing_show)
    with pytest.raises(model_impact.GitError):
        model_impact._base_text(repo, "HEAD", "src/demo.rs", {})


def test_form_feed_in_string_does_not_misalign_substance() -> None:
    text = 'fn mapped_fn() {\n    let marker = "a\fb";\n    step_one();\n    step_two(); }\n'
    changed = text.replace("step_two", "step_THREE")
    assert model_impact._fn_substance(text, "mapped_fn") != model_impact._fn_substance(
        changed, "mapped_fn"
    )


def test_substance_signature_ignores_whitespace_and_comments_but_not_literals() -> None:
    base = 'X == "a"  \\* note\n'
    same = 'X  ==  "a"\n'
    changed = 'X == "b"\n'
    assert model_impact._normalized_substance(base, "tla") == model_impact._normalized_substance(
        same, "tla"
    )
    assert model_impact._normalized_substance(base, "tla") != model_impact._normalized_substance(
        changed, "tla"
    )
    rust = 'let x = "a"; // note\n'
    rust_same = 'let  x="a";\n'
    rust_changed = 'let x = "b";\n'
    assert model_impact._normalized_substance(rust, "rust") == model_impact._normalized_substance(
        rust_same, "rust"
    )
    assert model_impact._normalized_substance(rust, "rust") != model_impact._normalized_substance(
        rust_changed, "rust"
    )
    assert model_impact._normalized_substance(
        "let x = 1.0.to_string();", "rust"
    ) == model_impact._normalized_substance("let x = 1.0 .to_string();", "rust")
    assert model_impact._normalized_substance(
        'f("a") + g();', "rust"
    ) != model_impact._normalized_substance('f() + g("a");', "rust")
    doubled = 'X == "a""b"  \\* note\n'
    assert model_impact._normalized_substance(doubled, "tla") == model_impact._normalized_substance(
        'X == "a""b"\n', "tla"
    )
    assert model_impact._normalized_substance(
        'X == "a""b"', "tla"
    ) != model_impact._normalized_substance('X == "a" "b"', "tla")


def test_comment_only_test_update_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n")
    demo.write_text(
        text.replace(
            "        assert_eq!(super::mapped_fn(), 1);",
            "        // comment-only touch\n        assert_eq!(super::mapped_fn(), 1);",
        ),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_comment_only_z3_proof_update_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    z3 = repo / "tests" / "verification" / "z3.rs"
    z3.write_text("fn z3_proof_demo() {\n}\n", encoding="utf-8")
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "multi-line proof")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    z3.write_text("fn z3_proof_demo() {\n    // comment-only touch\n}\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_new_shadow_kani_function_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    (repo / "src" / "aaa.rs").write_text("fn proof_demo() {}\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_attributed_shadow_kani_function_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    (repo / "src" / "aaa.rs").write_text(
        "#[kani::proof]\nfn proof_demo() {}\n", encoding="utf-8"
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_same_file_helper_before_test_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "#[cfg(test)]\nmod tests {\n",
            "#[cfg(test)]\nmod tests {\n    fn demo_test() {}\n",
        ),
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "add test helper")
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1)
    demo.write_text(
        text.replace("    fn demo_test() {}", "    fn demo_test() { let _ = 1; }", 1),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_comment_only_kani_proof_update_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n")
    demo.write_text(
        text.replace(
            "    assert!(true);",
            "    // comment-only touch\n    assert!(true);",
        ),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_same_file_helper_before_kani_proof_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace(
        "pub fn mapped_fn() -> u32 {\n    1\n}",
        "fn proof_demo() {}\n\npub fn mapped_fn() -> u32 {\n    1\n}",
    )
    text = text.replace("    1\n", "    2\n", 1)
    demo.write_text(
        text.replace("fn proof_demo() {}", "fn proof_demo() { let _ = 1; }", 1),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_same_file_kani_proof_body_still_counts_with_a_helper(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "pub fn mapped_fn() -> u32 {\n    1\n}",
            "fn proof_demo() {}\n\npub fn mapped_fn() -> u32 {\n    1\n}",
        ),
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "add helper before the proof")
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1)
    demo.write_text(text.replace("assert!(true);", "assert!(1 == 1);"), encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_same_line_sibling_after_kani_proof_does_not_count(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(
        demo.read_text(encoding="utf-8").replace(
            "#[kani::proof]\nfn proof_demo() {\n    assert!(true);\n}\n",
            "#[kani::proof] fn proof_demo() {} fn helper() { let _ = 0; }\n",
        ),
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "one-line proof and helper")
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n", 1)
    demo.write_text(text.replace("let _ = 0;", "let _ = 1;"), encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_substantive_kani_proof_update_satisfies_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    text = demo.read_text(encoding="utf-8").replace("    1\n", "    2\n")
    demo.write_text(text.replace("assert!(true);", "assert!(1 == 1);"), encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


def test_nested_only_z3_proof_fails_check(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    z3 = repo / "tests" / "verification" / "z3.rs"
    z3.write_text("mod helper {\n    fn z3_proof_demo() {}\n}\n", encoding="utf-8")
    report = run_check(repo)
    assert any("has no top-level definition" in error for error in report.errors)


def test_nested_same_named_z3_function_does_not_satisfy_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    z3 = repo / "tests" / "verification" / "z3.rs"
    z3.write_text(
        "mod helper {\n    fn z3_proof_demo() { let _ = 0; }\n}\n\n"
        "fn z3_proof_demo() {}\n",
        encoding="utf-8",
    )
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "nested z3 duplicate")
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    z3.write_text(
        z3.read_text(encoding="utf-8").replace("let _ = 0;", "let _ = 1;"),
        encoding="utf-8",
    )

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is False
    assert [impact.component.component_id for impact in report.drifted] == ["demo"]


def test_substantive_z3_proof_update_satisfies_gate(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    demo = repo / "src" / "demo.rs"
    demo.write_text(demo.read_text(encoding="utf-8").replace("    1\n", "    2\n"), encoding="utf-8")
    z3 = repo / "tests" / "verification" / "z3.rs"
    z3.write_text("fn z3_proof_demo() {\n    assert!(1 == 1);\n}\n", encoding="utf-8")

    report = run_affected(repo)
    assert report.impacts[0].verification_updated is True
    assert report.drifted == ()


# --- render: stable and checked --------------------------------------------


def test_render_is_stable_and_check_matches(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    manifest = model_impact.load_manifest(repo / model_impact.MANIFEST_REL)
    assert model_impact.write_render(manifest, repo) is False
    assert run_check(repo).errors == []

    docs = repo / model_impact.DIVERGENCES_REL
    docs.write_text(
        docs.read_text(encoding="utf-8").replace("| modeled |", "| stale |"),
        encoding="utf-8",
    )
    assert any("stale" in error for error in run_check(repo).errors)


def test_render_block_is_deterministic(tmp_path: Path) -> None:
    repo = build_repo(tmp_path)
    manifest = model_impact.load_manifest(repo / model_impact.MANIFEST_REL)
    first = model_impact.render_block(manifest)
    second = model_impact.render_block(manifest)
    assert first == second
    assert model_impact.BEGIN_MARKER in first
    assert model_impact.END_MARKER in first
    assert "| `demo` | modeled |" in first


# --- CLI smoke -------------------------------------------------------------


def test_cli_check_returns_zero(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    repo = build_repo(tmp_path)
    assert model_impact.main(["check", "--root", str(repo)]) == 0
    assert "model-impact check: OK" in capsys.readouterr().out


# --- repository manifest: p2p_session.rs drop scopes (#821) ----------------

REPO_ROOT = scripts_dir.parent
P2P_SESSION = "src/sessions/p2p_session.rs"
# Components whose model is the coordinated-drop protocol. Their code lives in
# the drop modules below, so `p2p_session.rs` maps only the functions that
# enter, observe, or serve a drop. A whole-file mapping made every
# `drive_frame` edit a drop-model change.
DROP_COMPONENTS = (
    "provisional-ready",
    "terminal-epoch",
    "coordinated-barrier",
    "coordinator-failover",
    "participant-split-view",
)
DROP_MODULES = (
    "src/sessions/p2p_session/removal_trust.rs",
    "src/sessions/p2p_session/coordinated_drop.rs",
    "src/sessions/p2p_session/coordinated_drop_transfer.rs",
    "src/sessions/coordinated_drop.rs",
    "src/sessions/ready_transcripts.rs",
    "src/sessions/terminal_epoch.rs",
)
# A change to how the session starts, feeds, polls, or relays a drop can affect
# every drop component.
DROP_ENTRY_POINTS = {
    "poll_remote_clients",
    "remove_player",
    "handle_event",
    "handle_event_inner",
    "coordinated_drop_may_change_confirmation",
    "coordinated_drop_full_journal_count",
}
DROP_STATE_RE = re.compile(r"\w*(?:coordinated_drop|CoordinatedDrop)\w*")
# A call (`f(`, `f::<T>(`) or a path reference (`Self::f`, passed as a value).
REFERENCE_RE = re.compile(r"\b([a-z_][a-z0-9_]*)\s*(?:\(|::\s*<)|::\s*([a-z_][a-z0-9_]*)\b")
# Names the drop modules share with unrelated code; a call to one says
# nothing about a drop. Any other drop-module function name counts.
GENERIC_DROP_NAMES = {"new", "default", "next", "record"}
# Any identifier: drop-module code can hold a session function as a bare
# item (`let f = helper;`), so callbacks match names, not only calls.
IDENTIFIER_RE = re.compile(r"\b[a-z_][a-z0-9_]*\b")
TEST_ONLY_RE = re.compile(r"#\[(?:cfg\(test\)|test|kani::proof)\]")
# Drop-relevant functions that make no drop decision, so no drop component
# maps them. Each reason must stay true.
UNMAPPED_DROP_FUNCTIONS = {
    "new": "builds the default drop state, the trace slot, and the confirmed "
    "high-water that seeds held_at (residual p2p-session-driver)",
    "drive_frame": "only passes the promised receipts to ReportedStatus, which its "
    "unit tests cover, and endpoints accept no other status (#1304; residual "
    "p2p-session-driver)",
    "activate_coordinated_drop_trace": "installs the opt-in trace recorder",
    "coordinated_drop_trace": "returns the recorded trace rows",
    "current_frame": "drop code calls the sync layer's current_frame, not this "
    "accessor; name matching cannot tell them apart",
    "now": "drop code names web_time::Instant::now, not this hot-join clock",
    "num_players": "drop code names a num_players parameter, not this accessor",
    "metrics": "drop code records counters on the metrics field, not this accessor; "
    "name matching cannot tell them apart",
    "invalidate_checksum_mismatch_from": "mapped by checksum-basis and checksum-latch",
}

# A second definition of a mapped name, which the gate never resolves to
# (it takes the first), must stay this exact forward, so editing it fails
# here. Bodies are compared as token sequences, so comments and whitespace
# do not matter.
MAPPED_NAME_FORWARDERS = {
    "poll_remote_clients": "fn poll_remote_clients(&mut self) { Self::poll_remote_clients(self) }",
}

def _production_functions(relative: str) -> list[tuple[str, tuple[int, int], str]]:
    """Return name, line span, and comment-free body of each top-level fn.

    Inline modules (tests, proofs) and `#[cfg(test)]`, `#[test]`, or
    `#[kani::proof]` functions are skipped.
    """
    text = (REPO_ROOT / relative).read_text(encoding="utf-8")
    entries, lines = model_impact._function_entries(text)
    functions = []
    for module, name, entry_line, column in entries:
        if module or model_impact._has_attribute(lines, entry_line, TEST_ONLY_RE, column):
            continue
        start, end = model_impact._span_from_line(lines, entry_line - 1)
        functions.append((name, (start, end), "\n".join(lines[start - 1 : end])))
    return functions


def _p2p_session_symbols(component_id: str) -> set[str]:
    manifest = model_impact.load_manifest(REPO_ROOT / model_impact.MANIFEST_REL)
    (component,) = [
        component
        for component in manifest.components
        if component.component_id == component_id
    ]
    assert P2P_SESSION in component.paths, component_id
    return {
        name
        for path_text, _, name in (symbol.partition("::") for symbol in component.symbols)
        if path_text == P2P_SESSION
    }


def _references(body: str) -> set[str]:
    return {call or path for call, path in REFERENCE_RE.findall(body)}


def _drop_relevant_functions() -> list[tuple[str, tuple[int, int], str]]:
    """Return each `p2p_session.rs` definition that a drop depends on.

    A definition is drop-relevant when its code names coordinated-drop state,
    references a function that the drop modules define (other than
    `GENERIC_DROP_NAMES`), or shares its name with any identifier in
    drop-module code (a call, a path, or a bare function item). Matching is by
    name: a call through a sibling module (for example `lifecycle.rs`) is not
    followed.
    """
    drop_defined = {
        name for module in DROP_MODULES for name, _, _ in _production_functions(module)
    }
    drop_only = drop_defined - GENERIC_DROP_NAMES
    session = _production_functions(P2P_SESSION)
    session_names = {name for name, _, _ in session}
    callbacks = {
        referenced
        for module in DROP_MODULES
        for _, _, body in _production_functions(module)
        for referenced in IDENTIFIER_RE.findall(body)
        if referenced in session_names and referenced not in drop_defined
    }
    relevant = []
    for name, span, body in session:
        reasons = []
        if DROP_STATE_RE.search(body):
            reasons.append("names drop state")
        if (_references(body) - {name}) & drop_only:
            reasons.append("references a drop-module function")
        if name in callbacks:
            reasons.append("is referenced from a drop module")
        if reasons:
            relevant.append((name, span, ", ".join(reasons)))
    return relevant


@pytest.mark.parametrize("component_id", DROP_COMPONENTS)
def test_drop_components_map_p2p_session_by_symbol(component_id: str) -> None:
    symbols = _p2p_session_symbols(component_id)
    assert DROP_ENTRY_POINTS <= symbols, sorted(DROP_ENTRY_POINTS - symbols)
    assert "drive_frame" not in symbols
    for name in symbols:
        assert model_impact._fn_range(REPO_ROOT / P2P_SESSION, name), name


def test_every_drop_relevant_p2p_session_function_is_mapped() -> None:
    mapped = set().union(*(_p2p_session_symbols(cid) for cid in DROP_COMPONENTS))
    relevant = _drop_relevant_functions()
    stale = set(UNMAPPED_DROP_FUNCTIONS) - {name for name, _, _ in relevant}
    assert not stale, f"allowlisted but no longer drop-relevant: {sorted(stale)}"
    path = REPO_ROOT / P2P_SESSION
    failures = []
    for name, span, reasons in relevant:
        if name in UNMAPPED_DROP_FUNCTIONS:
            continue
        if name not in mapped:
            failures.append(f"{name} (line {span[0]}; {reasons}) is not mapped")
        elif model_impact._fn_range(path, name) != span:
            # The gate resolves a symbol to the first definition of its name.
            failures.append(
                f"{name} (line {span[0]}; {reasons}) is mapped, but the gate "
                f"resolves the name to lines {model_impact._fn_range(path, name)}"
            )
    assert not failures, (
        f"drop-relevant functions in {P2P_SESSION} escape the drop components: "
        f"{failures}; map them in docs/specs/verification-manifest.toml"
    )


def test_mapped_p2p_session_names_resolve_or_forward_exactly() -> None:
    manifest = model_impact.load_manifest(REPO_ROOT / model_impact.MANIFEST_REL)
    mapped = {
        name
        for component in manifest.components
        for path_text, _, name in (symbol.partition("::") for symbol in component.symbols)
        if path_text == P2P_SESSION
    }
    path = REPO_ROOT / P2P_SESSION
    failures = []
    forwarders_seen = set()
    for name, span, body in _production_functions(P2P_SESSION):
        if name not in mapped or model_impact._fn_range(path, name) == span:
            continue
        forward = MAPPED_NAME_FORWARDERS.get(name)
        if forward is not None and model_impact.COMPARE_TOKEN_RE.findall(
            forward
        ) == model_impact.COMPARE_TOKEN_RE.findall(body):
            forwarders_seen.add(name)
            continue
        failures.append(f"{name} (line {span[0]})")
    assert not failures, (
        f"{failures} in {P2P_SESSION} share a mapped name but are not the definition "
        "the gate resolves to, nor an exact forward in MAPPED_NAME_FORWARDERS"
    )
    assert forwarders_seen == set(MAPPED_NAME_FORWARDERS), sorted(
        set(MAPPED_NAME_FORWARDERS) - forwarders_seen
    )


# --- repository manifest: p2p_session.rs relay scope (#879) ----------------

RELAY_COMPONENT = "double-failure-relay"
RELAY_MODULES = ("src/sessions/p2p_session/lifecycle.rs", "src/network/protocol/mod.rs")
RELAY_NAME_RE = re.compile(
    r"floor|relay|prune|slot_round|remote_slot_confirmed_bound|merge_peer_connect_status"
)
# Matching names that are not the relay floor round.
NOT_RELAY_FUNCTIONS = {
    "arm_reactivation_floor": "the hot-join reactivation floor",
    "prune_recv_inputs": "prunes received input history",
}
RELAY_ENTRY_POINTS = {"poll_remote_clients", "confirmed_frame", "endpoint_is_reserved"}
# Relay-relevant definitions that double-failure-relay does not map.
UNMAPPED_RELAY_FUNCTIONS = {
    "drive_frame": "its floor-round reset is pinned by "
    "test_drive_frame_resets_the_floor_round_before_reading_the_fold "
    "(residual p2p-session-driver)",
    "new": "relay code builds values with new(), not this constructor",
    "now": "relay code calls the endpoint's now(), not this method",
    "num_players": "relay code names a num_players field, not this accessor",
}


def _relay_functions() -> dict[str, str]:
    """Return each relay floor-round function with its body."""
    return {
        name: body
        for module in RELAY_MODULES
        for name, _, body in _production_functions(module)
        if RELAY_NAME_RE.search(name) and name not in NOT_RELAY_FUNCTIONS
    }


def _relay_relevant_functions() -> list[tuple[str, tuple[int, int], str]]:
    relay = _relay_functions()
    session = _production_functions(P2P_SESSION)
    session_names = {name for name, _, _ in session}
    callbacks = {
        identifier
        for body in relay.values()
        for identifier in IDENTIFIER_RE.findall(body)
        if identifier in session_names and identifier not in relay
    }
    relevant = []
    for name, span, body in session:
        reasons = []
        if (_references(body) - {name}) & set(relay):
            reasons.append("references a relay function")
        if name in callbacks:
            reasons.append("is named in relay code")
        if reasons:
            relevant.append((name, span, ", ".join(reasons)))
    return relevant


def test_relay_component_maps_p2p_session_by_symbol() -> None:
    symbols = _p2p_session_symbols(RELAY_COMPONENT)
    assert RELAY_ENTRY_POINTS <= symbols, sorted(RELAY_ENTRY_POINTS - symbols)
    assert "drive_frame" not in symbols
    assert set(NOT_RELAY_FUNCTIONS) <= {
        name for module in RELAY_MODULES for name, _, _ in _production_functions(module)
    }


def test_every_relay_relevant_p2p_session_function_is_mapped() -> None:
    mapped = _p2p_session_symbols(RELAY_COMPONENT)
    relevant = _relay_relevant_functions()
    stale = set(UNMAPPED_RELAY_FUNCTIONS) - {name for name, _, _ in relevant}
    assert not stale, f"allowlisted but no longer relay-relevant: {sorted(stale)}"
    path = REPO_ROOT / P2P_SESSION
    failures = [
        f"{name} (line {span[0]}; {reasons})"
        for name, span, reasons in relevant
        if name not in UNMAPPED_RELAY_FUNCTIONS
        and (name not in mapped or model_impact._fn_range(path, name) != span)
    ]
    assert not failures, (
        f"relay-relevant functions in {P2P_SESSION} escape {RELAY_COMPONENT}: {failures}; "
        "map them in docs/specs/verification-manifest.toml"
    )


def test_drive_frame_resets_the_floor_round_before_reading_the_fold() -> None:
    # After the poll and the propagated-disconnect fold (either can prune),
    # drive_frame must reset the floor round as a statement of its own, with
    # no early exit before it, and before it reads the confirmation fold: a
    # same-advance prune must not fold a pre-prune round floor.
    (body,) = [b for n, _, b in _production_functions(P2P_SESSION) if n == "drive_frame"]
    # The body comes from the comment- and literal-blanked structure, so a call
    # that appears only in a comment or a string cannot satisfy the pin.
    assert "//" not in body and "/*" not in body, "the pin must read comment-free source"
    reset = re.search(
        r"[;{}]\s*(self\s*\.\s*reset_floor_round_on_prune\s*\(\s*\)\s*;)", body
    )
    assert reset, "drive_frame no longer calls self.reset_floor_round_on_prune(); as a statement"
    prologue = body[: reset.start(1)]
    assert prologue.count("{") - prologue.count("}") == 1, (
        "the floor-round reset must be a top-level statement of drive_frame"
    )
    # Both earlier passes must run unconditionally: the poll as a top-level
    # statement, and the disconnect fold as a top-level statement or as the
    # whole condition of a top-level `if` (#926).
    poll = re.search(r"[;{}]\s*(self\s*\.\s*poll_remote_clients\s*\(\s*\)\s*;)", prologue)
    assert poll, "the reset must follow self.poll_remote_clients(); as a statement"
    fold_pass = re.search(
        r"[;{}]\s*(?:if\s+)?(self\s*\.\s*update_player_disconnects\s*\(\s*\))\s*[;{]",
        prologue,
    )
    assert fold_pass, (
        "the reset must follow self.update_player_disconnects() as a statement or `if` condition"
    )
    for name, match in (("poll_remote_clients", poll), ("update_player_disconnects", fold_pass)):
        before = prologue[: match.start(1)]
        assert before.count("{") - before.count("}") == 1, (
            f"{name}() must run unconditionally at the top level of drive_frame"
        )
    assert not re.search(r"\breturn\b|\?", prologue), "no early exit may precede the reset"
    fold = re.search(
        r"confirmed_frame_cache\s*\.\s*take\b|\.\s*confirmed_frame\s*\(\s*\)", body
    )
    assert fold, "drive_frame no longer reads the confirmation fold"
    assert reset.start(1) < fold.start(), "the floor-round reset must precede the fold"
