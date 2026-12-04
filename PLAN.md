# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #657 Pin the missing-jar guard-before-resolve ordering and the four TLC call topology in the coordinated-drop trace wrapper tests. Claimed: ses_dc07024c2ffewVINjDrFWsHR5w 2026-12-04T05:38Z. Expires: 2026-12-04T08:38Z. Exit: both assertions fail on the targeted mutation and pass on the current tree; focused pytest file and preflight stay green.

## Future

_None._
