#!/bin/bash
# Warn when the workspace's image build inputs differ from the ones this
# container was built from (issue #889). A stale image hides new tools and pins,
# for example rumdl/lychee after #888 or the Kani pin in #769. This check only
# warns: a stale image must never block the container from opening.
#
# Usage: check-image-inputs.sh [workspace-dir]
#   FORTRESS_IMAGE_INPUTS_MANIFEST overrides the manifest path (tests).

set -u -o pipefail

MANIFEST="${FORTRESS_IMAGE_INPUTS_MANIFEST:-/etc/fortress-devcontainer/build-inputs.sha256}"
WORKSPACE_DIR="${1:-$(pwd -P)}"
REBUILD_HINT='Run "Dev Containers: Rebuild Container" to pick up the current tools and pins.'

warn() {
    printf '[devcontainer] WARNING: %s\n' "$*" >&2
}

if [ ! -f "${MANIFEST}" ]; then
    warn "This image has no build-input manifest, so it predates the current Dockerfile. ${REBUILD_HINT}"
    exit 0
fi

if ! command -v sha256sum >/dev/null 2>&1; then
    warn "sha256sum is unavailable; cannot compare the image with the workspace."
    exit 0
fi

if ! cd "${WORKSPACE_DIR}" 2>/dev/null; then
    warn "Cannot read the workspace ${WORKSPACE_DIR}; skipped the image staleness check."
    exit 0
fi

if ! stale="$(sha256sum --check --quiet "${MANIFEST}" 2>&1)"; then
    warn "The image is stale: these build inputs changed since it was built:"
    printf '%s\n' "${stale}" | sed 's/^/    /' >&2
    warn "${REBUILD_HINT}"
fi
exit 0
