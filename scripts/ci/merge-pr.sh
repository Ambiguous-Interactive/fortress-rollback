#!/bin/bash
# Enqueue a ready pull request on this repository's merge queue, safely.
#
# `gh pr merge <n> --squash --delete-branch` targets a queue-protected branch by
# strategy, so gh 2.46 prints "The merge strategy for main is set by the merge
# queue" and then closes the pull request unmerged (and can delete its head
# branch). See issue #614. This helper never selects a merge strategy, never
# deletes a branch, and only reports success after `mergedAt` is non-null.
#
# Usage:
#   scripts/ci/merge-pr.sh [options] <pr-number>
#
# Options:
#   --repo OWNER/REPO  Repository to target (default: the current gh repository)
#   --timeout SECONDS  Give up polling after SECONDS (default: 1800)
#   --poll SECONDS     Poll interval in seconds (default: 10)
#   -h, --help         Show this help
#
# Exit codes:
#   0  the pull request merged
#   1  refused or failed (closed, draft, not CLEAN, unmergeable, API error)
#   2  the pull request did not merge before the timeout; do not delete the branch
#   64 usage error

set -euo pipefail

EXIT_REFUSED=1
EXIT_STILL_QUEUED=2
EXIT_USAGE=64

REPO=""
TIMEOUT_SECONDS=1800
POLL_SECONDS=10
MAX_TIMEOUT_SECONDS=86400
MAX_POLL_SECONDS=3600
PR_NUMBER=""

PR_QUERY='query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){id number state isDraft mergeStateStatus mergedAt url headRefName headRefOid baseRefName mergeQueueEntry{state position}}}}'
ENQUEUE_MUTATION='mutation($id:ID!,$expectedHeadOid:GitObjectID!){enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$expectedHeadOid}){mergeQueueEntry{state position}}}'

usage() {
    cat <<'EOF'
Usage: scripts/ci/merge-pr.sh [options] <pr-number>

Options:
  --repo OWNER/REPO  Repository to target (default: the current gh repository)
  --timeout SECONDS  Give up polling after SECONDS (default: 1800)
  --poll SECONDS     Poll interval in seconds (default: 10)
  -h, --help         Show this help

Exit codes:
  0  the pull request merged
  1  refused or failed (closed, draft, not CLEAN, unmergeable, API error)
  2  the pull request did not merge before the timeout; do not delete the branch
  64 usage error
EOF
}

fail() {
    printf 'merge-pr: %s\n' "$*" >&2
    exit "$EXIT_REFUSED"
}

usage_error() {
    printf 'merge-pr: %s\n\n' "$*" >&2
    usage >&2
    exit "$EXIT_USAGE"
}

is_positive_integer() {
    [[ "$1" =~ ^[1-9][0-9]*$ ]]
}

