#!/bin/bash
# TLA+ Specification Verification Script for Fortress Rollback
#
# Usage: ./scripts/verification/verify-tla.sh [options] [spec-name]
#   ./scripts/verification/verify-tla.sh              # Verify all specs
#   ./scripts/verification/verify-tla.sh SyncHandshakeV1  # Verify single spec
#   ./scripts/verification/verify-tla.sh --quick      # Quick verification with smaller bounds
#   ./scripts/verification/verify-tla.sh --list       # List available specs
#
# Prerequisites:
#   - Java 11+ installed (script will check)
#   - tla2tools.jar downloaded (script will fetch if missing)
#
# Environment Variables:
#   TLA_TOOLS_JAR     - Path to tla2tools.jar (default: .tla-tools/tla2tools.jar).
#                       The managed default path is digest-verified; any other
#                       path is caller-managed and skips the pinned digest check.
#   TLA_TOOLS_DIGEST_FILE - Pinned SHA-256 file (default: .tla-tools-digest)
#   TLA_WORKERS       - TLC worker threads; "auto" = one per core (default: auto).
#                       Multi-worker parallelizes the safety BFS *and* the
#                       liveness behavior-graph construction (only the final SCC
#                       pass is single-threaded), so it is the single largest
#                       lever on wall-clock here. Set to 1 to force single-thread.
#   TLA_MEMORY        - JVM heap size (default: 4g)
#   TLA_DEPTH         - Maximum state graph depth (default: unlimited)
#   TLA_SPEC_TIMEOUT  - Per-spec wall-clock cap in seconds, enforced via the
#                       external `timeout` command (default: 900; empty disables).
#                       SIGTERM-kills a runaway spec so it is reported FAILED with
#                       partial progress, instead of the whole CI step being
#                       hard-killed with no per-spec attribution.

set -euo pipefail

# Configuration
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TLA_DIR="$PROJECT_ROOT/specs/tla"
TOOLS_DIR="$PROJECT_ROOT/.tla-tools"
TLA_TOOLS_JAR="${TLA_TOOLS_JAR:-$TOOLS_DIR/tla2tools.jar}"
TLA_TOOLS_VERSION_FILE="${TLA_TOOLS_VERSION_FILE:-$PROJECT_ROOT/.tla-tools-version}"
TLA_TOOLS_DIGEST_FILE="${TLA_TOOLS_DIGEST_FILE:-$PROJECT_ROOT/.tla-tools-digest}"
if [[ -z "${TLA_TOOLS_VERSION:-}" ]]; then
    if [[ ! -f "$TLA_TOOLS_VERSION_FILE" ]]; then
        echo "Error: missing TLA+ tools version file: $TLA_TOOLS_VERSION_FILE" >&2
        exit 1
    fi
    TLA_TOOLS_VERSION="$(tr -d '[:space:]' < "$TLA_TOOLS_VERSION_FILE")"
fi
if [[ -z "$TLA_TOOLS_VERSION" ]]; then
    echo "Error: TLA+ tools version is empty" >&2
    exit 1
fi
TLA_TOOLS_URL="${TLA_TOOLS_URL:-https://github.com/Ambiguous-Interactive/fortress-rollback/releases/download/tla-tools-v${TLA_TOOLS_VERSION}/tla2tools.jar}"
TLA_WORKERS="${TLA_WORKERS:-auto}"
TLA_MEMORY="${TLA_MEMORY:-4g}"
TLA_DEPTH="${TLA_DEPTH:-}"
TLA_SPEC_TIMEOUT="${TLA_SPEC_TIMEOUT:-900}"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Specs to verify (only specs with .cfg files will be checked)
SPECS=(
    "SyncHandshakeV1"
    "SyncHandshakeV1Fair"
    "SyncHandshakeV1Mismatch"
    "InputQueue"
    "Concurrency"
    "Rollback"
    "ChecksumExchange"
    "ChecksumBasis"
    "TimeSync"
    "SpectatorSession"
    "SpectatorFailover"
    "SpectatorReactivationEpoch"
    "PeerDrop"
    "CoordinatedPeerDrop"
    "CoordinatedReadyDigest"
    "CoordinatorFailover"
    "CoordinatorFailoverCompeting"
    "CoordinatorSplitView"
    "NPeerReactivation"
    "NPeerServeFreezeConvergence"
    "FreezeConvergence"
    "FrameAdvantageAggregation"
    "DoubleFailureRelay"
    "MembershipEpochChain"
    "RemovalCertificateAgreement"
    "RemovalHistoryAgreement"
    "ReopenHistory"
    "RelayDisengage"
)

