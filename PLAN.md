# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] Clear the seven python CodeQL results that turned `main` red in run 46225272808 without weakening the tests. Claimed: session-ses_dda51fe71ffe360eS9GZHY1XwI 2026-11-29T05:05:00Z. Expires: 2026-11-29T08:00:00Z. Exit: a dispatched `CI - CodeQL` run on the branch head reports no python findings.

## Future

_None._