while (($# > 0)); do
    case "$1" in
        --repo)
            (($# >= 2)) || usage_error "--repo requires OWNER/REPO"
            REPO="$2"
            shift 2
            ;;
        --timeout)
            (($# >= 2)) || usage_error "--timeout requires seconds"
            TIMEOUT_SECONDS="$2"
            shift 2
            ;;
        --poll)
            (($# >= 2)) || usage_error "--poll requires seconds"
            POLL_SECONDS="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        --*)
            usage_error "unknown option: $1"
            ;;
        *)
            [[ -z "$PR_NUMBER" ]] || usage_error "only one pull request number may be given"
            PR_NUMBER="$1"
            shift
            ;;
    esac
done

[[ -n "$PR_NUMBER" ]] || usage_error "a pull request number is required"
is_positive_integer "$PR_NUMBER" || usage_error "pull request number must be a positive integer"
is_positive_integer "$TIMEOUT_SECONDS" || usage_error "--timeout must be a positive integer"
is_positive_integer "$POLL_SECONDS" || usage_error "--poll must be a positive integer"
# Bound the digit count before arithmetic so an oversized value cannot overflow
# or be misread as an invalid base.
((${#TIMEOUT_SECONDS} <= 5)) \
    || usage_error "--timeout must be at most $MAX_TIMEOUT_SECONDS seconds"
((${#POLL_SECONDS} <= 4)) \
    || usage_error "--poll must be at most $MAX_POLL_SECONDS seconds"
((TIMEOUT_SECONDS <= MAX_TIMEOUT_SECONDS)) \
    || usage_error "--timeout must be at most $MAX_TIMEOUT_SECONDS seconds"
((POLL_SECONDS <= MAX_POLL_SECONDS)) \
    || usage_error "--poll must be at most $MAX_POLL_SECONDS seconds"

command -v gh >/dev/null 2>&1 || fail "gh is required to talk to GitHub"
command -v jq >/dev/null 2>&1 || fail "jq is required to read the API response"

if [[ -z "$REPO" ]]; then
    REPO="$(gh repo view --json nameWithOwner | jq -r '.nameWithOwner')" \
        || fail "cannot resolve the repository; pass --repo OWNER/REPO"
fi

[[ "$REPO" =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] \
    || usage_error "--repo must be OWNER/REPO"
OWNER="${REPO%%/*}"
NAME="${REPO#*/}"
[[ "$OWNER" != "." && "$OWNER" != ".." && "$NAME" != "." && "$NAME" != ".." ]] \
    || usage_error "--repo must be OWNER/REPO"

read_pr() {
    local response
    response="$(gh api graphql \
        -f "query=$PR_QUERY" \
        -F "owner=$OWNER" \
        -F "name=$NAME" \
        -F "number=$PR_NUMBER")" || return 1
    printf '%s' "$response" | jq -ec '.data.repository.pullRequest'
}

enqueue_pr() {
    gh api graphql \
        -f "query=$ENQUEUE_MUTATION" \
        -F "id=$1" \
        -F "expectedHeadOid=$2"
}

pr_json="$(read_pr)" \
    || fail "cannot read PR #$PR_NUMBER in $REPO (nonexistent, or gh auth/repository failure)"

pr_state="$(jq -r '.state' <<<"$pr_json")"
pr_url="$(jq -r '.url' <<<"$pr_json")"
head_branch="$(jq -r '.headRefName' <<<"$pr_json")"
head_oid="$(jq -r '.headRefOid' <<<"$pr_json")"
merged_at="$(jq -r '.mergedAt // empty' <<<"$pr_json")"

if [[ "$pr_state" == "MERGED" ]]; then
    [[ -n "$merged_at" ]] \
        || fail "GitHub reports PR #$PR_NUMBER MERGED without mergedAt; refusing to claim success"
    printf 'PR #%s is already merged at %s: %s\n' "$PR_NUMBER" "$merged_at" "$pr_url"
    exit 0
fi

[[ "$pr_state" == "OPEN" ]] \
    || fail "PR #$PR_NUMBER is $pr_state, not OPEN ($pr_url)"
[[ "$(jq -r '.isDraft' <<<"$pr_json")" == "false" ]] \
    || fail "PR #$PR_NUMBER is a draft; mark it ready before enqueueing"

queue_state="$(jq -r '.mergeQueueEntry.state // empty' <<<"$pr_json")"

if [[ -z "$queue_state" ]]; then
    merge_state="$(jq -r '.mergeStateStatus' <<<"$pr_json")"
    [[ "$merge_state" == "CLEAN" ]] \
        || fail "PR #$PR_NUMBER is not CLEAN (mergeStateStatus=$merge_state); resolve checks, review, or conflicts first"

    printf 'Enqueuing PR #%s (%s) on %s...\n' "$PR_NUMBER" "$head_branch" "$REPO"
    pr_id="$(jq -r '.id' <<<"$pr_json")"
    if ! enqueue_output="$(enqueue_pr "$pr_id" "$head_oid" 2>&1)"; then
        # The mutation can fail after the queue accepted the PR (for example a
        # retried or duplicate request). Re-read before treating it as fatal.
        pr_json="$(read_pr)" \
            || fail "enqueue failed and the PR state cannot be re-read: $enqueue_output"
        pr_state="$(jq -r '.state' <<<"$pr_json")"
        queue_state="$(jq -r '.mergeQueueEntry.state // empty' <<<"$pr_json")"
        # The PR can merge between the failed mutation and this re-read; that is
        # success, not an enqueue failure.
        if [[ "$pr_state" != "MERGED" && -z "$queue_state" ]]; then
            fail "enqueue failed: $enqueue_output"
        fi
    else
        queue_state="$(printf '%s' "$enqueue_output" \
            | jq -r '.data.enqueuePullRequest.mergeQueueEntry.state // empty' 2>/dev/null || true)"
        if [[ -z "$queue_state" ]]; then
            pr_json="$(read_pr)" \
                || fail "enqueue returned no queue entry and the PR state cannot be re-read"
            queue_state="$(jq -r '.mergeQueueEntry.state // empty' <<<"$pr_json")"
            if [[ -z "$queue_state" && "$(jq -r '.state' <<<"$pr_json")" == "OPEN" ]]; then
                fail "enqueue returned no merge-queue entry: $enqueue_output"
            fi
        fi
    fi
fi

START_SECONDS=$SECONDS
last_status=""
saw_queue_entry=0
missing_entry_polls=0
if [[ -n "$queue_state" ]]; then
    saw_queue_entry=1
fi
while :; do
    pr_json="$(read_pr)" \
        || fail "cannot read PR #$PR_NUMBER while waiting for the merge queue"
    pr_state="$(jq -r '.state' <<<"$pr_json")"
    merged_at="$(jq -r '.mergedAt // empty' <<<"$pr_json")"
    queue_state="$(jq -r '.mergeQueueEntry.state // empty' <<<"$pr_json")"
    merge_state="$(jq -r '.mergeStateStatus' <<<"$pr_json")"
    if [[ -n "$queue_state" ]]; then
        saw_queue_entry=1
        missing_entry_polls=0
    fi

    if [[ "$pr_state" == "MERGED" ]]; then
        [[ -n "$merged_at" ]] \
            || fail "GitHub reports PR #$PR_NUMBER MERGED without mergedAt; refusing to claim success"
        printf 'PR #%s merged at %s: %s\n' "$PR_NUMBER" "$merged_at" "$pr_url"
        printf 'The helper did not delete head branch %s; delete it only after confirming the merge.\n' "$head_branch"
        exit 0
    fi

    if [[ "$pr_state" == "CLOSED" ]]; then
        printf 'merge-pr: PR #%s closed before merging (state=%s, mergedAt=%s): %s\n' \
            "$PR_NUMBER" "$pr_state" "${merged_at:-null}" "$pr_url" >&2
        printf 'The head branch %s may already be deleted; recreate it before reopening.\n' \
            "$head_branch" >&2
        exit "$EXIT_REFUSED"
    fi

    if [[ "$queue_state" == "UNMERGEABLE" ]]; then
        fail "the merge-queue entry for PR #$PR_NUMBER is UNMERGEABLE; it will not merge"
    fi

    elapsed=$((SECONDS - START_SECONDS))
    remaining=$((TIMEOUT_SECONDS - elapsed))

    if [[ "$saw_queue_entry" == "1" && -z "$queue_state" && "$pr_state" == "OPEN" ]]; then
        # The queue drops the entry just before the PR flips to MERGED. The first
        # missing-entry read is therefore not proof of a dequeue; recheck once
        # after a poll before failing.
        if ((missing_entry_polls == 0)); then
            missing_entry_polls=1
            printf 'Waiting: queue entry disappeared; rechecking the PR state...\n'
            # The recheck is due even at the timeout boundary: the merge may have
            # completed just as the entry disappeared.
            if ((remaining > 0)); then
                if ((POLL_SECONDS < remaining)); then
                    sleep "$POLL_SECONDS"
                else
                    sleep "$remaining"
                fi
            fi
            continue
        fi
        fail "PR #$PR_NUMBER left the merge queue without merging; inspect it instead of deleting the branch"
    fi

    status="$pr_state/${queue_state:-not-queued}/$merge_state"
    if [[ "$status" != "$last_status" ]]; then
        printf 'Waiting: state=%s queue=%s mergeState=%s\n' \
            "$pr_state" "${queue_state:-not-queued}" "$merge_state"
        last_status="$status"
    fi

    if ((remaining <= 0)); then
        printf 'merge-pr: PR #%s did not merge after %ss (state=%s, queue=%s).\n' \
            "$PR_NUMBER" "$elapsed" "$pr_state" "${queue_state:-not-queued}" >&2
        printf 'The helper did not delete branch %s; poll again or inspect the PR rather than deleting it.\n' \
            "$head_branch" >&2
        exit "$EXIT_STILL_QUEUED"
    fi

    # Do not let a long poll interval overshoot the requested timeout.
    if ((POLL_SECONDS < remaining)); then
        sleep "$POLL_SECONDS"
    else
        sleep "$remaining"
    fi
done
