# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved production queue (operator, 2026-12-08), tracked in #903. The proof-drift queue (#580,
> operator 2026-11-26) stays approved and is tracked in its issue. One item per session, one PR,
> 180-minute budget. Scope, evidence, red/green steps, and stop conditions live in each issue. Read
> `AGENTS.md` and the `session-loop`/`bug-hunt` skills first.

## In progress

_None._

## Future

Production queue, approved by the operator on 2026-12-08: correctness and speed interleaved by
impact, ranked by the `bug-hunt` rubric, mirrored in #903. One PR each. Suspected items go red-first;
perf items land with their benchmark.

Refreshed 2026-12-13 from a four-lens pass (#903 comment 7667080449). The operator's prompt that
day approves working this list in order; a P0/P1 fix still needs its red test or benchmark first.

1. #980 P0 (confirmed red, branch `test/980-split-brain-red`): N=4 staggered 2|2 partition certifies
   both halves. Exit: the red test passes with a whole-epoch witness majority for excused
   certificates, plus a TLA+ row for removals across a split.
2. #986 P1 (suspected, speed): post-drop per-slot endpoint walk. Exit: a post-drop N=16 cachegrind
   row within 5% of the healthy N=15 row, or the issue re-ranks below 20%.
3. #981 P2: a recording hot-join joiner records from frame 0. Exit: `skipped_frames == 0` (or a
   build-time `NotSupported`) on the 2-peer and N-peer paths.
4. #982 P2: `FrameDecoder` reserves the declared payload on the prefix. Exit: capacity after a
   4-byte prefix is at most 4096 bytes; a 1 MiB frame in 1 KiB pieces still decodes.
5. #983 P2: `decode_bounded` absolute limit. Exit: an 8-byte `String` blob errs with at most 64 KiB
   allocated.
6. #984 P2: a silent non-coordinator halts the majority. Exit: the N=5 red test certifies D, then E.
7. #985 P2: certificate corroboration counts roster slots. Exit: the removed target fails closed and
   acks within 1 s.
8. #933 P3: three advance error paths. Exit: the three named red tests pass.
