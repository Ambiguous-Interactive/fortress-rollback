---
name: session-loop
description: "Run one agentic work session from triage to merged green PRs. Use when starting or coordinating a coding session, choosing unblocked work, auditing recent PR feedback, enforcing the 180-minute budget, or closing out with a synced repository. Do NOT use for feature design or deep code review; load dev-pipeline, code-review, or the owning area skill."
---

# Session Loop

One session = up to three items (operator, 2026-12-23), delivered as a sequence of PRs. The session
is closed when all of them are merged (operator, 2026-12-24).

## Authority

A session needs an approved item: a `PLAN.md` `Future` entry approved by a named maintainer or
coordinator, a maintainer comment/review on the issue or PR, or a red `main` that the session is
fixing forward. Labels alone are not approval. If the approval is missing, triage and stop; do not
implement speculative work.

The user's prompt can approve an item for the current session. Record that approval in the tracked
PR or issue; a local task card is not an approval record.

Production findings follow the [`bug-hunt`](../bug-hunt/SKILL.md#approval-operator-2026-12-08)
policy (operator, 2026-12-08). Writing the red test or benchmark for a suspected P0/P1 finding is
pre-approved. The P0/P1 fix is approved once evidence meeting that rubric row is recorded in the
issue. P2/P3 findings still need an operator comment, or a `PLAN.md` entry the operator added or
approved. A session never approves its own finding.

## Clock

The clock starts at the first user message and stops at 180 minutes. It is wall clock, not active
time. Reserve the last 30 minutes for closeout.

| Window | Phase | Gate |
| --- | --- | --- |
| 0–20 | Sync and triage | Git synced; main CI state; open PRs; open issues; 5-day feedback audit; candidate queue |
| 20–40 | Deep analysis (only if no work) or task card | At most three evidence-backed findings; pick one; claim it |
| 40–130 | Implement red to green | Failing test or repro first; fast tier; checkpoint at 120 |
| 130–150 | Full validation and open PR | Full tier, preflight, triggered lanes; one PR |
| 150–165 | Review and merge cycle | At most 10 review rounds and 10 CI rounds; merge queue |
| 165–180 | Closeout | PLAN, progress log, git sync, branch cleanup, handoff |

Cutoffs:

- Do not open a PR after T+150.
- Do not start a merge attempt after T+165.
- If a cutoff is missed, commit session-owned changes as a WIP commit, push the branch, and write
  the handoff. Preserve unrelated user changes. Then renew the lease.

The windows describe the first PR. Later PRs repeat the implement, validate, and review phases within
the same cutoffs.

The session is closed only when every PR it intended is merged (operator, 2026-12-24). To renew the
lease after a missed cutoff or an expiry, run `close`, then `start` with a new session ID; the same
ID keeps the old clock. Update the expiry on each claim, finish the intended PRs, and add no new
items. The OpenCode plugin blocks the shell at 180 minutes, so there run `close` before that, or
continue from the handoff in a new chat.

If the OpenCode session-budget plugin is active, it emits the clock and interrupts at 180 minutes.
After the limit it allows only an explicit read-only tool allowlist; unknown and custom tools are
blocked. If the tool guard cannot register, it removes mutating tools from the model request and
refuses new prompts. In other harnesses, run `scripts/ci/session-budget.py start`, `check`, and
`claim-pr` at the same boundaries; `start` takes over an idle or expired lease automatically. Run
`close` during closeout, but a missed close does not block the next session. Do not rely on writing
files after 180 minutes; write the handoff by 165.

## Enforcement

The budget is a **session lease** in `progress/.session-budget.json`, shared by the OpenCode plugin
and `scripts/ci/session-budget.py`. The plugin starts it on the first prompt. The same chat never
resets its clock. A new chat takes the lease over automatically when the previous owner is idle, the
lease has expired, or the previous owner has been inactive for the handoff window. Child and
subagent sessions inherit their parent's lease, so starting new work needs no manual command.

```bash
python3 scripts/ci/session-budget.py start --id session-<id> --minutes 180 --max-prs 3
python3 scripts/ci/session-budget.py check
python3 scripts/ci/session-budget.py claim-pr --id <session_id from check --json> --number <PR>
python3 scripts/ci/session-budget.py touch --id <session_id from check --json>
```

Use the exact `session_id` that `check --json` prints. OpenCode IDs look like `ses_...`; do not
add a `session-` prefix to them.

The plugin blocks mutating tools at 180 minutes and leaves read-only inspection available. It warns
after the last allowed claimed PR but keeps the tools needed to finish that PR. The operator never
has to run `close`: a new session hands itself off automatically. At closeout the agent runs `close`
so the next session starts with a clean lease, but a missed close only delays the handoff until the
lease is idle or expired.

The rolling three-hour, two-PR CI window and its PR-body session marker were removed by operator
request on 2026-11-26. The lease still enforces the 180-minute clock and the per-session claimed-PR
count; the three-item session cap and the merge order remain prose rules.

## Step 1: Sync and triage

```bash
git fetch --prune origin
git status --short --branch
git rev-list --left-right --count origin/main...HEAD
```

Confirm the worktree is clean and local `main` matches `origin/main`. Preserve unrelated user
changes; do not stash, reset, or overwrite them without asking.

Scheduled workflows are not required checks, and the helper reads the working tree's
`.github/workflows`, so run it from the clean, synced checkout:

```bash
python3 scripts/ci/vscode-github-token.py exec -- \
  python3 scripts/ci/check-scheduled-workflows.py
```

The helper lists every workflow with a `schedule:` trigger and fails when the latest run on `main`
is not `success`, `skipped`, or `neutral`. Queued and in-progress runs are not green. It evaluates
the latest run whatever its trigger, so a later green push can mask an older schedule-only failure
(#718). A red or pending scheduled lane is still main CI debt even when the merge gate is green:
triage it before new feature work and file the follow-up when it is not this session's item.

Triage in this order:

1. Red `main` at HEAD, caused by a recent merge, or a red/pending scheduled lane reported above.
2. Open authored PRs from previous sessions, then unresolved review threads from PRs updated in the
   last five days.
3. Approved `PLAN.md` or maintainer-approved issues, including the production queue (#903) and
   P0/P1 findings approved under the `bug-hunt` rule (rubric-row evidence recorded in the issue).
   Production items rank ahead of the tooling queue (operator, 2026-12-08).
4. Correctness, consistency, or CAP findings with evidence. Within tiers 4 to 7, the `bug-hunt`
   rubric orders production findings, so a P1 speed item outranks a P2 correctness item.
5. Missing test, simulation, or determinism coverage for a real failure mode.
6. Cross-platform gaps.
7. Performance or allocation issues with a benchmark.
8. Documentation, changelog, skills, or CI quality.

## Step 2: Pick the next item

Pick the highest-priority **unblocked** item. Start the next one only when this item's PR is open and
fully validated locally. Related follow-ups are allowed in the same PR only when they share the same root cause and files and keep the
diff under about 400 net lines.

Blocked means: waiting on a maintainer decision, missing credentials, a red dependency that is not
this session's item, or an approval that exists only in a local note. File or update the issue and
choose the next item; do not start speculative work.

### Further PRs

Prepare a session's PRs as a sequence (operator, 2026-12-24). A later PR may be opened before the
earlier one merges when all of these hold:

- The PRs have a stated order, and each later PR names the one it waits for.
- They merge in that order. After each merge, rebase the next one and get its CI green again.
- The next item is approved, unblocked, and has its own task card.

Maximum three items per session. A PR that only unblocks another one, such as a toolchain fix, does
not count as an item, and neither does a PR carried over from a previous session. Taking further
items is optional.

The lease records at most three claimed PRs, so claim item PRs only and list the others in the
progress log. The three-item cap is a prose rule; a missing claim is not permission to exceed it.

## Step 3: Deep analysis (only if no work)

Timebox to 30 minutes. Run one [`bug-hunt`](../bug-hunt/SKILL.md#lenses) lens over `src/` and use
its rubric and finding format. Look for evidence, not a wish list:

- **Correctness:** frame arithmetic, overflow, replay, checksum basis, terminal epochs, membership.
- **CAP/PACELC:** split-brain, quorum loss, coordinator isolation, fail-closed behavior, liveness,
  observability.
- **Tests:** missing boundary, property, deterministic simulation, or mutation coverage; shrink
  determinism; N-player, hot-join, spectator, and heal paths.
- **Cross-platform:** the trigger table below.
- **Performance:** per-poll work, clones, unbounded journals, allocation bounds; require a benchmark.

Output at most three findings. Each needs file/line, a concrete failure mode, a repro or benchmark,
and a falsifiable acceptance criterion. File issues for the ones not picked. If nothing is found,
record the negative results and stop; do not invent work.

## Step 4: Task card and claim

Use [`assets/task-card.md`](../fortress-development/assets/task-card.md) and the session card at
[`assets/session-card.md`](assets/session-card.md). The task card is a working note, not an
approval.

Claim the item where other sessions can see it:

- Comment on the issue with a marker, the session ID, the start time, and the expiry (start + 3
  hours).
- If the item is approved queue work, add one `PLAN.md` `In progress` entry with `Claimed:`,
  `Expires:`, and `Exit:` fields.
- Do not claim an issue with an open PR or an active, unexpired claim by another session.

A claim older than three hours is expired. Comment that the claim expired, take it over, and record
the takeover in the progress log.

Record the baseline before editing: commit, main CI state, relevant test count, benchmark, mutation
report, and the exact command used.

## Step 5: Implement red to green

- Write the failing test or repro first. Record the command and the failure, and confirm it fails
  for the intended reason.
- For a refactor, record characterization or differential evidence first.
- For an add/upgrade, record the baseline and the owning check.
- Implement the smallest change that addresses the class, not just the example. For a fix, answer the
  three questions of [Phase 5](../investigation/SKILL.md#phase-5-close-the-class) in the PR.
- Run the fast tier after edits:

```bash
cargo fmt --all -- --check
cargo c
cargo tf
```

- Checkpoint at 120 minutes. If the change is not green, re-scope; do not start a third attempt at
  the same approach.

Keep behavior changes and refactors separate. Commit small, coherent commits once green. Record red
evidence before the fix.

## Step 6: Green PR cycle

Before opening the PR, run the full tier and the owning checks:

```bash
cargo fmt --all -- --check
cargo tfull
cargo test --doc
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items
python3 scripts/ci/agent-preflight.py --full --auto-fix
```

Add the WASM or deep lane when the trigger table requires it. Do not open a PR with a known failing
required check.

The PR must state the goal, evidence, risks, rollback, and the item link, and fill
`.github/PULL_REQUEST_TEMPLATE.md`. Do not check boxes for checks that were not run. After opening
an item's PR, run
`python3 scripts/ci/session-budget.py claim-pr --id <session_id from check --json> --number <PR>`
so the lease records it.

### Enqueue, never `gh pr merge`

`main` uses a merge queue. `gh pr merge <n> --squash --delete-branch` (and every other strategy
flag) prints `The merge strategy for main is set by the merge queue`, then **closes the pull
request unmerged** and can delete its head branch (gh 2.46; issue #614). Enqueue instead:

```bash
scripts/ci/merge-pr.sh <pr-number>
```

The helper reads the PR, refuses a draft, non-`CLEAN`, or closed PR, enqueues through the GraphQL
`enqueuePullRequest` mutation (pinned to the reviewed head with `expectedHeadOid`) without a
strategy or branch deletion, and exits `0` only after `state` is `MERGED` with a non-null
`mergedAt`. Exit `1` means it refused the head (draft, non-`CLEAN`, or closed PR), the queue entry
became `UNMERGEABLE` or left the queue without merging, or an API/auth/network call failed; read
the stderr line. Exit `2` means it did not merge before the timeout (normally it is still
queued), so keep the branch and poll again. Never use `gh pr merge` or `--delete-branch` on this
repository; delete a branch only after `mergedAt` is non-null.

### Patch PR bodies, never `gh pr edit`

gh 2.46 also fails `gh pr edit <n> --body-file <file>`, exits non-zero, and **leaves the body
unchanged** (issue #653):

```text
GraphQL: Projects (classic) is being deprecated in favor of the new Projects experience, see:
https://github.blog/changelog/2024-05-23-sunset-notice-projects-classic/.
(repository.pullRequest.projectCards)
```

Patch through REST with the helper, which reads the stored body back and fails loudly on a
mismatch:

```bash
python3 scripts/ci/edit-pr-body.py <pr-number> --body-file /tmp/opencode/pr-body.md
```

Never trust a bare `gh pr edit` exit status or a hand-rolled PATCH that does not re-read the body.

Review and CI budget:

- At most 10 review rounds and 10 CI rounds per PR (operator, 2026-12-24). At the limit, ask the
  operator; the session stays open.
- Fix Critical and Major findings; record Minor findings as issues unless they affect correctness.
- Poll checks at 10-minute intervals, not with a watch loop.
- Do not sit idle during CI: prepare or validate the next PR in the sequence.

## Main CI policy

The PR head and the merge queue are the gate. Main CI is post-merge verification, not a session
blocker.

- At session start, check the latest `main` runs, including scheduled lanes via
  `scripts/ci/check-scheduled-workflows.py`. A red `main` caused by a recent merge, or a red
  scheduled lane that has no other owner, is the session's item.
- After merge, do not poll `main`. Record "main CI pending" in the progress log. Go on to the
  next intended PR; when all are merged, close out.
- The next session checks `main` first. If it is red, it fixes that first, then finishes
  carried-over PRs, and takes no new items.
- A cancelled job is not green. Classify it as infrastructure, timeout, or a real failure before
  calling it a flake.

## Five-day feedback audit

Run this every session, even when other work is available.

1. List every PR updated in the last five days, merged and open.
2. Fetch unresolved, non-outdated review threads plus issue comments after the last review. Ignore
   bot receipts and comments that are already answered.
3. Verify each finding against current `HEAD`; a merged PR may already contain the fix.
4. Classify: fixed, still valid, or obsolete. Reply with evidence and resolve fixed and obsolete
   threads.
5. Fix at most one still-valid item this session. File the rest as issues with file/line, a failure
   mode, and a repro.
6. If the fix is a follow-up PR, run the same audit on its feedback before merge.

A green merge is not proof that feedback was addressed. Unresolved threads and post-merge comments
are the source of truth.

## CAP and PACELC gate

Classify the operation before changing protocol or session behavior:

| Operation | Posture | Rule |
| --- | --- | --- |
| Membership and confirmation | PC/EC | Fail closed; strict-majority certificate; document the availability cost |
| Input exchange | AP/EL | Rollback reconciles; predict within bounds |
| Telemetry and presentation | PA/EL | Stale data is acceptable; never affects simulation |

If the posture changes, add a row to [`docs/specs/consensus-posture.md`](../../../docs/specs/consensus-posture.md)
and test the partition matrix: minority, majority without authority, isolated coordinator, fallback
takeover, heal, split view, delayed and duplicated control messages.

## Cross-platform gate

| Change touches | Must run |
| --- | --- |
| Wire, hash, serialization | s390x big-endian codec and replay; wasm32 codec; native golden |
| Floats, schedule, time | aarch64 and i686; wasm; injected `TestClock`; no `mul_add` unless proven bit-identical |
| Sessions, hot-join, membership | wasm browser; Godot native and Emscripten, threaded and non-threaded |
| Performance or allocation | Native benchmark and wasm size/benchmark; allocation-contract check |
| Docs or CI only | Owning checks: `actionlint`, links, rumdl |

Rust specifies `mul_add` as a single-rounded fused operation; a software fallback still implements
the fused result. Do not assume a separate `a*b + c` expression produces the same bits, because
compilers may contract it, and do not assume transcendentals are shared across targets. `sqrt` is
correctly rounded, not mathematically exact. Keep the repository's `mul_add` restriction until each
target has pinned evidence. Record which lanes ran; do not claim a lane that was skipped.

## Step 7: Closeout

1. Remove the `PLAN.md` `In progress` entry in the same change that finishes the work.
2. Write `progress/session-<id>-<brief>.md` with baseline, hypothesis, red and green evidence,
   decisions, negative results, timings, PR and CI rounds, main CI state, and residual risk.
3. Sync the repository:

   ```bash
   git fetch --prune origin
   git checkout main
   git pull --ff-only
   git rev-list --left-right --count origin/main...HEAD
   git status --porcelain
   ```

   Expect `0 0` and an empty status. Delete local and remote feature branches after merge.
4. Close out only when every intended PR is merged. If the session is interrupted before that, push
   the branches and name the PRs, in order, in the handoff. The next session finishes them first.
5. Release the lease for the next session:

   ```bash
   python3 scripts/ci/session-budget.py close --id <session_id from check --json>
   ```

   This is an agent closeout step, not an operator step. Use the session ID from
   `session-budget.py check --json`; `close` refuses a lease owned by another session. If it is
   missed, the next session takes over automatically once this lease is idle or expired.
6. Do not start new items after T+180.

## Metrics

Record per session:

- wall time and phase timings
- PRs opened and merged
- review rounds, CI rounds, and CI wait minutes
- unresolved review threads older than five days
- main CI state at start and end
- tests added, mutation or coverage delta
- context size: `GOAL.md` words, skill count and words, always-on description words

Evaluate a policy change over five sessions. Keep it only if it reduces stale threads or red `main`
without a comparable loss of merged work; otherwise adjust or revert.

## Plan hygiene

`PLAN.md` is an execution queue, not an archive. Keep only approved `In progress` and ordered
`Future` items. Each item needs an outcome and a falsifiable exit criterion. Remove completed items
in the same change that finishes them. Never commit `GOAL.md` or `progress/`.

`In progress` holds at most one item, the one being implemented. The claim on its issue tracks an item
whose PR is open:

```text
- [ ] #548 Split the Windows Miri misc lane. Claimed: session-20261123-1200 2026-11-23T12:00Z. Expires: 2026-11-23T15:00Z. Exit: cold-cache merge-queue run completes without cancellation.
```

Run `python3 scripts/hooks/check-plan-hygiene.py` before handoff.

## Anti-patterns

- Starting another item while the current one fails local validation or has an unaddressed CI failure.
- Waiting on post-merge main CI.
- Opening a PR before local full validation.
- Fixing unrelated feedback threads in one PR to save a session.
- Drive-by refactors outside the task card.
- Calling a cancelled or skipped check green.
- Reporting a policy or benchmark win without the command, counts, and environment.

## References

- Project policy: [`fortress-development`](../fortress-development/SKILL.md)
- Production priority and audits: [`bug-hunt`](../bug-hunt/SKILL.md)
- Pipeline phases: [`dev-pipeline`](../dev-pipeline/SKILL.md)
- Review gates: [`review-readiness`](../review-readiness/SKILL.md), [`code-review`](../code-review/SKILL.md)
- High-risk review: [`adversarial-review`](../adversarial-review/SKILL.md), [`adversarial-handoff`](../adversarial-handoff/SKILL.md)
- Testing: [`testing`](../testing/SKILL.md), [`mutation-testing`](../mutation-testing/SKILL.md), [`dst`](../dst/SKILL.md)
- Determinism and portability: [`determinism`](../determinism/SKILL.md), [`cross-platform`](../cross-platform/SKILL.md), [`wasm`](../wasm/SKILL.md)
- Consensus posture: [`docs/specs/consensus-posture.md`](../../../docs/specs/consensus-posture.md)
