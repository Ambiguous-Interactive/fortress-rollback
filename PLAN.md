# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #750 Make nightly census publishes idempotent for identical bytes and diagnostic for different duplicates. Claimed: ses_dbdf35edeffeTNGGnslj132H63 2026-12-04T17:18Z. Expires: 2026-12-04T20:18Z. Exit: identical duplicates return `Ok` with one artifact and no temp files, different duplicates fail with a duplicate-artifact diagnostic, concurrent identical/different writers have the pinned outcomes, and the simulation tests pass.

## Future

_None._
