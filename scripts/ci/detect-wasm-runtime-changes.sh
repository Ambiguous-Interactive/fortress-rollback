#!/bin/bash
# Decide whether a PR / merge-queue candidate can change the WASM runtime pins.
#
# The browser session test and the wasip1 replay probe execute digest-pinned
# WASM paths. They are cheap enough for the required PR gate only when Rust,
# the replay fixture, the browser smoke crate, or their build inputs changed.
# This script compares the merge candidate against the base SHA and writes
# `wasm_runtime=true|false` to $GITHUB_OUTPUT. Every detection failure fails
# closed: a missing/unfetchable base runs the probes rather than skipping them.
#
# Environment:
#   BASE_SHA       Base commit to diff against. Empty => run the probes.
#   GITHUB_OUTPUT  File receiving the `wasm_runtime=` output (required).
#
# The file list here is the single authority for the probes' path filter; the
# workflow only invokes this script.

set -euo pipefail
IFS=$' \t\n'

base_sha="${BASE_SHA:-}"
output="${GITHUB_OUTPUT:?GITHUB_OUTPUT must be set}"

emit() {
    printf 'wasm_runtime=%s\n' "$1" >> "$output"
}

if [[ -z "$base_sha" ]]; then
    emit true
    exit 0
fi

if ! git fetch --no-tags --depth=1 origin "$base_sha"; then
    echo "::warning::Could not fetch base $base_sha; running the WASM runtime probes defensively."
    emit true
    exit 0
fi

# `*.rs` matches at any depth. The explicit fixture and smoke-crate paths keep
# non-Rust fixture inputs (manifests, captured data) in scope, and the build
# inputs cover dependency and toolchain changes that alter the compiled probe.
if git diff --quiet FETCH_HEAD HEAD -- \
    '*.rs' \
    'tests/replay-fixture/**' \
    'tests/wasm-browser-smoke/**' \
    'Cargo.toml' \
    '**/Cargo.toml' \
    'Cargo.lock' \
    'rust-toolchain.toml' \
    '.cargo/config.toml' \
    'clippy.toml' \
    '.github/actions/setup-rust-cache/**' \
    '.github/workflows/ci-wasm-runtime.yml' \
    '.github/workflows/ci-rust.yml' \
    '.github/workflows/ci-pr.yml' \
    'scripts/ci/detect-wasm-runtime-changes.sh'; then
    emit false
else
    emit true
fi
