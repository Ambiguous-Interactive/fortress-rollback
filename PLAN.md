# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

- [ ] #786 Add an independent golden corpus for `rle::encode` boundary shapes. Claimed: ses_dbd08e69dffeEw7GJEKaQvg8iz 2026-12-04T21:38Z. Expires: 2026-12-05T00:38Z. Exit: a `write_contiguous` mutation that both in-file differential tests still accept fails the new corpus test, and `python3 scripts/dev/rle_encode_golden.py --emit` reproduces `src/rle/encode_golden.rs` byte-for-byte.

## Future

_None._
