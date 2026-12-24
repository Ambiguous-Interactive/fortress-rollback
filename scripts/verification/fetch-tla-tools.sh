#!/bin/bash
# Fetch the repository-pinned TLA+ tools jar and verify its SHA-256.
#
# The managed cache is described by three files:
#   .tla-tools-version  the hosted copy, release `tla-tools-v<version>` here
#   .tla-tools-digest   the release asset's SHA-256
#   .tla-tools/         the downloaded jar plus a version+digest sentinel
#
# Usage: fetch-tla-tools.sh [options]
#   ./scripts/verification/fetch-tla-tools.sh
#   ./scripts/verification/fetch-tla-tools.sh --jar /tmp/tla2tools.jar
#
# Options:
#   --jar PATH            Jar path (default: <project>/.tla-tools/tla2tools.jar).
#                         A path outside the managed cache is caller-managed:
#                         an existing jar is left untouched and a missing one is
#                         downloaded without the managed digest check.
#   --tools-dir PATH      Managed cache directory holding the .version sentinel
#   --version-file PATH   Pinned version file (default: <project>/.tla-tools-version)
#   --digest-file PATH    Pinned digest file (default: <project>/.tla-tools-digest)
#   --version VERSION     Override the version file
#   --url URL             Override the release download URL
#   --skip-digest         Treat the jar as caller-managed even at the managed
#                         path; downloads only when the jar is missing
#
# Environment equivalents: TLA_TOOLS_JAR, TLA_TOOLS_TOOLS_DIR,
# TLA_TOOLS_VERSION_FILE, TLA_TOOLS_DIGEST_FILE, TLA_TOOLS_VERSION,
# TLA_TOOLS_URL, TLA_TOOLS_SKIP_DIGEST.
#
# Exit codes: 0 on a verified or explicitly unverified jar; 1 on every failure.
# A digest mismatch removes the bad jar so the next run retries cleanly.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

TOOLS_DIR="${TLA_TOOLS_TOOLS_DIR:-$PROJECT_ROOT/.tla-tools}"
JAR="${TLA_TOOLS_JAR:-$TOOLS_DIR/tla2tools.jar}"
VERSION_FILE="${TLA_TOOLS_VERSION_FILE:-$PROJECT_ROOT/.tla-tools-version}"
DIGEST_FILE="${TLA_TOOLS_DIGEST_FILE:-$PROJECT_ROOT/.tla-tools-digest}"
VERSION="${TLA_TOOLS_VERSION:-}"
URL="${TLA_TOOLS_URL:-}"
SKIP_DIGEST="${TLA_TOOLS_SKIP_DIGEST:-0}"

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

usage() {
    sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --jar)
            JAR="${2:?missing value for --jar}"
            shift 2
            ;;
        --tools-dir)
            TOOLS_DIR="${2:?missing value for --tools-dir}"
            shift 2
            ;;
        --version-file)
            VERSION_FILE="${2:?missing value for --version-file}"
            shift 2
            ;;
        --digest-file)
            DIGEST_FILE="${2:?missing value for --digest-file}"
            shift 2
            ;;
        --version)
            VERSION="${2:?missing value for --version}"
            shift 2
            ;;
        --url)
            URL="${2:?missing value for --url}"
            shift 2
            ;;
        --skip-digest)
            SKIP_DIGEST=1
            shift
            ;;
        --help|-h)
            usage
            exit 0
            ;;
        *)
            fail "unknown option: $1"
            ;;
    esac
done

# A jar outside the managed cache is caller-managed; never overwrite it and
# never apply the managed digest to it. Relative spellings of the managed path
# are normalized so `TLA_TOOLS_JAR=.tla-tools/tla2tools.jar` still verifies.
managed_jar="$TOOLS_DIR/tla2tools.jar"
if [[ "$SKIP_DIGEST" != "1" ]] \
    && [[ "$(normalize_path "$JAR")" != "$(normalize_path "$managed_jar")" ]]; then
    SKIP_DIGEST=1
