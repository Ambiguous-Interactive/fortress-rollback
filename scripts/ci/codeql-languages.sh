#!/bin/bash
# Select the CodeQL language matrix for the current GitHub event.
#
# Pull requests and main pushes only reach this workflow when they touch
# scripts/** or .github/**, where the cheap `actions` and `python` analyses can
# catch test-only findings before they merge. Rust analysis compiles the crate,
# so it stays on the weekly schedule and manual dispatch.
#
# Usage:
#   codeql-languages.sh [event-name]
#
# The event name argument is for local reproduction; the workflow relies on the
# GitHub-provided GITHUB_EVENT_NAME. An unknown or missing event fails closed.
#
# Environment:
#   GITHUB_EVENT_NAME  Event name when no argument is supplied.
#   GITHUB_OUTPUT      File receiving `languages=<json array>` (required).

set -euo pipefail

event_name="${1:-${GITHUB_EVENT_NAME:-}}"
output="${GITHUB_OUTPUT:?GITHUB_OUTPUT must be set}"

if [[ -z "$event_name" ]]; then
    echo "error: missing GitHub event name" >&2
    exit 1
fi

case "$event_name" in
    pull_request | push)
        languages='["actions","python"]'
        ;;
    schedule | workflow_dispatch)
        languages='["actions","python","rust"]'
        ;;
    *)
        echo "error: unsupported CodeQL event '$event_name'" >&2
        exit 1
        ;;
esac

printf 'languages=%s\n' "$languages" >>"$output"
