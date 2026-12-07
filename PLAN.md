# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #609 Add a recorded non-vacuity control to the 26 remaining `model_only` Z3 rows. Claimed: ses_db1ea61f3ffeb4dNGktoJHI6Mq 2026-12-07T01:25Z. Expires: 2026-12-07T04:25Z. Exit: every remaining `model_only` row in `tests/verification/z3.rs` has a positive reachability control, all 38 Z3 tests pass, and `model-impact.py check` plus plan hygiene stay green.

## Future

_None._
