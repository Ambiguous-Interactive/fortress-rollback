
<p align="center">
  <img src="assets/logo.svg" alt="Fortress Rollback" width="128">
</p>

# Contribution Guidelines

First and foremost: Thank you for showing interest in contributing to Fortress Rollback (a fork of GGRS)! Make sure to read the [Code of Conduct](./code-of-conduct.md).
If you have a cool example or showcase of Fortress Rollback in use, let me know so your project can be highlighted!

## Create an issue

Visit [GitHub Issues](https://github.com/wallstop/fortress-rollback/issues) to:

- Report a bug
- Request a feature

## Contribute to Fortress Rollback

Please send a [GitHub Pull Request](https://github.com/wallstop/fortress-rollback/pull/new/main) with a clear list of what you've done
(read more about [pull requests](https://docs.github.com/en/pull-requests)). When you send a pull request,
it would be great if you wrote unit- or integration tests for your changes. Please format your code via `cargo fmt` and
make sure all of your commits are atomic (one feature per commit).

Always write a clear log message for your commits. One-line messages are fine for small changes, but bigger changes should look like this:

```shell
git commit -m "prefix: brief summary of the commit

A paragraph describing what changed and its impact."
```

With the following prefixes commonly used:

- `feat`: for new features
- `fix`: for fixing a bug
- `doc`: for adding/changing documentation
- `test`: for adding/changing tests
- `chore`: for any minor code cleanups

More about the [GitHub flow](https://guides.github.com/introduction/flow/).
More about the [Conventional Commits Specification](https://www.conventionalcommits.org/en/v1.0.0/)

## Local Hooks

This project uses [prek](https://github.com/j178/prek) for fast local feedback
before commits and pushes. prek reads the standard `.pre-commit-config.yaml`,
runs the file fixers one at a time, then runs every read-only check in parallel.
CI runs exhaustive Rust, documentation, and feature-matrix checks; developers
can run those checks manually when needed.

### Setup

```bash
# Install prek (a single binary; pip is one of several installers)
pip install prek==0.6.1

# Install the git hooks managed by .pre-commit-config.yaml
prek install --hook-type pre-commit --hook-type pre-push
```

### What's Checked

The pre-commit hook is intentionally fast (<10 seconds) and file-scoped. It
validates:

- **Code formatting**: `rustfmt` for changed Rust files
- **Markdown formatting**: `rumdl` for consistent documentation
- **External links**: `lychee` in CI for cached, concurrent link checking
- **Python types**: strict mypy for every production module under `scripts/`
- **General hygiene**: Trailing whitespace, YAML/TOML syntax, merge conflicts

Slow full-repository checks such as `cargo clippy`, `cargo doc`, link
validation, and `cargo hack` are manual/CI checks rather than blocking every
commit or push.

### Running Manually

```bash
# Run fast pre-commit hooks on current changes
prek run

# Run manual full-repository hooks
prek run --hook-stage manual cargo-clippy --all-files
prek run --hook-stage manual rustdoc-links --all-files
prek run --hook-stage manual check-links --all-files
prek run --hook-stage manual cargo-hack-check --all-files
prek run --hook-stage manual check-agent-skills --all-files
prek run --hook-stage manual check-shell-portability --all-files
prek run --hook-stage manual sync-version-check --all-files
prek run --hook-stage manual check-doc-claims --all-files
prek run --hook-stage manual check-derive-bounds --all-files

# Run a specific hook
prek run rumdl --all-files

# Type-check all production Python at the supported Python 3.10 floor
mypy --config-file mypy.ini

# Run the link checker script directly
python3 scripts/docs/check-links.py --verbose

# Verify markdown code samples compile
./scripts/docs/verify-markdown-code.sh

# With verbose output for debugging
./scripts/docs/verify-markdown-code.sh --verbose

# Check a specific file
./scripts/docs/verify-markdown-code.sh docs/user-guide.md

# Check for invalid rustdoc-style code fence attributes in markdown
./scripts/docs/check-code-fence-syntax.sh

# Check a specific directory
./scripts/docs/check-code-fence-syntax.sh docs/
```

### Python Type Checker

Strict mypy 2.3.1 checks production Python under `scripts/`. Ruff and pytest continue to cover
`scripts/tests/` without requiring test annotations.
The configuration targets Python 3.10, so code accepted by the gate remains compatible with both
Python 3.10 and 3.11; keep the repository's `tomllib`/`tomli` fallback when reading TOML.

We selected the checker from a strict-mode comparison over the same 58 production files. Mypy
reported 34 diagnostics across 15 files after import-path normalization and reached zero with
narrow boundary annotations. Pyright 1.1.411 reported 495 strict errors; its warm scan took about
4.2 seconds here versus 0.2–0.4 seconds for mypy. Pyright's larger migration and second runtime did
not provide distinct enough signal to justify maintaining both tools.

### Bypassing Hooks (Emergencies Only)

```bash
git commit --no-verify -m "emergency fix"
```

Note: CI will still run these checks on pull requests

### Emergency Fix Path

A production-blocking bug may compress the normal design and review pipeline, but it does not
permit an unvalidated merge. Use this path only for a regression that blocks users and cannot wait
for the normal queue:

1. Open a pull request with the smallest fix and a regression test that fails on the pre-fix code.
2. Record in the PR why the emergency path is needed, which checks are deferred, and the rollback.
3. Run the full local tier before merge: `cargo fmt --all -- --check`, `cargo tfull`,
   `cargo test --doc`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features
   hot-join,tokio,json,sync-send --document-private-items`, and
   `python3 scripts/ci/agent-preflight.py --full --auto-fix`. The devcontainer image installs pytest and
   PyYAML for the system interpreter, so the documented command runs there. In another environment,
   when a pytest-backed check is planned, the preflight prints the `Python:` interpreter it uses,
   falls back to an activated `VIRTUAL_ENV` or the repository `.venv` only to an interpreter that can
   import pytest and PyYAML, and a missing-dependency setup fails once with a
   `python-test-environment` message. If the change is
   portability-sensitive, also run the two `wasm32-unknown-unknown` checks from the
   review-readiness skill; if it touches proofs or protocol invariants, run the deep lane.
4. Get one reviewer other than the implementer. A fast-tier self-review is not sufficient.
5. File a tracked follow-up for every deferred check or follow-up fix, and complete it before the
   next release.

Do not use `--no-verify`, a discarded exit code, or a skipped required check to make the PR green.
If the emergency path itself is used, record the exception in the PR and run the full validation
before merge.

## Release automation

Releases use the weekly conductor with manual recovery workflows:

1. The default path is **Release - Weekly Conductor**, scheduled Sunday at
   09:17 UTC. It decides whether a release is needed, prepares the reviewed
   `release/vX.Y.Z` pull request, waits for required checks, merges it alone
   through the queue, and dispatches publication with the exact merged SHA.
   The `RELEASE_AUTOMATION_ENABLED` repository variable is the kill switch;
   there is no separate shadow, prepare-only, or dry-run mode.
2. For manual recovery, run **Release - Prepare PR** from the default branch
   with `auto`, `refresh`, or an explicit bump, merge the pull request to the
   default branch, then run **Release - Publish Crate** with the exact `X.Y.Z`
   version.
3. Publication packages and checksums the crate, creates the annotated tag
   checkpoint, publishes to crates.io with the existing `CRATES_IO_TOKEN`
   secret, attests the `.crate`, and creates the GitHub release. If registry
   authentication fails, the tag can remain in place for a safe retry.

Both preparation entry points create the branch and PR with the release GitHub
App token so normal `pull_request` CI runs automatically. The conductor waits on
the exact `ci-pr.yml` and `ci-release-state.yml` workflow runs for the PR head;
it does not depend on the PR checks rollup, which excludes `workflow_dispatch`
runs. Wait, merge, and publication dispatch use `GITHUB_TOKEN`, not a preparation
fallback. Publication uses the existing `CRATES_IO_TOKEN` secret; no environment
or manual approval is required.

Both paths fail from a non-default branch. Publishing can safely rerun after a
partial failure: the workflow skips an existing crates.io version only when its
registry checksum exactly matches the newly packaged crate, and accepts an
existing tag only when it points to the selected source commit.