# Mutation checks intentionally expect a specific TLC property counterexample.
# They are distinct from ordinary specs because a parse error, tool crash, or
# unrelated non-zero exit must fail CI rather than masquerade as a mutation hit.
EXPECTED_FAILURE_CHECKS=(
    "SyncHandshakeV1HandlersDisabled"
    "CoordinatedPeerDropImmediateMin"
    "CoordinatedReadyDigestProvisionalCounts"
    "ChecksumBasisBlind"
    "MembershipEpochChainParticipantQuorum"
    "MembershipEpochChainWitness"
    "RemovalCertificateAgreementSmallQuorum"
    "RemovalCertificateAgreementCountByCut"
    "RemovalCertificateAgreementVoteAgain"
    "RemovalCertificateAgreementBelowCut"
    "RemovalCertificateAgreementWitness"
    "RemovalCertificateAgreementTwoSurvivorsOneVote"
    "RemovalCertificateAgreementThreeSurvivorsTwoVotesLiar"
    "RemovalHistoryAgreementLastInput"
    "RemovalHistoryAgreementHeldInventory"
    "RemovalHistoryAgreementForged"
    "RemovalHistoryAgreementWitness"
    "ReopenHistoryForget"
    "ReopenHistoryForgetOnRetry"
    "ReopenHistoryWaitConfirmed"
    "ReopenHistoryForgetDue"
    "ReopenHistoryEarlyServe"
    "ReopenHistoryHopelessServe"
    "ReopenHistorySilentHost"
    "ReopenHistoryPatientHost"
    "ReopenHistorySilentLiar"
    "ReopenHistoryGoesAhead"
    "ReopenHistoryWitness"
    "RelayDisengageWitness"
    "RelayDisengageWitnessReengage"
    "RelayDisengageUncertifiedFreeze"
    "DoubleFailureRelayDisengageMeshAgreedOnly"
    "DoubleFailureRelayDisengageUncommitted"
)

# Positive companion configurations that share a base module but carry
# different fairness/fault assumptions and temporal properties.
ADDITIONAL_CHECKS=(
    "CoordinatedPeerDropFair"
    "CoordinatedPeerDropFaults"
    "RemovalCertificateAgreementHonest"
    "RemovalCertificateAgreementLiar"
    "RemovalCertificateAgreementLyingCoordinator"
    "RemovalCertificateAgreementTwoSurvivors"
    "RemovalCertificateAgreementThreeSurvivorsTwoVotes"
    "RemovalHistoryAgreementThreeSurvivors"
    "RemovalHistoryAgreementHonest"
    "RemovalHistoryAgreementHonestMissingReports"
    "ReopenHistoryLive"
    "ReopenHistoryLiveHost"
    "ReopenHistoryWaitProcessed"
    "RelayDisengageOff"
    "RelayDisengageMeshAgreedOnly"
)

# Hand-authored NDJSON traces constrained through real SyncHandshakeV1 actions.
# The wrapper includes three positive traces and one exact expected-reject mutation.
TRACE_CHECKS=(
    "SyncHandshakeV1TraceContract"
    "CoordinatedDropTraceContract"
)

# Track results
declare -A RESULTS
PASSED=0
FAILED=0
SKIPPED=0

print_usage() {
    echo "Usage: $0 [options] [spec-name]"
    echo ""
    echo "Options:"
    echo "  --quick     Use smaller bounds for faster verification"
    echo "  --list      List available specifications"
    echo "  --fail-fast Stop immediately when any spec fails"
    echo "  --help      Show this help message"
    echo "  --verbose   Show detailed TLC output"
    echo ""
    echo "Examples:"
    echo "  $0                      # Verify all specs"
    echo "  $0 SyncHandshakeV1      # Verify single spec"
    echo "  $0 SyncHandshakeV1TraceContract  # Verify hand-authored trace contract"
    echo "  $0 CoordinatedDropTraceContract  # Verify runtime coordinated-drop trace"
    echo "  $0 --quick              # Quick verification"
    echo "  $0 --quick --fail-fast  # CI mode: quick, stop on first failure"
}

