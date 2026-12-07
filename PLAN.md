# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #830 Extract the spectator disconnect-witness/freeze-convergence block into `src/sessions/p2p_spectator_session/convergence.rs`. Claimed: ses_db1ea61f3ffeb4dNGktoJHI6Mq 2026-12-07T02:32Z. Expires: 2026-12-07T05:32Z. Exit: moved text identical after visibility normalization, public API and test FQNs unchanged, full validation passes, and `p2p_spectator_session.rs` drops below 2,000 lines.

## Future

_None._
