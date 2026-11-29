# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #658 Add `ASSUME IsFiniteSet(PEERS)` and prove `AtMostOneCommittedCut` unboundedly. Claimed: ses_ddb6a0bc2ffetFTzilZu7iY1b8 2026-11-29T00:46Z. Expires: 2026-11-29T03:46Z. Exit: `tlapm` verifies `Spec => []AtMostOneCommittedCut` with no omitted obligations, a targeted revert fails, and the full TLA suite passes; no PR-gate dependency is added.

## Future

_None._
