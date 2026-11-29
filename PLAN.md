# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #676 Add deterministic frozen-clock witnesses to the receive, idle-spectator, and spectator-host allocation fixtures. Claimed: ses_dd78a3400ffef2HxvBgBjvMY5l 2026-11-29T17:59Z. Expires: 2026-11-29T20:59Z. Exit: deleting any one fixture's clock injection fails deterministically at that fixture's witness; restoring it passes with unchanged ceilings.

## Future

_None._