print_specs() {
    echo "Available TLA+ Specifications:"
    echo ""
    for spec in "${SPECS[@]}"; do
        local tla_file="$TLA_DIR/$spec.tla"
        local cfg_file="$TLA_DIR/$spec.cfg"
        local status="✓"
        [[ ! -f "$tla_file" ]] && status="✗ (missing .tla)"
        [[ ! -f "$cfg_file" ]] && status="✗ (missing .cfg)"
        echo "  $spec  $status"
    done
    echo "  SyncHandshakeV1TraceContract  ✓ (NDJSON trace suite)"
    echo "  CoordinatedDropTraceContract  ✓ (runtime coordinated-drop trace suite)"
}

check_java() {
    if ! command -v java &> /dev/null; then
        echo -e "${RED}Error: Java is required but not installed.${NC}"
        echo "Please install Java 11+ and try again."
        exit 1
    fi

    local java_version
    java_version=$(java -version 2>&1 | head -n 1 | cut -d'"' -f2 | cut -d'.' -f1)
    if [[ "$java_version" -lt 11 ]] 2>/dev/null; then
        echo -e "${YELLOW}Warning: Java 11+ recommended, found version $java_version${NC}"
    fi
}

download_tla_tools() {
    # The fetch helper owns cache/sentinel handling, the pinned digest check,
    # and the caller-managed override exemption.
    "$SCRIPT_DIR/fetch-tla-tools.sh" \
        --jar "$TLA_TOOLS_JAR" \
        --tools-dir "$TOOLS_DIR" \
        --version-file "$TLA_TOOLS_VERSION_FILE" \
        --digest-file "$TLA_TOOLS_DIGEST_FILE" \
        --version "$TLA_TOOLS_VERSION" \
        --url "$TLA_TOOLS_URL"
}

verify_spec() {
    local spec_name="$1"
    local quick="${2:-false}"
    local verbose="${3:-false}"

    local tla_file="$TLA_DIR/$spec_name.tla"
    local cfg_file="$TLA_DIR/$spec_name.cfg"

    # Check files exist
    if [[ ! -f "$tla_file" ]]; then
        echo -e "${RED}Error: $tla_file not found${NC}"
        RESULTS[$spec_name]="SKIP"
        ((SKIPPED++))
        return 1
    fi

    if [[ ! -f "$cfg_file" ]]; then
        echo -e "${RED}Error: $cfg_file not found${NC}"
        RESULTS[$spec_name]="SKIP"
        ((SKIPPED++))
        return 1
    fi

    echo -e "${BLUE}Verifying $spec_name...${NC}"

    # Build TLC command.
    #   -workers: parallelizes state exploration AND liveness-graph construction
    #             (the bottleneck for large liveness specs); "auto" = one per
    #             core. Always passed -- an omitted -workers silently defaults to
    #             a SINGLE worker, which is what previously made the liveness leg
    #             time out in CI.
    #   -lncheck final: run liveness checking once, over the complete state graph,
    #             instead of repeatedly as the graph grows. Sound (for a complete
    #             graph the verdict is identical); the maintainer-recommended CI
    #             setting. No effect on safety-only specs.
    local tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
    )

    # Add depth limit if set
    if [[ -n "$TLA_DEPTH" ]]; then
        tlc_cmd+=(-depth "$TLA_DEPTH")
    fi

    # Add config and spec files
    tlc_cmd+=(-config "$cfg_file" "$tla_file")

    # Wrap in a per-spec wall-clock cap. We use the EXTERNAL `timeout` (SIGTERM)
    # rather than TLC's own -Dtlc2.TLC.stopAfter: stopAfter stops gracefully but
    # then prints "Model checking completed. No error has been found." over the
    # PARTIAL state space (non-zero "states left on queue"), which the success
    # grep below would misread as a pass. An external SIGTERM is not trapped by
    # TLC, so a capped run never prints the success line and is correctly
    # reported as FAILED, with its partial progress retained for diagnosis.
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    # Run TLC
    local start_time
    start_time=$(date +%s)

    local output_file
    output_file=$(mktemp)

    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    local end_time
    end_time=$(date +%s)
    local duration=$((end_time - start_time))

    # Check results.
    #
    # A PASS requires (1) a zero exit code, (2) the success line, and (3) NO
    # partial-completion summary. Condition (3) is defense-in-depth: a graceful
    # early stop prints the success line over an INCOMPLETE state space, leaving
    # a non-zero "states left on queue" in the final summary (a complete run
    # always ends with "0 states left on queue"). The current external-`timeout`
    # cap can't reach this state (a SIGTERM'd TLC prints no success line at all),
    # but TLC's own -Dtlc2.TLC.stopAfter would, so we fail closed regardless of
    # how a future cap is wired. The regex anchors to the final summary line
    # (which starts with the generated-state count) so the legitimately non-zero
    # "states left on queue" of in-progress "Progress(...)" lines never matches.
    if [[ $exit_code -eq 0 ]] \
        && grep -q "Model checking completed. No error has been found." "$output_file" \
        && ! grep -qE '^[0-9][0-9,]* states generated,.* [1-9][0-9,]* states left on queue' "$output_file"; then
        echo -e "${GREEN}✓ $spec_name passed (${duration}s)${NC}"

        # Extract stats
        local states
        states=$(grep -oE '[0-9]+ states generated, [0-9]+ distinct states found' "$output_file" | tail -1 || echo "")
        if [[ -n "$states" ]]; then
            echo "  $states"
        fi

        RESULTS[$spec_name]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    else
        echo -e "${RED}✗ $spec_name failed (${duration}s)${NC}"

        # Show error details
        if grep -q "Error:" "$output_file"; then
            echo -e "${RED}Error details:${NC}"
            grep -A 5 "Error:" "$output_file" | head -20
        elif grep -q "Invariant.*violated" "$output_file"; then
            echo -e "${RED}Invariant violation:${NC}"
            grep -A 10 "Invariant.*violated" "$output_file" | head -20
        else
            echo "TLC output (last 20 lines):"
            tail -20 "$output_file"
        fi

        RESULTS[$spec_name]="FAIL"
        ((FAILED++))
        rm -f "$output_file"
        return 1
    fi
}