fi

if [[ -z "$VERSION" ]]; then
    if [[ ! -f "$VERSION_FILE" ]]; then
        fail "missing TLA+ tools version file: $VERSION_FILE"
    fi
    VERSION="$(tr -d '[:space:]' < "$VERSION_FILE")"
fi
if [[ -z "$VERSION" ]]; then
    fail "TLA+ tools version is empty"
fi
if [[ -z "$URL" ]]; then
    URL="https://github.com/Ambiguous-Interactive/fortress-rollback/releases/download/tla-tools-v${VERSION}/tla2tools.jar"
fi

DIGEST=""
if [[ "$SKIP_DIGEST" != "1" ]]; then
    if [[ ! -f "$DIGEST_FILE" ]]; then
        fail "missing TLA+ tools digest file: $DIGEST_FILE"
    fi
    DIGEST="$(tr -d '[:space:]' < "$DIGEST_FILE")"
    if [[ -z "$DIGEST" ]]; then
        fail "TLA+ tools digest file is empty: $DIGEST_FILE"
    fi
    DIGEST="${DIGEST#sha256:}"
    DIGEST="$(printf '%s' "$DIGEST" | tr 'A-F' 'a-f')"
    if [[ ! "$DIGEST" =~ ^[0-9a-f]{64}$ ]]; then
        fail "invalid SHA-256 digest in $DIGEST_FILE: $DIGEST"
    fi
fi

sha256_of() {
    local file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print $1}'
    else
        return 1
    fi
}

verify_digest() {
    local actual
    if ! actual="$(sha256_of "$1")"; then
        fail "sha256sum or shasum is required to verify $1"
    fi
    actual="$(printf '%s' "$actual" | tr 'A-F' 'a-f')"
    if [[ "$actual" != "$DIGEST" ]]; then
        rm -f "$1"
        fail "TLA+ tools jar digest mismatch at $1 (expected $DIGEST, got $actual); removed it so the next run retries"
    fi
}

download() {
    mkdir -p "$(dirname "$JAR")"
    echo "Downloading TLA+ tools v$VERSION from $URL"
    local -a command
    if command -v curl >/dev/null 2>&1; then
        command=(curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-delay 2 --retry-all-errors --max-time 120 -o "$JAR" "$URL")
    elif command -v wget >/dev/null 2>&1; then
        command=(wget -O "$JAR" "$URL")
    else
        fail "curl or wget is required to download TLA+ tools"
    fi
    if ! "${command[@]}"; then
        rm -f "$JAR"
        fail "failed to download TLA+ tools v$VERSION from $URL"
    fi
    if [[ ! -s "$JAR" ]]; then
        rm -f "$JAR"
        fail "downloaded TLA+ tools jar is empty: $JAR"
    fi
}

if [[ "$SKIP_DIGEST" == "1" ]]; then
    # An explicit override is caller-managed: never overwrite an existing jar.
    if [[ -s "$JAR" ]]; then
        exit 0
    fi
    download
    exit 0
fi

SENTINEL="$(printf '%s %s' "$VERSION" "$DIGEST")"
mkdir -p "$TOOLS_DIR"
if [[ -s "$JAR" ]] && [[ -f "$TOOLS_DIR/.version" ]]; then
    cached_sentinel="$(tr -s '[:space:]' ' ' < "$TOOLS_DIR/.version")"
    cached_sentinel="${cached_sentinel# }"
    cached_sentinel="${cached_sentinel% }"
    if [[ "$cached_sentinel" == "$SENTINEL" ]]; then
        verify_digest "$JAR"
        exit 0
    fi
fi

download
verify_digest "$JAR"
printf '%s\n' "$SENTINEL" > "$TOOLS_DIR/.version"
echo "TLA+ tools v$VERSION verified (sha256 $DIGEST)"
