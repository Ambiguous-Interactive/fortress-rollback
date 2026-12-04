# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #674 Put the periodic quality-report/keepalive path under an allocation contract with an advanceable clock. Claimed: ses_dbd08e69dffeEw7GJEKaQvg8iz 2026-12-04T22:36Z. Expires: 2026-12-05T00:36Z. Exit: one measured report exchange is pinned at 1 allocation / 960 bytes with a `sends_delta > 0` witness, two measured cycles do not grow, and an extra in-region allocation trips the ceiling.

## Future

_None._
