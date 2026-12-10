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

- [ ] #896 P3 speed (re-ranked from P2 on 2026-12-09: no measurable gain from a prototype on a
  loaded runner): one confirmed-frame fold per live advance. Exit: a quiet-runner or
  instruction-count benchmark shows at least a 5% `advance_frame warmed_mesh` gain, and a
  differential test shows identical results.
- [ ] #901 P3 bundle, including #871 crate size, which needs an operator decision. Exit: each line
  is fixed or closed with a reason.