verify_sync_handshake_handlers_disabled() {
    local verbose="${1:-false}"
    local label="SyncHandshakeV1HandlersDisabled"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/SyncHandshakeV1_HandlersDisabled.cfg"
        "$TLA_DIR/SyncHandshakeV1.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label expected counterexample...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    local expected_property='Error: Temporal property EventuallyBothSynced was violated.'
    if [[ $exit_code -eq 13 ]] \
        && grep -Fq "$expected_property" "$output_file" \
        && grep -Fq 'behavior constitutes a counter-example' "$output_file" \
        && grep -qE '^[0-9][0-9,]* states generated,.* 0 states left on queue' "$output_file" \
        && ! grep -Eq 'Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label produced the expected EventuallyBothSynced counterexample${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label did not produce the required property counterexample${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

verify_sync_handshake_trace_contract() {
    local verbose="${1:-false}"
    local label="SyncHandshakeV1TraceContract"
    local -a command=(
        python3
        "$PROJECT_ROOT/scripts/verification/verify-sync-handshake-traces.py"
        --jar "$TLA_TOOLS_JAR"
    )
    if [[ "$verbose" == "true" ]]; then
        command+=(--verbose)
    fi

    echo -e "${BLUE}Verifying $label...${NC}"
    if "${command[@]}"; then
        echo -e "${GREEN}✓ $label passed${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        return 0
    fi

    echo -e "${RED}✗ $label failed${NC}"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    return 1
}

verify_coordinated_drop_trace_contract() {
    local verbose="${1:-false}"
    local label="CoordinatedDropTraceContract"
    local -a command=(
        python3
        "$PROJECT_ROOT/scripts/verification/verify-coordinated-drop-traces.py"
        --jar "$TLA_TOOLS_JAR"
    )
    if [[ "$verbose" == "true" ]]; then
        command+=(--verbose)
    fi

    echo -e "${BLUE}Verifying $label...${NC}"
    if "${command[@]}"; then
        echo -e "${GREEN}✓ $label passed${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        return 0
    fi

    echo -e "${RED}✗ $label failed${NC}"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    return 1
}

verify_coordinated_peer_drop_immediate_min() {
    local verbose="${1:-false}"
    local label="CoordinatedPeerDropImmediateMin"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/CoordinatedPeerDrop_ImmediateMin.cfg"
        "$TLA_DIR/CoordinatedPeerDrop.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label expected counterexample...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    local expected_property='Error: Invariant ConfirmedHistoryImmutable is violated.'
    if [[ $exit_code -eq 12 ]] \
        && grep -Fq "$expected_property" "$output_file" \
        && grep -Fq '/\ committedOp = ' "$output_file" \
        && grep -qE '^[1-9][0-9,]* states generated,.* distinct states found' "$output_file" \
        && ! grep -Eq 'Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label produced the expected confirmed-history counterexample${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label did not produce the required invariant counterexample${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

verify_coordinated_ready_digest_provisional_counts() {
    local verbose="${1:-false}"
    local label="CoordinatedReadyDigestProvisionalCounts"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/CoordinatedReadyDigest_ProvisionalCounts.cfg"
        "$TLA_DIR/CoordinatedReadyDigest.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label expected counterexample...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    # The pre-#530 rule must let a non-authority Ready lock a divergent digest.
    # The trace itself varies with the fingerprint seed, so require the exact
    # invariant, a real DeliverReady step, and a clean TLC run instead of grepping
    # the pretty-printed maps.
    local expected_property='Error: Invariant LockedDigestAuthorized is violated.'
    if [[ $exit_code -eq 12 ]] \
        && grep -Fq "$expected_property" "$output_file" \
        && grep -Fq 'Error: The behavior up to this point is:' "$output_file" \
        && grep -Fq '<DeliverReady(' "$output_file" \
        && grep -qE '^[1-9][0-9,]* states generated,.* distinct states found' "$output_file" \
        && ! grep -Eq 'Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label produced the expected divergent-lock counterexample${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label did not produce the required LockedDigestAuthorized counterexample${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

verify_checksum_basis_blind() {
    local verbose="${1:-false}"
    local label="ChecksumBasisBlind"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/ChecksumBasis_BasisBlind.cfg"
        "$TLA_DIR/ChecksumBasis.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label expected counterexample...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    local expected_property='Error: Invariant NoPermanentFalseNegative is violated.'
    if [[ $exit_code -eq 12 ]] \
        && grep -Fq "$expected_property" "$output_file" \
        && grep -Fq 'Error: The behavior up to this point is:' "$output_file" \
        && grep -qE '^[1-9][0-9,]* states generated,.* distinct states found' "$output_file" \
        && ! grep -Eq 'Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label produced the expected NoPermanentFalseNegative counterexample${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label did not produce the required invariant counterexample${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

# Runs a config of any module that must break one named property with a trace. TLC reports an
# invariant with exit code 12 and stops there. It reports a temporal property with exit code 13,
# and here only after it has seen every state.
verify_expected_violation() {
    local label="$1"
    local module="$2"
    local cfg_file="$3"
    local expected="$4"
    local verbose="${5:-false}"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/$cfg_file"
        "$TLA_DIR/$module.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label expected counterexample...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    local property trace states
    if [[ $exit_code -eq 13 ]]; then
        property="Error: Temporal property $expected was violated."
        trace='Error: The following behavior constitutes a counter-example:'
        states='^[1-9][0-9,]* states generated,.* distinct states found, 0 states left on queue'
    else
        property="Error: Invariant $expected is violated."
        trace='Error: The behavior up to this point is:'
        states='^[1-9][0-9,]* states generated,.* distinct states found'
    fi
    if [[ $exit_code -eq 12 || $exit_code -eq 13 ]] \
        && grep -Fq "$property" "$output_file" \
        && grep -Fq "$trace" "$output_file" \
        && grep -qE "$states" "$output_file" \
        && ! grep -Eq 'Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label produced the expected $expected counterexample${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label did not produce the required $expected counterexample${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

# Runs a positive companion config of any module that must pass completely.
verify_companion() {
    local label="$1"
    local module="$2"
    local cfg_file="$3"
    local verbose="${4:-false}"
    local output_file
    output_file=$(mktemp)

    local -a tlc_cmd=(
        java
        "-Xmx$TLA_MEMORY"
        -XX:+UseParallelGC
        -jar "$TLA_TOOLS_JAR"
        -deadlock
        -workers "$TLA_WORKERS"
        -lncheck final
        -config "$TLA_DIR/$cfg_file"
        "$TLA_DIR/$module.tla"
    )
    local -a run_cmd
    if [[ -n "$TLA_SPEC_TIMEOUT" ]] && command -v timeout &> /dev/null; then
        run_cmd=(timeout "$TLA_SPEC_TIMEOUT" "${tlc_cmd[@]}")
    else
        run_cmd=("${tlc_cmd[@]}")
    fi

    echo -e "${BLUE}Verifying $label...${NC}"
    local exit_code=0
    if [[ "$verbose" == "true" ]]; then
        (cd "$TLA_DIR" && "${run_cmd[@]}") 2>&1 | tee "$output_file" || exit_code=$?
    else
        (cd "$TLA_DIR" && "${run_cmd[@]}") > "$output_file" 2>&1 || exit_code=$?
    fi

    if [[ $exit_code -eq 0 ]] \
        && grep -Fq 'Model checking completed. No error has been found.' "$output_file" \
        && grep -qE '^[1-9][0-9,]* states generated,.* 0 states left on queue' "$output_file" \
        && ! grep -Eq 'Error:|Parsing or semantic analysis failed|Unable to access jarfile|Exception in thread|TLC threw' "$output_file"; then
        echo -e "${GREEN}✓ $label passed${NC}"
        RESULTS[$label]="PASS"
        ((PASSED++))
        rm -f "$output_file"
        return 0
    fi

    echo -e "${RED}✗ $label failed${NC}"
    echo "TLC output (last 20 lines):"
    tail -20 "$output_file"
    RESULTS[$label]="FAIL"
    ((FAILED++))
    rm -f "$output_file"
    return 1
}

print_summary() {
    local displayed_skipped=0

    echo ""
    echo "=========================================="
    echo "TLA+ Verification Summary"
    echo "=========================================="

    for spec in \
        "${SPECS[@]}" \
        "${EXPECTED_FAILURE_CHECKS[@]}" \
        "${ADDITIONAL_CHECKS[@]}" \
        "${TRACE_CHECKS[@]}"; do
        local result="${RESULTS[$spec]:-SKIP}"
        local color="$NC"
        local symbol="?"

        case "$result" in
            PASS) color="$GREEN"; symbol="✓" ;;
            FAIL) color="$RED"; symbol="✗" ;;
            SKIP) color="$YELLOW"; symbol="-"; displayed_skipped=$((displayed_skipped + 1)) ;;
        esac

        echo -e "  $symbol $spec: ${color}$result${NC}"
    done

    echo "=========================================="
    echo -e "  ${GREEN}Passed: $PASSED${NC}  ${RED}Failed: $FAILED${NC}  ${YELLOW}Skipped: $displayed_skipped${NC}"
    echo "=========================================="
}

main() {
    local quick=false
    local verbose=false
    local fail_fast=false
    local target_spec=""

    # Parse arguments
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --quick)
                quick=true
                shift
                ;;
            --verbose)
                verbose=true
                shift
                ;;
            --fail-fast)
                fail_fast=true
                shift
                ;;
            --list)
                print_specs
                exit 0
                ;;
            --help|-h)
                print_usage
                exit 0
                ;;
            -*)
                echo "Unknown option: $1"
                print_usage
                exit 1
                ;;
            *)
                target_spec="$1"
                shift
                ;;
        esac
    done

    echo "=========================================="
    echo "Fortress Rollback TLA+ Verification"
    echo "=========================================="

    # Check prerequisites
    check_java
    download_tla_tools

    # Determine which specs to verify
    local specs_to_verify=("${SPECS[@]}")
    if [[ -n "$target_spec" ]]; then
        # Verify target spec exists
        local found=false
        for spec in "${SPECS[@]}" "${TRACE_CHECKS[@]}"; do
            if [[ "$spec" == "$target_spec" ]]; then
                found=true
                break
            fi
        done

        if [[ "$found" == "false" ]]; then
            echo -e "${RED}Error: Unknown spec '$target_spec'${NC}"
            print_specs
            exit 1
        fi

        if [[ "$target_spec" == "SyncHandshakeV1TraceContract" || \
            "$target_spec" == "CoordinatedDropTraceContract" ]]; then
            specs_to_verify=()
        else
            specs_to_verify=("$target_spec")
        fi
    fi

    # Apply quick mode settings
    if [[ "$quick" == "true" ]]; then
        echo -e "${YELLOW}Quick mode: using reduced bounds${NC}"
        export TLA_DEPTH="${TLA_DEPTH:-100}"
    fi

    echo ""

    # Verify each spec
    local any_failed=false
    for spec in "${specs_to_verify[@]}"; do
        if ! verify_spec "$spec" "$quick" "$verbose"; then
            any_failed=true
            if [[ "$fail_fast" == "true" ]]; then
                echo -e "${RED}Stopping early due to --fail-fast${NC}"
                break
            fi
        fi
        echo ""
    done

    # The handler-disabled mutation is part of the base handshake gate. Run it
    # in full-suite CI and whenever the base spec is selected explicitly.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        : # A prior failure already requested an immediate stop.
    elif [[ -z "$target_spec" || "$target_spec" == "SyncHandshakeV1" ]]; then
        if ! verify_sync_handshake_handlers_disabled "$verbose"; then
            any_failed=true
        fi
        echo ""

    fi

    # The trace contract is also independently selectable for its fast spike gate.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "SyncHandshakeV1" || \
        "$target_spec" == "SyncHandshakeV1TraceContract" ]]; then
        if ! verify_sync_handshake_trace_contract "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # Runtime coordinated-drop refine the digest gate and commit/freeze boundary.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "CoordinatedReadyDigest" || \
        "$target_spec" == "CoordinatedDropTraceContract" ]]; then
        if ! verify_coordinated_drop_trace_contract "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The graceful-drop mutation is part of the coordinated barrier gate.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "CoordinatedPeerDrop" ]]; then
        if ! verify_coordinated_peer_drop_immediate_min "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "CoordinatedPeerDropFair" \
            "CoordinatedPeerDrop" "CoordinatedPeerDrop_Fair.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "CoordinatedPeerDropFaults" \
            "CoordinatedPeerDrop" "CoordinatedPeerDrop_Faults.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The pre-#530 provisional-count regression is part of the ready-digest gate.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "CoordinatedReadyDigest" ]]; then
        if ! verify_coordinated_ready_digest_provisional_counts "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The additive-multiset regression is part of the checksum-basis gate.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "ChecksumBasis" ]]; then
        if ! verify_checksum_basis_blind "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The membership-chain gate: the pre-#980 survivor-only quorum must fork
    # a four-member epoch, and the shipped rule must still shrink the chain to
    # its bound (non-vacuity), so a guard that stops chained removals early
    # cannot pass both checks.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "MembershipEpochChain" ]]; then
        if ! verify_expected_violation "MembershipEpochChainParticipantQuorum" \
            "MembershipEpochChain" "MembershipEpochChain_ParticipantQuorum.cfg" \
            "NoForkedEpoch" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "MembershipEpochChainWitness" \
            "MembershipEpochChain" "MembershipEpochChain_Witness.cfg" \
            "NeverReachesMinEpoch" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The #573 certificate-agreement gate: honest inputs also agree on the full
    # histories, each weakened rule splits the survivors, equivocation below the
    # cut escapes the digest, and everybody can finish (non-vacuity).
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "RemovalCertificateAgreement" ]]; then
        if ! verify_companion "RemovalCertificateAgreementHonest" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_Honest.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementSmallQuorum" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_SmallQuorum.cfg" \
            "OneDigestPerCut" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementCountByCut" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_CountByCut.cfg" \
            "OneDigestPerCut" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementVoteAgain" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_VoteAgain.cfg" \
            "OneCertificate" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementBelowCut" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_BelowCut.cfg" \
            "FullHistoriesAgree" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementWitness" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_Witness.cfg" \
            "NobodyFinishes" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalCertificateAgreementLiar" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_Liar.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalCertificateAgreementLyingCoordinator" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_LyingCoordinator.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalCertificateAgreementTwoSurvivors" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_TwoSurvivors.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalCertificateAgreementThreeSurvivorsTwoVotes" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_ThreeSurvivorsTwoVotes.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementTwoSurvivorsOneVote" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_TwoSurvivorsOneVote.cfg" \
            "OneCertificate" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalCertificateAgreementThreeSurvivorsTwoVotesLiar" \
            "RemovalCertificateAgreement" "RemovalCertificateAgreement_ThreeSurvivorsTwoVotesLiar.cfg" \
            "OneCertificate" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The #1317 gate: inputs before the cut agree although one participant hands over
    # false ones. The rule before #1317, inventories that claim handed-over inputs,
    # and forged votes split the survivors. Everybody can finish (non-vacuity).
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "RemovalHistoryAgreement" ]]; then
        if ! verify_companion "RemovalHistoryAgreementThreeSurvivors" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_ThreeSurvivors.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalHistoryAgreementHonest" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_Honest.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RemovalHistoryAgreementHonestMissingReports" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_HonestMissingReports.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalHistoryAgreementLastInput" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_LastInput.cfg" \
            "SameHistory" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalHistoryAgreementHeldInventory" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_HeldInventory.cfg" \
            "SameHistory" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalHistoryAgreementForged" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_Forged.cfg" \
            "SameHistory" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RemovalHistoryAgreementWitness" \
            "RemovalHistoryAgreement" "RemovalHistoryAgreement_Witness.cfg" \
            "NobodyFinishes" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The #1338 gate: reopening a slot during a join loses no input, no wrong state stays, and the
    # join ends without a timeout. Each part of the rule is needed. A survivor that never answers
    # blocks the join, and going on without it can leave an honest one behind.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "ReopenHistory" ]]; then
        if ! verify_companion "ReopenHistoryLive" \
            "ReopenHistory" "ReopenHistory_Live.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "ReopenHistoryLiveHost" \
            "ReopenHistory" "ReopenHistory_LiveHost.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "ReopenHistoryWaitProcessed" \
            "ReopenHistory" "ReopenHistory_WaitProcessed.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryForget" \
            "ReopenHistory" "ReopenHistory_Forget.cfg" \
            "NothingIsMissing" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryForgetOnRetry" \
            "ReopenHistory" "ReopenHistory_ForgetOnRetry.cfg" \
            "NothingIsMissing" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryWaitConfirmed" \
            "ReopenHistory" "ReopenHistory_WaitConfirmed.cfg" \
            "NothingIsMissing" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryForgetDue" \
            "ReopenHistory" "ReopenHistory_ForgetDue.cfg" \
            "NoWrongStateStays" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryEarlyServe" \
            "ReopenHistory" "ReopenHistory_EarlyServe.cfg" \
            "TheJoinerGetsIn" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryHopelessServe" \
            "ReopenHistory" "ReopenHistory_HopelessServe.cfg" \
            "TheJoinerGetsIn" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistorySilentHost" \
            "ReopenHistory" "ReopenHistory_SilentHost.cfg" \
            "TheJoinerGetsIn" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryPatientHost" \
            "ReopenHistory" "ReopenHistory_PatientHost.cfg" \
            "TheJoinerGetsIn" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistorySilentLiar" \
            "ReopenHistory" "ReopenHistory_SilentLiar.cfg" \
            "TheJoinerGetsIn" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryGoesAhead" \
            "ReopenHistory" "ReopenHistory_GoesAhead.cfg" \
            "EverybodyReopened" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "ReopenHistoryWitness" \
            "ReopenHistory" "ReopenHistory_Witness.cfg" \
            "NobodyNeedsTheHistoryTwice" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # The #995 relay-disengage gate. Certified regime: the rule and the
    # round-free bound pass, the mesh-agreed-only mutation cannot fail, both
    # disengage situations are reachable, and restoring uncertified adoption
    # diverges. Uncertified regime (DoubleFailureRelay): both weakened rules
    # fail; the rule's own positive config is large and runs manually.
    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "RelayDisengage" ]]; then
        if ! verify_companion "RelayDisengageOff" \
            "RelayDisengage" "RelayDisengage_Off.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_companion "RelayDisengageMeshAgreedOnly" \
            "RelayDisengage" "RelayDisengage_MeshAgreedOnly.cfg" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RelayDisengageWitness" \
            "RelayDisengage" "RelayDisengage_Witness.cfg" \
            "WitnessBothDropsFinalGateOff" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RelayDisengageWitnessReengage" \
            "RelayDisengage" "RelayDisengage_WitnessReengage.cfg" \
            "WitnessGateReengages" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "RelayDisengageUncertifiedFreeze" \
            "RelayDisengage" "RelayDisengage_UncertifiedFreeze.cfg" \
            "NoConfirmedDivergence" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    if [[ "$any_failed" == "true" && "$fail_fast" == "true" ]]; then
        :
    elif [[ -z "$target_spec" || "$target_spec" == "DoubleFailureRelay" ]]; then
        if ! verify_expected_violation "DoubleFailureRelayDisengageMeshAgreedOnly" \
            "DoubleFailureRelay" "DoubleFailureRelay_AsyncAckSoundRoundSeqMeshAgreedOnly.cfg" \
            "NoConfirmedDivergence" "$verbose"; then
            any_failed=true
        fi
        echo ""

        if ! verify_expected_violation "DoubleFailureRelayDisengageUncommitted" \
            "DoubleFailureRelay" "DoubleFailureRelay_AsyncAckSoundRoundSeqUncommitted.cfg" \
            "NoConfirmedDivergence" "$verbose"; then
            any_failed=true
        fi
        echo ""
    fi

    # Print summary
    print_summary

    # Exit with appropriate code
    if [[ "$any_failed" == "true" ]]; then
        exit 1
    fi
}

main "$@"
