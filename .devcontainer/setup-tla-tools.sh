#!/bin/bash
# Sync the workspace-local TLA+ tools jar with the repository-pinned version
# and SHA-256 digest. Every copied or downloaded managed jar is verified before
# use. A `TLA_TOOLS_JAR` that resolves to a different path is caller-managed:
# the hook leaves an existing file alone and refuses to create a missing one.

set -euo pipefail

PROJECT_ROOT="${1:-$(pwd)}"
TOOLS_DIR="${PROJECT_ROOT}/.tla-tools"
TLA_TOOLS_JAR="${TLA_TOOLS_JAR:-${TOOLS_DIR}/tla2tools.jar}"
VERSION_FILE="${PROJECT_ROOT}/.tla-tools-version"
DIGEST_FILE="${PROJECT_ROOT}/.tla-tools-digest"
IMAGE_TOOLS_DIR="${TLA_TOOLS_IMAGE_TOOLS_DIR:-/opt/tla}"

fail() {
    echo "error: $*" >&2
    exit 1
}

normalize_path() {
    local path="$1"
    if [[ "$path" != /* ]]; then
        path="$(pwd -P)/${path}"
    fi
    local -a parts stack=()
    IFS='/' read -r -a parts <<< "$path"
    local part
    for part in "${parts[@]}"; do
        case "$part" in
            '' | .) ;;
            ..)
                if [[ ${#stack[@]} -gt 0 ]]; then
                    unset 'stack[${#stack[@]}-1]'
                fi
                ;;
            *) stack+=("$part") ;;
        esac
    done
    local result="/"
    if [[ ${#stack[@]} -gt 0 ]]; then
        result="/$(IFS='/'; printf '%s' "${stack[*]}")"
    fi
    printf '%s' "$result"
}

managed_jar="${TOOLS_DIR}/tla2tools.jar"
if [[ "$(normalize_path "$TLA_TOOLS_JAR")" != "$(normalize_path "$managed_jar")" ]]; then
    if [[ -s "$TLA_TOOLS_JAR" ]]; then
        echo "TLA+ tools jar at ${TLA_TOOLS_JAR} is caller-managed; leaving it unchanged."
        exit 0
    fi
    fail "TLA_TOOLS_JAR points to a missing caller-managed jar: ${TLA_TOOLS_JAR}"
fi

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        return 1
    fi
}

if ! command -v sha256sum >/dev/null 2>&1 && ! command -v shasum >/dev/null 2>&1; then
    fail "sha256sum or shasum is required to verify the TLA+ tools jar"
fi

if [ -z "${TLA_TOOLS_VERSION:-}" ]; then
    if [ ! -f "${VERSION_FILE}" ]; then
        fail "missing ${VERSION_FILE}; cannot determine TLA+ tools version"
    fi
    TLA_TOOLS_VERSION="$(tr -d '[:space:]' < "${VERSION_FILE}")"
fi
if [ -z "${TLA_TOOLS_VERSION}" ]; then
    fail "TLA+ tools version is empty"
fi

if [ -z "${TLA_TOOLS_DIGEST:-}" ]; then
    if [ ! -f "${DIGEST_FILE}" ]; then
        fail "missing ${DIGEST_FILE}; cannot verify the TLA+ tools jar"
    fi
    TLA_TOOLS_DIGEST="$(tr -d '[:space:]' < "${DIGEST_FILE}")"
fi
TLA_TOOLS_DIGEST="${TLA_TOOLS_DIGEST#sha256:}"
TLA_TOOLS_DIGEST="$(printf '%s' "${TLA_TOOLS_DIGEST}" | tr 'A-F' 'a-f')"
if [ -z "${TLA_TOOLS_DIGEST}" ] || ! printf '%s\n' "${TLA_TOOLS_DIGEST}" | grep -Eq '^[0-9a-f]{64}$'; then
    fail "invalid SHA-256 digest in ${DIGEST_FILE}: ${TLA_TOOLS_DIGEST}"
fi

sentinel="${TLA_TOOLS_VERSION} ${TLA_TOOLS_DIGEST}"
digest_matches() {
    [ "$(sha256_of "$1")" = "${TLA_TOOLS_DIGEST}" ]
}

mkdir -p "${TOOLS_DIR}"
workspace_version_file="${TOOLS_DIR}/.version"

if [ -s "${TLA_TOOLS_JAR}" ] && [ -f "${workspace_version_file}" ]; then
    cached_sentinel="$(tr -s '[:space:]' ' ' < "${workspace_version_file}")"
    cached_sentinel="${cached_sentinel# }"
    cached_sentinel="${cached_sentinel% }"
    if [ "${cached_sentinel}" = "${sentinel}" ]; then
        if digest_matches "${TLA_TOOLS_JAR}"; then
            echo "TLA+ tools v${TLA_TOOLS_VERSION} already present (version and digest verified)."
            exit 0
        fi
        actual="$(sha256_of "${TLA_TOOLS_JAR}")"
        rm -f "${TLA_TOOLS_JAR}" "${workspace_version_file}"
        fail "TLA+ tools jar digest mismatch at ${TLA_TOOLS_JAR} (expected ${TLA_TOOLS_DIGEST}, got ${actual}); removed it so the next run retries"
    fi
fi
rm -f "${TLA_TOOLS_JAR}" "${workspace_version_file}"

image_jar="${IMAGE_TOOLS_DIR}/tla2tools.jar"
image_version_file="${IMAGE_TOOLS_DIR}/.version"
if [ -s "${image_jar}" ] \
    && [ -f "${image_version_file}" ] \
    && [ "$(cat "${image_version_file}")" = "${TLA_TOOLS_VERSION}" ] \
    && digest_matches "${image_jar}"; then
    cp "${image_jar}" "${TLA_TOOLS_JAR}"
    printf '%s\n' "${sentinel}" > "${workspace_version_file}"
    echo "Copied TLA+ tools v${TLA_TOOLS_VERSION} from devcontainer image (digest verified)."
    exit 0
fi

echo "Downloading TLA+ tools v${TLA_TOOLS_VERSION}..."
if ! curl --proto "=https" --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 \
    "https://github.com/Ambiguous-Interactive/fortress-rollback/releases/download/tla-tools-v${TLA_TOOLS_VERSION}/tla2tools.jar" \
    -o "${TLA_TOOLS_JAR}"; then
    rm -f "${TLA_TOOLS_JAR}"
    fail "failed to download TLA+ tools v${TLA_TOOLS_VERSION}"
fi

if [ ! -s "${TLA_TOOLS_JAR}" ]; then
    rm -f "${TLA_TOOLS_JAR}"
    fail "downloaded ${TLA_TOOLS_JAR} is empty"
fi

actual="$(sha256_of "${TLA_TOOLS_JAR}")"
if [ "${actual}" != "${TLA_TOOLS_DIGEST}" ]; then
    rm -f "${TLA_TOOLS_JAR}"
    fail "TLA+ tools jar digest mismatch at ${TLA_TOOLS_JAR} (expected ${TLA_TOOLS_DIGEST}, got ${actual}); removed it so the next run retries"
fi

printf '%s\n' "${sentinel}" > "${workspace_version_file}"
echo "Downloaded TLA+ tools v${TLA_TOOLS_VERSION} (digest verified)."
