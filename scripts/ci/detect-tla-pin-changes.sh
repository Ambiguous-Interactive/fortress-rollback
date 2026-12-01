#!/bin/bash
# Decide whether a PR / merge-queue candidate can change the TLA+ tools pin.
#
# The pin reconciliation calls the GitHub releases API, so it must not run on
# unrelated PRs (issue #665): a GitHub API outage would then block every merge.
# This classifier compares the merge candidate against the base SHA and writes
# `tla_pin=true|false` to $GITHUB_OUTPUT. Every detection failure fails closed:
# a missing/unfetchable base runs the reconciliation rather than skipping it.
#
# Environment:
#   BASE_SHA       Base commit to diff against. Empty => run the reconciliation.
#   GITHUB_OUTPUT  File receiving the `tla_pin=` output (required).
#
# The file list here is the single authority for the reconciliation's path
# filter; the workflow only invokes this script.

set -euo pipefail
IFS=$' \t\n'

base_sha="${BASE_SHA:-}"
output="${GITHUB_OUTPUT:?GITHUB_OUTPUT must be set}"

emit() {
    printf 'tla_pin=%s\n' "$1" >> "$output"
}

if [[ -z "$base_sha" ]]; then
    emit true
    exit 0
fi

if ! git fetch --no-tags --depth=1 origin "$base_sha"; then
    echo "::warning::Could not fetch base $base_sha; running the TLA+ pin reconciliation defensively."
    emit true
    exit 0
fi

# The pin files and every consumer of the pinned jar: the fetcher verifies the
# download, the reconciler compares it with the release metadata, and the
# devcontainer image build downloads it at image-build time.
if git diff --quiet FETCH_HEAD HEAD -- \
    '.tla-tools-version' \
    '.tla-tools-digest' \
    'scripts/verification/check-tla-tools-digest.py' \
    'scripts/verification/fetch-tla-tools.sh' \
    'scripts/verification/verify-tla.sh' \
    'scripts/tests/test_check_tla_tools_digest.py' \
    'scripts/tests/test_verify_tla.py' \
    '.devcontainer/Dockerfile' \
    '.devcontainer/setup-tla-tools.sh' \
    'scripts/ci/detect-tla-pin-changes.sh'; then
    emit false
else
    emit true
fi
