# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #665 Reconcile the pinned TLA+ tools digest with upstream release metadata. Claimed: ses_dcca547b4ffeEZbFM8Tu2QStsu 2026-12-01T20:37Z. Expires: 2026-12-01T23:37Z. Exit: a wrong or drifted pin fails one `error:` line naming the version, the pinned digest, and the upstream digest; fixture tests cover match, mismatch, and missing metadata; the pin and rotation guidance match the official v1.8.0 asset.

## Future

_None._
