# Hot-Join Lifecycle

These notes explain the harder arguments behind hot-join and N-peer reactivation: when a serve may
open, how a survivor or joiner that missed an outcome decides what happened, and how each path fails
closed. They were moved out of the source comments in `src/sessions/p2p_session.rs`,
`src/sessions/p2p_session/hot_join.rs` and `src/network/protocol/mod.rs` so the published crate does
not ship them (#593); the code keeps a short summary. Labels such as S34, N4 or R3 name the design
sessions, chunks and rules that produced an argument.

In the text, `S` is the snapshot frame and `F` the activation frame: `F = S + 1` for an N-peer join,
and the snapshot frame itself for a 2-peer join. `f0` and `v0` are a slot's freeze frame and frozen
value before the attempt. "This" and "here" mean the function named under each heading.

## Re-simulation from the activation frame

Source: `P2PSession::poll_hot_join_host` in `src/sessions/p2p_session/hot_join.rs`.

Force the host to re-simulate from the activation frame F so its
prediction for the reactivated handle anchors at F.

The snapshot is the saved state at `F`, and the host is paused at a later
`current_frame`: usually `F + 1`, and more under sparse saving, or while
a removal is still due to be simulated again (see "Frames a 2-peer serve
can still re-simulate"). Without this, the host's first input request for
the reactivated handle is for `current_frame`, say F+1, which creates a
prediction anchored at F+1 and SKIPS frame F entirely. The joiner, however,
loads the snapshot at F and contributes its first real input for
frame F. That input arrives "late" (after the host predicted past
it) and is silently dropped by the input queue's prediction-frame
check (`add_input_by_frame` rejects an input whose frame != the
advanced `prediction.frame`). The host then permanently simulates
frame F with the *previous* occupant's stale frozen input instead
of the joiner's real one, diverging at F+1 onward — a desync that is
only masked when the stale value happens to reduce to the same
game-state as the joiner's real input.

Re-rooting the rollback at F (exactly the AI-takeover resimulation
mechanism) makes the host re-request `input(F)` first, anchoring the
prediction at F. `prediction.frame` then stays at F (the oldest
unconfirmed frame) until the joiner's real frame-F input arrives, so
that input is accepted and the standard misprediction -> rollback
path reconciles it — identical to how every other late remote input
is handled. `confirmed_frame` reports NULL here (the freeze barrier
folds the rebuilt endpoint's default `{connected, NULL}` cache —
NULL < F-1 < F, see "`N == 2` identity" in
[Confirmed-Frame Fold](confirmed-frame-fold.md)), so no frame
>= F is checksum-compared until reconciliation completes.

## The rule for reopening a slot

Source: `SyncLayer::reopen_player` in `src/sync_layer/freeze.rs`; `reopen_slot`, `try_open_npeer_serve` and
`drive_npeer_host_serve` in `src/sessions/p2p_session/hot_join.rs`; `connect_status_nudge_needed` in
`src/sessions/p2p_session/lifecycle.rs`; `recover_from` in `src/sessions/p2p_session/input_relay.rs`
(#1338, #1282).

When a player leaves, every survivor holds its inputs up to the cut, and the slot repeats the last one
from then on. When another player joins, each survivor reopens the slot. This empties the slot's queue. But
a survivor can still miss an input of a third player from before the cut, because that input is late, lost
or withheld. Once it arrives, the survivor simulates those frames again, and the game reads them as final.
Both need the slot's inputs from before the cut.

1. **A reopen forgets nothing.** The session keeps how the slot looked in every earlier frame that its queue
   still held, up to the length of the queue: the input, and whether the player was connected. It also
   keeps in mind which of these frames were simulated with a wrong input and still have to be corrected.
   A join that ends without success changes none of this, and the next reopen takes it over.
2. **A reopen waits for no input.** A survivor needs no confirmed frame for it. It still waits until the
   survivors agree on the cut and until its link to the joiner is up (see the next sections).
3. **A host serves no frame before a cut.** The snapshot at `S` cannot describe a slot that is frozen after
   `S`. So while a removed slot has its cut after the host's newest saved frame, the host opens no serve.
   Rule 4 would end such a serve at once, but the others would stop for it first.
4. **A serve without a snapshot ends at once if a later removal cuts after `S`.** Otherwise it could only
   wait for its timeout, and the match stands still meanwhile. The next serve gets a later `S`.
5. **A machine in a join keeps reporting.** The host stands still during a serve, so it has no new inputs, and
   those carry its report that the player was removed. A survivor that missed the report would refuse to
   reopen the slot. So the host repeats its reports until every survivor has answered, and a survivor
   until it hears how the join ended.
6. **A waiting host asks for what it misses.** It cannot send its snapshot before `S` is confirmed. If one
   player withholds an input up to `S`, the host asks the others for copies, although it is not far
   behind.

The host still sends its snapshot only when `S` is confirmed and no earlier frame has to be corrected. So a
join never ends before every survivor has reported all inputs up to `S`. A host of two machines has nobody
to wait for, but it must not hand over a state that it still has to correct either: the joiner would
keep it. So it serves the newest frame that is already right (`two_peer_activation_frame`). A removal has
the frame of the cut simulated once more, but if the host had predicted that input rightly, the frame after
the cut is right already, and a paused host that has saved it can serve it at once. If a frame up to the cut
was predicted wrongly, no frame after the cut is right before the game has simulated them again. If the
host was no further than the cut, or saves sparsely, it may not have saved a later frame yet. In these cases
it opens no serve before it has advanced and saved a right frame after the cut. From the frame after the cut
on, that takes one frame, or with sparse saving up to `max_prediction`. A host that was behind the cut needs
the frames up to there as well.

**Why not wait until the cut is confirmed?** That was the first idea (#1282). It is not enough. In 51 of 405
failed matches the cut was confirmed before the reopen, but in the same poll. The session had not simulated
the frame again, and the game had not read it. Waiting for that too is safe only if every machine saves every
frame, because sparse saving can go back further. And then the slowest link decides when a join can go on,
and a liar can make a link slow.

**What a liar can still do.**

- *Withhold its inputs.* The others pass them on, so the match goes on and the join ends. This has the
  limits of [withheld inputs](protocol-review.md#withheld-inputs). When the player leaves, one holder of the
  inputs is gone too. After it has left, one other machine must have them if three machines are left, and
  two if more are. Otherwise the match stops with or without a join. With three players it always does,
  because then only the liar has them.
- *Never answer the host.* Then no join ends while the liar plays, and each try stops the match until the
  serve times out (#1346). An honest survivor that the joiner cannot reach cannot answer either, and for
  the host the two look the same. If the host went on without an answer, it could admit a joiner whose
  inputs one honest survivor never gets, and then nobody could confirm a frame.
- *Leave during each serve and join again.* Each removal can end a serve.
- *Invent an input, with four machines.* The slot that opens does not count as a machine, so three are left,
  and there a single copy is enough. If an honest player is late by more than 250 ms and a round trip
  during a serve, the liar can forge its inputs up to `S`. See
  [withheld inputs](protocol-review.md#withheld-inputs) on three machines.

`specs/tla/ReopenHistory.tla` checks this with late and withheld inputs, corrections that are still due, a
crash during the join and a liar:

| Configuration | Result |
| --- | --- |
| `ReopenHistory`, `_Live`, `_LiveHost` | The rule: nothing is missing, no wrong state stays, and the join ends without a timeout. In `_LiveHost` the host is the victim |
| `_Forget`, `_ForgetOnRetry`, `_ForgetDue` | Without a part of rule 1, an input is missing or a wrong state stays |
| `_WaitConfirmed` | Waiting until the cut is confirmed is not enough |
| `_WaitProcessed` | Waiting until the frames are simulated and read is enough if every machine saves every frame |
| `_HopelessServe`, `_SilentHost`, `_PatientHost` | Without rule 4, 5 or 6, a serve hangs until its timeout |
| `_EarlyServe` | So it does without rules 3 and 4. Without rule 3 alone it does not, because rule 4 ends it |
| `_SilentLiar`, `_GoesAhead` | With today's messages: if the host waits for a silent survivor, a liar blocks the join. If not, an honest one can be left behind |
| `_Witness` | A survivor can need the kept inputs even after a second reopen |

`ReopenHistory`, `_Forget`, `_ForgetDue`, `_WaitConfirmed` and `_GoesAhead` have three honest machines and a
liar, the others two. The model has one joining slot, no input values and no host of two machines, and an
aborted join is heard at once. In the model a joiner also gets in after another player has crashed. In a real
match it ends its own session if the others remove a player before it is in, because it takes the certificate
for its own removal (#1347). The unit tests cover the values and a slot whose joiner plays, leaves and is
replaced. The simulation covers the rest: `tests/simulation/withheld_join.rs` plays the matches of #1338 and
#1282, a part in each pull request and all of them each night.

## Freeze convergence before a serve opens

Source: `P2PSession::try_open_npeer_serve` in `src/sessions/p2p_session/hot_join.rs`.

Gate (round-5 Finding 1): the served slot's pre-attempt freeze must
be mesh-converged AT THIS COORDINATOR before a serve may open.
Everything downstream — the snapshot's byte-truth at `S`, the bound
clamp's `(f0, v0)` uniformity, the survivors' floors and restores —
quantifies over a single agreed freeze, and the convergence
re-adjust is what creates it. Two fail-closed defers (the joiner
re-requests every poll, so both self-heal):

- a survivor still claims the slot CONNECTED: its freeze frame is
  unknown here, and once that survivor's slot reopens its gossip
  flips connected forever — the correction signal would be lost for
  the entire attempt era (a committed attempt then bakes the
  divergence in permanently);
- a survivor's DISCONNECTED claim sits BELOW this coordinator's own
  freeze: this coordinator's mine-down + gap re-simulation is owed,
  and a snapshot captured first would embed history no survivor
  serves. The very next `advance_frame` applies it (the claim has
  already merged), so this defers by about one tick.

A claim ABOVE the local freeze is fine: that survivor owes its own
re-adjust, which the directive acceptance gate on its side defers
until ITS fold converges. A deferral is a transient network
condition, like the R3 next-serve defer, so it is counted in
`SessionMetrics::hot_join_serves_deferred`, not reported as a
violation.

NULL-freeze skip: a NULL local freeze (a build-time reserved slot
that was never occupied, or a drop with zero receipts) IS the
global minimum by definition — no peer's freeze can undercut it,
this coordinator's history for the slot is already the convergence
target, and for a never-occupied slot the survivors' claims stay
`{connected, NULL}` forever (there was no drop to gossip), so
waiting on them would wedge the build-time-reserved serve path.

## Freeze re-adjust owed during a serve

Source: `P2PSession::drive_npeer_host_serve` in `src/sessions/p2p_session/hot_join.rs`.

Freeze-convergence invalidation (session-33 round-5 review
Finding 1, coordinator sibling): endpoint claims merge during the
poll, the capture gate / joiner ack / commit barrier all run in the serve poll
(also during the poll), but the convergence re-adjust those claims
demand runs only inside `advance_frame` — so a lowered freeze
claim's arrival poll can satisfy the capture gate (the fold sees
mesh agreement instantly) while the state rewrite it owes is still
pending. Dry-run the re-adjust trigger every poll:

- owed and NOT yet captured: simply defer the capture this poll (a
  delay, not a protocol change — the next `advance_frame` applies
  the re-adjust, the paused arm repairs, and the gate's
  misprediction term holds the capture until the repair is done);
- owed and already captured (an N>=4 relay lowering landing
  mid-serve): ABORT fail-closed, before the joiner ack is consumed
  and before the commit barrier. Never recapture at the same `S`:
  the joiner applies the FIRST snapshot it receives (duplicates
  are idempotent) and acks by FRAME, so stale bytes already in
  flight are indistinguishable from a recapture. The joiner
  retries; the R3 guard forces a strictly later `(handle, F)`.

## Wait-then-capture gate and its liveness limit

Source: `P2PSession::drive_npeer_host_serve` in `src/sessions/p2p_session/hot_join.rs`.

Wait-then-capture (R1): the snapshot is captured only once the
coordinator's own confirmed frame has reached `S` AND no misprediction
is pending — i.e. saved state at `S` is a fully-confirmed,
non-speculative state. Repair of a pending misprediction happens in
`advance_frame`'s N-peer paused arm; this gate simply waits for it.

Achievability bound (honest, fail-closed — review minor m3): the
gate transitively needs every survivor's gossiped claims to cover
`S`, and a survivor that hits its prediction cap goes gossip-idle
with whatever claims it last sent. If cross-peer delivery lag
exceeds the rollback window, those pre-cap claims never reach
`S`, the gate starves, and EVERY attempt ends in the serve-timeout abort
(which fires a Warning violation per attempt, so operators
can see why joins never land). That is the honest outcome — abort
un-pauses and the R3 retry refreshes the claims by about one frame
per attempt — never a wrong `F`.

## Activation-window backfill

Source: `P2PSession::backfill_joiner_pending_inputs` in `src/sessions/p2p_session/hot_join.rs`.

Backfills this survivor's **own** inputs for the activation window
`[F, last_added]` into the joiner endpoint's reliable send queue at
reopen time (chunk N4).

Why this is load-bearing: the activation contract makes the joiner real
from `F`, which requires **every** peer's input stream from `F` onward —
but a survivor legally advanced up to `rollback_window` frames past `F`
under the pause cap BEFORE its joiner channel existed (`send_encoded_input` is
a no-op on a non-`Running` endpoint), so its organic stream toward the
joiner would START at its current frame. The frames in between were
never queued toward the joiner, no retransmit covers them, and the
joiner's sequential-receipt fold would pin its confirmed frame below
`F` forever (a permanent stall, never a desync — but a wedged join).
The mid-session-input-delay gap-fill machinery
(`UdpProtocol::enqueue_replicated_input`) provides exactly the needed
primitive: push the already-recorded inputs onto `pending_output`
without touching time-sync, then flush.

Coverage cases (the queue must stay frame-monotonic):

- pending empty (the reopen-poll norm: the endpoint reached `Running`
  this very poll, before any `advance_frame` ran) → backfill
  `[F, last_added]`;
- oldest pending `<= F` (a persisted endpoint whose organic stream
  already covers the window, e.g. a retry after an attempt this
  survivor closed without hearing its `JoinAborted`, or after one whose
  stream the joiner acknowledged; a heard abort discards an
  unacknowledged stream, #1074) → no-op;
- oldest pending `> F` (a persisted endpoint with a genuine gap) →
  clear the queue and backfill `[F, last_added]` in full — every
  cleared entry's frame/value is also in the local input queue (the
  cap holds confirmed `<= S < F`, so nothing in the window was
  discarded), and the joiner (input-deferred until its apply) has
  acked none of them.

Bounded: the pause cap holds this survivor's `current <=
S + rollback_window`, so the window is at most `rollback_window` frames.
A `pending_output_limit` below the window is valid, though, so the
capacity is pre-checked fail-closed: on overflow nothing is queued and
the result is `false`. A survivor then refuses the attempt (no reopen,
no ack, so the serve aborts instead of committing), and a committed
joiner tears down so the mesh drops it (#953).

**Requires a `Running` joiner endpoint** (S34 fix round 1, MINOR-1):
`enqueue_replicated_input` silently no-ops per entry on a non-Running
endpoint, so the helper skips with a Warning violation instead of
pretending to deliver. The normal reopen caller is gated on Running;
the defensive commit-without-our-ack reopen is not, and there the skip
is the honest outcome (that join is already in its documented
commit-after-prune divergence corner; the mesh's timeout machinery
re-freezes the slot). The N-peer joiner's late-sync backfill caller
only invokes this at an endpoint's first observed Running.

Returns `true` when the window is covered: queued now, already covered
by the organic stream, or empty. `false` means nothing was queued and
the joiner can never receive this session's inputs from `F` on this
link; the caller decides what that means for the join (#953).

## Commit evidence for an unheard attempt

Source: `P2PSession::npeer_attempt_commit_evidence` in `src/sessions/p2p_session/hot_join.rs`.

Commit-evidence read for discriminating an unheard reopened attempt's
outcome (the cap theorem): returns `true` iff this session holds
evidence that attempt `(handle, frame)` COMMITTED. Two legs, each
individually sound:

1. **Confirmed history:**
   `max(confirmed_frame, last_confirmed_frame) >= F`. While this
   survivor holds the reopened pending, the bound clamp in
   `remote_slot_confirmed_bound_with_topology`
   folds every disconnected gossip claim for the slot at the seeded
   `F - 1`, so in an ABORTED world the confirmed fold cannot cross
   `F` while the attempt is unresolved: raising any live peer's slot
   bound to `>= F` requires receiving that peer's inputs at `>= F`,
   and every such validated `Input` packet first merges that peer's
   claim for this slot — `{disconnected, f0}` from every participant
   that has CONCLUDED the attempt (never-reopened peers kept it,
   reopened peers restore it once the abort reaches them, the
   coordinator never left it pre-commit) — engaging the clamp. A
   pre-commit joiner input leak therefore cannot satisfy this leg
   while any live peer's DISCONNECTED claim is folded, or any folded
   connected claim is stale at `<= F - 1` (a starved still-pending
   survivor's seed or a contract-honoring joiner's self-claim, which
   pins the min raw) — the leg fires only when the world committed
   (live CONNECTED gossip `>= F` corroborates the leak: the blackout
   shape where leg 2 has nothing and this leg is load-bearing), or
   in the coordinator-dead(-or-pruned) shape where EVERY folded live
   peer is itself a still-pending reopened survivor whose
   leak-raised connected claim folds raw (the everyone-else-dead
   corner is its degenerate sub-shape, not the whole region). In the
   coordinator-DEAD variant the leaked closers commit-arm
   CONSISTENTLY with each other — living counterparts exist but
   agree (any starved/restored peer's folded claim would instead
   pin/clamp everyone below `F` and all closes abort-arm); only the
   asymmetric coordinator-PRUNED variant (alive and folded in
   another survivor, link-dead toward this one) has a living
   divergence counterpart, and it additionally needs a full
   disconnect-timeout link death plus sustained suppression of the
   re-ack-driven abort re-delivery. All variants are bounded by the
   chunk-N4 joiner contract (no self-claim past `F - 1` pre-commit;
   teardown on coordinator loss). The `max` guards the documented
   confirmed-frame dip (which can only UNDERSTATE evidence — leg 2
   is the robustness backstop); F-sanity (`F > max(frozen bound,
   confirmed, last_confirmed)`, enforced at directive acceptance AND
   re-checked at both reopen sites — a stale-`F` reopen is cancelled
   fail-closed, see
   `npeer_activation_frame_is_sane`)
   keeps pre-attempt and pre-reopen history from pre-satisfying it:
   evidence is only ever consulted for a REOPENED pending attempt,
   and every reopened pending began its window with
   `max(confirmed, last_confirmed) < F`.
2. **Gossip freeze-frame (session-33 round-2 review Finding 2): any
   remote endpoint's cached DISCONNECTED claim for `handle` with
   `last_frame >= F`** — some peer FROZE the slot at or past the
   activation frame, which only the committed era's re-drop can
   produce. Soundness (induction over every freeze source in an
   uncommitted world): an abort restore freezes at the pre-attempt
   `f0 <= S = F - 1`; a peer that never reopened keeps `f0`; a
   user-initiated `halt_and_disconnect`/`remove_player` against the
   in-flight joiner cannot freeze a reopened slot mid-attempt (the
   public entry points close the attempt first — see
   `close_reopened_pending_before_user_disconnect`,
   the session-33 round-3 induction-gap closure); the only other way
   a reopened slot re-freezes is a commit-evidence close, which
   itself requires this evidence — so no FIRST
   `{disconnected, >= F}` claim can ever arise in an aborted world,
   leaks included. This leg is what saves an input-starved survivor
   (zero joiner inputs AND zero `JoinCommitted` received) from
   misclassifying a committed attempt as aborted once any committed
   peer's re-drop gossip reaches it — a restore to `(f0, v0)` there
   would diverge its frozen history from the committed peers' real
   re-drop and leave its `f0` claims permanently floor-filtered.

**Deliberately NOT evidence — input-receipt terms** (the local
`last_frame` for the slot, or another peer's CONNECTED claim
`>= F`): a live joiner legally feeds reopened queues between the
reopen and an eventual abort (see `poll_npeer_survivor`; the leak
tests pin the value-safe restore against exactly this), so a received
input at `>= F` — directly or relayed as a connected claim — exists
in aborted worlds too. Treating it as commit evidence would convert a
clean abort into a re-drop that freezes the LEAKED value no other
peer holds: a silent value divergence, strictly worse than the
stall this read is balancing against.

`Frame::NULL` terms (-1) are below any valid `F >= 0`, so a rearmed
endpoint's default caches can never fake evidence.

**Honest residuals (both fail-toward-stall, never desync; both rooted
in epoch-less gossip — the tracked session-31/32 wire item):**

- *Starved survivor with no visible re-drop:* a committed attempt in
  which no `{disconnected, >= F}` claim has reached this survivor by
  close time — either the symmetric corner (no peer anywhere received
  a joiner input, every claim sits at `F - 1`) or the blackout
  variant (the joiner is still alive toward other peers, so nobody
  has dropped it yet) — takes the abort arm. Serving stays
  byte-identical in the symmetric corner (every committed peer's
  re-drop rolls its frozen value to the same `F - 1` phantom = `v0`),
  but this survivor's `f0` claims are filtered by the committed
  peers' armed floors, which can pin their confirmed fold at `F - 1`
  — a stall, not a desync. The abort arm reports a violation when it
  sees conflicting CONNECTED `>= F` gossip (the blackout fingerprint)
  so operators get the breadcrumb.
- *Cross-era straggler (multi-attempt):* a `{disconnected, >= F2}`
  claim from a previous COMMITTED attempt's era, reordered past the
  next attempt's reopen seed, can false-positive this read for an
  ABORTED later attempt. The consequence is the commit arm: an
  ordinary re-drop at the local receipt whose serving is
  byte-identical to the restore for a leak-free closer (sync-layer
  floor + the `F - 1` phantom both serve `(v0', Disconnected)`), with
  this session's own floor possibly filtering the mesh's lower freeze
  claims — a stall in the worst case. The confirmed-history leg
  cannot be poisoned this way: F-sanity requires
  `F > max(confirmed, last_confirmed)` both at directive acceptance
  and again at reopen time (a stale-`F` reopen is cancelled
  fail-closed — see
  `npeer_activation_frame_is_sane`),
  so every consulted attempt — evidence is only ever read for a
  REOPENED pending attempt — began its reopened window below `F`,
  and only post-reopen growth (clamp-capped below `F` while an
  unresolved attempt is held in an aborted world; real era-`F`
  confirmations in a committed one) can satisfy leg 1.

## Joiner endpoint death while reopened

Source: `P2PSession::close_reopened_pending_on_joiner_endpoint_death` in
`src/sessions/p2p_session/hot_join.rs`.

Closes a REOPENED pending reactivation when its JOINER endpoint dies
(`Event::Disconnected` for the joiner's address) — the survivor-side
local re-freeze path.

Without this close the pending entry would survive the drop forever:
its shield permanently exempts the slot from the disconnect-
convergence fold, and `reopened`-attempts-are-never-superseded blocks
every future directive for the handle — once the coordinator's
lifecycle messages are gone (e.g. the coordinator died mid-attempt),
that is a permanent mesh-wide join wedge for the slot.

The unheard outcome is discriminated by the same cap-theorem evidence
read as the implied-close in
`handle_reactivate_directive` —
see `npeer_attempt_commit_evidence`
for the two legs (confirmed history, gossip freeze-frame), their
soundness, and why input-receipt terms (the local `last_frame`, a
CONNECTED claim `>= F`) are deliberately NOT a third leg — a legal
pre-commit joiner leak produces them in aborted worlds too, and
treating them as evidence would freeze the leaked value no other
peer holds. Commit evidence means the slot
committed live and this death is the committed era's ordinary
re-drop — clear the pending, re-seed + arm the gossip floor, and let
the normal disconnect machinery (the caller's fall-through) freeze
the slot at the genuinely received frames, convergent with every
other committed peer. No commit evidence means the attempt aborted or
can never commit (the coordinator observes the same joiner death and
aborts) — apply the pre-reopen restore, the same deterministic
value-safe restore every other reopened survivor applies, converging
the mesh on the agreed pre-attempt freeze. The gossip leg is what
keeps an INPUT-STARVED survivor (zero joiner inputs and zero
`JoinCommitted` received — a dual one-way blackout) from misclassifying
a committed attempt as aborted whenever any visible peer's claim
carries the committed era (session-33 round-2 review Finding 2): the
commit arm's re-drop at the seeded `F - 1` then `min`s the mesh's
converged freeze down to `F - 1` with the `F - 1` phantom value, byte-
identical everywhere. The one remaining ambiguous corner — a
committed attempt in which NO visible claim ever exceeded `F - 1`
(instant joiner death before any peer this survivor can see received
an input) — takes the abort arm: serving is still byte-identical
(every committed peer's re-drop rolls its frozen value to the same
`F - 1` phantom = the pre-reopen value, and the freeze frames
converge by the ordinary gossip min), but this survivor's `f0` claims
are filtered by the committed peers' armed floors, which can pin
their confirmed fold at `F - 1` — fail-toward-stall, never desync;
closing it needs per-slot reactivation epochs (the tracked
session-31/32 wire item).

A PRE-reopen pending is deliberately left untouched: the slot is
still in the reserved shape and the coordinator's abort timeline owns
the attempt (the `Event::Disconnected` reserved-slot branch swallows
the event); if the coordinator is also gone, the pre-reopen pending is
supersedable by any future directive, so nothing wedges.

The window between a coordinator death and the joiner endpoint's
death — during which the pending is held and directives for the
handle stay blocked — is inherent to R4 (a survivor never guesses a
pending attempt's outcome). Bounding it is the chunk-N4
joiner-teardown contract: a joiner that loses its coordinator must
tear down its survivor channels (or simply stop sending) so this
close fires via the ordinary endpoint timeout.

## User disconnect of a reopened joiner

Source: `P2PSession::close_reopened_pending_before_user_disconnect` in
`src/sessions/p2p_session/hot_join.rs`.

Closes a REOPENED pending reactivation before a user-initiated
disconnect/removal touches the attempt's joiner (session-33 round-3
review Finding 2) — the public `halt_and_disconnect`
and `remove_player` entry points call this
first whenever the kicked handle's address is the pending attempt's
joiner address.

Without the close-first, the kick would freeze the reopened slot at
its LOCAL RECEIPT — which a legal pre-commit joiner input leak can
have raised to `>= F` — while `pending_reactivation` stayed held: an
unmodeled freeze source minting a `{disconnected, >= F}` claim in a
possibly-ABORTED world (the exact claim the
`npeer_attempt_commit_evidence`
induction proves cannot otherwise exist), poisoning other survivors'
close discrimination, and leaving a frozen slot under a held pending
(a later implied-commit close would re-seed a slot the user
explicitly removed).

The close discriminates the unheard outcome with the same evidence
read as the joiner-endpoint-death close; the caller then applies the
user's request to the post-close state. After an abort-arm close the
slot is back in the reserved/dropped pre-attempt shape, so the kick
reports it already disconnected/removed — the user's intent (this
player is gone) already holds. After a commit-arm close the slot is
live and the kick proceeds as the committed era's ordinary
user-driven drop (whose freeze frame is `>= F - 1`, the genuine
committed-era class the merge floor theorem covers). Every other
shape is byte-identical to the unguarded behavior: no pending, a
pending for a different joiner address, or a PRE-reopen pending
(the slot is still frozen/disconnected, so the existing
already-disconnected guards fail the call closed before any state
changes).

## Activation-frame sanity at the reopen

Source: `P2PSession::npeer_activation_frame_is_sane` in `src/sessions/p2p_session/hot_join.rs`.

N-peer activation-frame sanity predicate, shared by directive
ACCEPTANCE and both REOPEN sites (session-33 round-4 review
Finding 1): returns `true` iff `frame` is a real frame strictly past
the slot's frozen bound, this session's instantaneous confirmed fold,
and the sync layer's discard high-water — i.e. reopening the slot at
`frame` cannot reposition the queue into history this session already
confirmed or discarded.

Why re-checking at REOPEN time is load-bearing and not redundant: the
acceptance-time check is protected by the coordinator's pause (no
inputs at/past `F` until the commit, and the commit requires this
survivor's ack) — but the pause also ends at the ABORT, and abort
delivery to a PRE-reopen survivor is best-effort only (the announcer's
bounded resend burst; the survivor re-ack convergence loop arms only
after the reopen). A pre-reopen survivor that misses `JoinAborted`
keeps the pending held while its confirmed fold legitimately crosses
`F` (the frozen slot folds `None`: locally disconnected, joiner
endpoint reserved-excluded, every live claim disconnected — byte-safe
by itself). A LATE reopen (the joiner<->survivor handshake completing
after the abort) would then reposition the queue below confirmed
history and arm `disconnect_frame = F`, after which `adjust_gamestate`
re-targets a discarded state every advance — a probe-confirmed
permanent wedge (`SynchronizedInputsFailed` on every advance; before #900,
then `WrongSavedFrame` forever, unhealed by the eventual restore). The reopen-time re-check
turns that into a fail-closed cancel.

## Directive for a different attempt while one is pending

Source: `P2PSession::handle_reactivate_directive` in `src/sessions/p2p_session/hot_join.rs`.

A different attempt while one is pending. A NOT-yet-reopened
pending attempt may be superseded by (a) a STRICTLY NEWER
directive from the SAME coordinator (it aborted the previous
attempt and opened a retry — its abort may have been lost; the
coordinator is the attempt's authority, and R3 makes its
activation frames strictly monotone across attempts, so
`frame > pending.frame` is exactly the genuine-retry test — a
delayed duplicate of an OLDER attempt re-validating here would
reopen a frame whose lifecycle messages no longer exist) or
(b) a DIFFERENT sender's directive once the pending
coordinator's endpoint is gone (takeover). A stale
same-coordinator duplicate stays frame-ordered even when that
coordinator has since died — R3's monotonicity is a property of
the sender, not of its liveness.

Among lifecycle messages, a REOPENED attempt is normally closed only
by its own outcome (whose delivery the re-ack loop makes reliable).
A later abort (#1108) and local events (the joiner's death, a user
disconnect, coordinator loss) also close it. Among directives there
is ONE exception: a strictly-newer directive from the same
coordinator PROVES the pending attempt already concluded
(one-join-at-a-time means the coordinator cannot be serving a
second attempt while the first is open, and R3 orders them), so
the survivor missed the lifecycle close (e.g. it was lost and
the new serve destroyed the post-serve responder). The unheard
outcome is discriminated by the CAP THEOREM — see
`npeer_attempt_commit_evidence` for the two evidence legs
(confirmed history, gossip freeze-frame), their soundness, the
honest residuals, and why input-receipt terms (local
`last_frame` / CONNECTED claims `>= F`) are deliberately NOT
evidence (a legal pre-commit joiner leak produces them in
aborted worlds too). No cache-resetting rearm can be in flight
here (the single pending slot blocks every other directive
while it is held).

## Activation-frame sanity at acceptance

Source: `P2PSession::handle_reactivate_directive` in `src/sessions/p2p_session/hot_join.rs`.

F sanity: must be a real frame strictly past the slot's frozen
bound and this survivor's confirmed frame (the cap guarantees the
latter for an honest coordinator; violating either would rewrite
committed history). `confirmed_frame()` is instantaneous and can
transiently DIP below the discard high-water during endpoint-cache
churn, so the sync layer's assigned `last_confirmed_frame` — the
frame whose history may already be discarded — is floored too
(defense-in-depth against a buggy/hostile coordinator timing a
directive into a dip; an honest coordinator's F clears both by the
cap argument). Honest limit of the defense (session-33 round-2
review): `last_confirmed_frame` is itself ASSIGNED from the dipped
instantaneous read on every advance (`set_last_confirmed_frame`),
not max-held, so a coordinator that times a directive into a
multi-advance dip can shrink this floor too — the residue is
byzantine-coordinator-only (an honest coordinator's F clears any
true high-water by the cap argument regardless). The shared
predicate (`npeer_activation_frame_is_sane`) is RE-CHECKED at both
reopen sites: this acceptance-time pass holds only while the
coordinator's pause does, and the pause also ends at the abort
(session-33 round-4 review Finding 1).

## Freeze convergence before a directive is accepted

Source: `P2PSession::handle_reactivate_directive` in `src/sessions/p2p_session/hot_join.rs`.

Pre-attempt freeze-convergence gate (session-33 round-5 review
Finding 1): everything in the attempt machinery quantifies over a
single mesh-agreed pre-attempt freeze `(f0, v0)` — the bound clamp's
byte-safety proof, the abort restore, the reactivation floor, the
evidence induction — but survivors routinely freeze a dying peer's
slot at DIFFERENT frames, and the freeze-frame convergence re-adjust
(`update_player_disconnects` -> mine-down + frozen-value re-roll +
gap re-simulation) is what creates the agreement. Accepting a
directive before this survivor's freeze has converged would let the
held pending suspend that very mechanism (the fold shield) while the
slot goes mesh-agreed-excluded — after which this survivor's
confirmed fold crosses the un-converged gap carrying receipts no
other peer serves (silent confirmed-state divergence), and the
deferred mine-down later targets already-confirmed history (the
`WrongSavedFrame` wedge). Fail closed instead, with no pending and
no closed-attempt high-water: the coordinator re-sends the directive
every poll, and the generic (pending-free) re-adjust runs in the
very next `advance_frame` once the lagging claim lands — the gate
self-heals in about one round-trip. Convergence here means: no
running fold-visible endpoint other than the joiner claims the slot
CONNECTED at or below the local freeze (its freeze would be
unknown), and no folded DISCONNECTED claim sits
BELOW the local freeze frame (this survivor's own re-adjust is
owed). A folded claim ABOVE the local freeze is fine — that peer
owes its own re-adjust, which the directive/serve gates on ITS side
cover. An empty fold passes vacuously (the N == 2 post-drop shape,
mirroring the mesh-agreed arm of the confirmed fold), and so does a
NULL local freeze: NULL is the global minimum by definition — no
hidden freeze can undercut it, so this survivor's history for the
slot is already the convergence target.

## Cancelling a stale pending reactivation

Source: `P2PSession::progress_pending_reactivation` in `src/sessions/p2p_session/hot_join.rs`.

Re-validate F against CURRENT confirmed history before any
mutation (session-33 round-4 review Finding 1): the acceptance-time
F-sanity was protected by the coordinator's pause, but the pause
also ends at the ABORT, and a pre-reopen survivor that missed
`JoinAborted` (bounded resend burst; the re-ack loop arms only
after the reopen) keeps this pending held while its confirmed fold
legitimately crosses `F` (the frozen slot is excluded from the
fold). Reopening now would reposition the queue below
already-confirmed/discarded history and arm a forced re-simulation
from `F` that `adjust_gamestate` can never satisfy — a permanent
wedge (probe-confirmed: `SynchronizedInputsFailed` on every advance;
before #900, then `WrongSavedFrame` forever). Fail closed instead: cancel the attempt
exactly like the reactivate-failure arm of the same function (slot stays frozen
AND reserved; no closed-attempt high-water — a live retry directive
at a genuinely newer F re-validates from this reserved shape, and a
stale-(h, F) duplicate re-fails acceptance F-sanity).

Cancelling here is provably safe in BOTH worlds: this path runs
only while `!pending.reopened`, i.e. BEFORE this survivor's
reopen-ack, and the coordinator's commit barrier requires every
live survivor's ack — so the attempt cannot have committed
anywhere. The world is either still open (the serve then aborts on
its own Phase-4 timeout without our ack) or already aborted; a
cancelled pre-ack attempt strands nothing. The only other shape is
the pre-existing documented commit-after-prune divergence (the
coordinator pruned this survivor's pending ack mid-serve), where
this survivor's history has already diverged and staying frozen is
strictly safer than reopening into its own confirmed history.

## Checksum grid after a join

Source: `P2PSession::poll_hot_join_joiner` in `src/sessions/p2p_session/hot_join.rs`.

Re-root desync-detection checksum sending onto the HOST's global
interval grid. Checksum comparison is by exact frame-number match
(`compare_local_checksums_against_peers` looks up `remote_frame` verbatim
in `local_checksum_history`), and the host (running from frame 0) only
ever sends/stores checksums at multiples of `interval`
(`check_checksum_send_interval`: first send at `interval`, then
`last_sent_checksum_frame + interval`). The joiner MUST land on that same
grid or the two never share a frame and desync detection is silently
disabled on the hot-join path.

`check_checksum_send_interval` computes the next send as
`last_sent_checksum_frame + interval`, so to make the joiner's first
post-join send land on the first grid boundary >= F we set
`last_sent_checksum_frame = first_send - interval`:

```text
next_boundary = smallest multiple of interval >= F
first_send    = max(next_boundary, interval)  // host never sends < interval
anchor        = first_send - interval         // >= 0, never NULL/negative
```

F == 0 (or any F <= interval) clamps to `first_send = interval`, matching
the host (which never sends a checksum for frame 0). Only applied when
desync detection is On with interval >= 1.

## Spectator cursor after a join

Source: `P2PSession::poll_hot_join_joiner` in `src/sessions/p2p_session/hot_join.rs`.

Re-base the spectator flush cursor at the LOADED frame (chunk N5,
S34 residual 6). The joiner's layer holds nothing below the loaded
snapshot frame (the 2-peer apply repositions every queue at `F` =
`snapshot.frame` and is real from it), but `next_spectator_frame`
still sat at its build-time 0 — so a joiner with its OWN
spectators tried to flush `confirmed_inputs(0)` on the first
normal-path advance, got `NoConfirmedInput`, and the error
propagated out of EVERY subsequent `advance_frame` (the cursor
never moves past the unservable frame — a permanent wedge). The
loaded frame is the earliest frame the joiner can serve
byte-correctly, and the correct stream base for any
snapshot-anchored consumer. (A stock `SpectatorSession` anchors at
frame 0 and cannot consume a mid-game stream — that pre-existing
limitation is unchanged; this keeps the JOINER itself live and its
stream protocol-correct from the base.) Same base rule as the
N-peer apply (`apply_buffered_npeer_snapshot`), in this role's
frame terms: there the loaded frame is `S`.

## N-peer joiner lifecycle

Source: `P2PSession::poll_hot_join_joiner_npeer` in `src/sessions/p2p_session/hot_join.rs`.

N-peer joiner side of hot-join (chunk N4 — the Session-18 design's
late-apply lifecycle, §5, and bridge frame, §8). One poll step:

1. While the own attempt is MID-FLIGHT (pre-apply): drain the
   coordinator endpoint's snapshot + lifecycle slots (every poll,
   BEFORE `poll_npeer_survivor`'s unconditional drain would eat
   them).
2. While un-buffered and `HotJoining`: keep re-sending `JoinRequest`.
3. On a valid snapshot (see
   `buffer_npeer_snapshot` for the full
   fail-closed validation set): BUFFER it (no apply, no
   `LoadGameState`, the session stays `HotJoining` and `advance_frame`
   keeps returning `NotSynchronized`) and start acking
   `StateSnapshotAck(S)` every poll — the first ack feeds the
   coordinator's commit barrier, every later one is the convergence
   ping `answer_npeer_snapshot_acks` answers (in BOTH outcomes) with one
   more lifecycle resend, which is what makes a fully lost
   `JoinCommitted`/`JoinAborted` burst recoverable. Buffering is
   frame-MONOTONE (S34 fix round 1, CRITICAL-1(b)): a strictly newer
   snapshot supersedes the buffer, a strictly older one is ignored,
   and a snapshot of a tombstoned (already closed) attempt is
   rejected.
4. A **matching** `JoinAborted{handle, F}` discards the buffer and
   tombstones the attempt (retry from scratch — the layer is still
   fresh, nothing user-visible was loaded); a **matching**
   `JoinCommitted{handle, F}` applies it (see
   `apply_buffered_npeer_snapshot`).
   Mismatched lifecycle messages are ignored fail-closed.
5. If the coordinator endpoint dies while buffered, tear the attempt
   down (discard the buffer, tombstone the attempt): the lifecycle
   close can never arrive, and the endpoint's own `Disconnected`
   event is the app-facing signal — the same surface a 2-peer joiner
   gets when its host dies.
6. Post-apply, the joiner-arm duties shrink to the late-sync backfill
   toward endpoints that reached `Running` after the apply (see
   `poll_npeer_joiner_late_backfill`)
   and draining-and-dropping SNAPSHOT retransmits of the concluded
   attempt (the only snapshots this session can ever be sent — see
   "Completed joiner as a survivor"); no ack is ever
   re-sent (the commit that triggered the apply proves the
   coordinator consumed the ack). The `JoinCommitted`/`JoinAborted`
   slots are deliberately NOT drained anymore (S34 fix round 3,
   CRITICAL-R3): a completed joiner is an ordinary survivor for every
   later attempt, so those messages belong to `poll_npeer_survivor`'s
   handlers, which fail-closed-ignore stragglers of the own concluded
   attempt.

## Completed joiner as a survivor

Source: `P2PSession::poll_hot_join_joiner_npeer` in `src/sessions/p2p_session/hot_join.rs`.

Post-apply, this session's OWN attempt is concluded and — for every
LATER hot-join attempt (another slot dropping and rejoining) — this
session is an ordinary SURVIVOR (S34 fix round 3, CRITICAL-R3).
The coordinator's survivor-leg `JoinCommitted`/`JoinAborted` arrive
on exactly the single-slot endpoint state this arm used to
pre-drain and drop as "stale retransmits of the concluded attempt"
— a single-attempt assumption that deterministically ate every
later attempt's lifecycle close (eaten abort: the former joiner
kept the slot's pending while the mesh re-froze the slot — silent
divergence; eaten commit: the pending stuck forever, since the
mesh-wide commit means no future directive ever evidence-closes
it). So post-apply the lifecycle slots are LEFT for
`poll_npeer_survivor` (which runs after this arm in every
`poll_hot_join` and drains every remote unconditionally), keeping
its canonical handling order (directives → progress → committed →
aborted; a same-poll directive + lifecycle arrival is processed in
order). Discrimination is the survivor handlers' own fail-closed
`(handle, F, sender)` matching:

- a straggler of this session's own concluded attempt
  (`handle == local_handle`) can never match a pending reactivation
  (`handle_reactivate_directive` rejects non-remote slots, so a
  pending can never reference the LOCAL slot) and is counted and
  ignored with no state change — equivalent to the old drop;
- an own-handle message with a DIFFERENT frame would be a later
  attempt for this session's own slot, which cannot exist while it
  holds the slot live: the coordinator only serves frozen slots,
  and the own slot re-freezing mesh-wide means the mesh dropped
  this session (its endpoints die; a rejoin is a fresh session) —
  if one arrives anyway (forged/ghost), the same matching ignores
  it fail-closed;
- everything else is a genuine survivor-leg message for another
  slot's attempt and reaches the N3 pending-reactivation machinery.

The SNAPSHOT slot stays drained-and-dropped here (S34 fix round 3,
MINOR-R3 contract note): a snapshot toward this session only ever
serves its OWN slot, which post-commit is live mesh-wide; a
re-serve would require the own slot to re-freeze, which cannot
happen on a live session (previous paragraph) — so a post-apply
snapshot is necessarily a stale in-flight retransmit of the
concluded attempt, and dropping it (so the single-slot protocol
state cannot rot) is correct.

NO ack resend happens post-apply in the N-peer role (S34 fix
round 1, NIT resolution): the apply ran on `JoinCommitted`, which
proves the coordinator consumed the `StateSnapshotAck` (the commit
barrier requires it) and concluded the serve — nothing is ever
waiting on the ack again. (Round 1 carried a 2-peer-style bounded
resend arm here; it was dead in effect — `confirmed_frame() >= S`
holds from the apply's own stamping — and is deleted rather than
kept as a false comfort.)

What else IS live post-apply: the late-sync backfill (discovered
finding F2). Any endpoint that was not yet Running at the apply
receives the joiner's own inputs `[F, last_added]` at its first
observed Running — without this, that survivor's input stream from
the joiner starts past `F` and its session-level sequence check
drops every input forever (a permanent mesh stall).

## Buffered-attempt timeout

Source: `P2PSession::poll_hot_join_joiner_npeer` in `src/sessions/p2p_session/hot_join.rs`.

Re-ack cadence while (still) buffered — the loop that makes a lost
lifecycle burst recoverable: the coordinator's `answer_npeer_snapshot_acks`
answers each matching straggler `StateSnapshotAck` with one more
lifecycle resend (S33 residual 2). Each buffered poll also ages the
bounded buffered-attempt budget (chunk N5, S34 residual 2 — see
"Buffered-attempt budget"): on exhaustion, discard
the buffer, tombstone the attempt, and TEAR DOWN TERMINALLY (fix
round 1, MAJOR-1). An in-session retry was the original
conclusion and is unsound: the joiner cannot know whether the
never-heard close was the abort (slot still reserved — a retry
would happen to be served) or the COMMIT (this joiner already
acked, so the barrier may well have fired; the slot then left
`reserved_slots` and a resumed JoinRequest is silently ignored
while the committed-but-never-applying slot pins every survivor's
confirmed frame — a permanent, unsurfaced mesh-wide stall, since
the retrying joiner's own polling also keeps every endpoint
alive). The terminal teardown resolves both worlds the same way:
go dark, surface `Disconnected`, let the survivors' death
machinery recover the slot, rejoin with a fresh session.

## Terminal joiner teardown

Source: `P2PSession::teardown_joiner_terminal` in `src/sessions/p2p_session/hot_join.rs`.

Terminal teardown of this joiner session (chunk N5 fix
round 1) — the conclusion shared by a goodbye from the host before the
apply (#1175), any fail-closed halt before the apply (#1238), the buffered-attempt timeout, the committed joiner's baseline-violation fail-closed, a failed apply on
the matching commit (#965), and a failed late activation-window
backfill (#953; see "Torn-down joiner contract" for the full contract):

1. latch `JoinerState::torn_down` (durable — the joiner poll arm
   goes inert and `check_initial_sync`
   refuses to ever resume `Running`);
2. go DARK: disconnect every remote and spectator endpoint, so this
   session stops keepaliving the mesh. This is the load-bearing step
   for recovery: the survivors' ordinary disconnect timeouts can only
   fire against a silent peer, and their existing joiner-death
   machinery (re-freeze + `PeerDropped`; re-arm + re-reserve on the
   coordinator) is what returns the slot to a fresh-session-joinable
   state. A torn-down joiner that kept polling would otherwise pin
   the mesh alive forever — the recorded MAJOR-1 commit-starvation
   wedge;
3. surface the conventional joiner-side terminal signal — the
   endpoint-`Disconnected` event for the coordinator, the exact
   surface coordinator-loss teardown produces — so the app's one
   documented recovery (drop the session, rebuild fresh, rejoin at a
   strictly later frame) is cued identically for every joiner-side
   teardown flavor.

Idempotent via the latch; zero-panic (endpoint disconnects are plain
state transitions).

## Repeated Disconnected events at teardown

Source: `P2PSession::teardown_joiner_terminal` in `src/sessions/p2p_session/hot_join.rs`.

Double-emission note (fix round 2): the `torn_down` latch means the
TEARDOWN emits at most once — every caller (buffered-attempt
timeout, baseline-violation fail-closed, post-commit apply
failure, late-backfill failure) routes through this function and the latch is checked
before this push. The app can
still observe TWO coordinator `Disconnected` events in exactly one
ordering: an ORGANIC coordinator-endpoint death surfaces its own
event through the ordinary endpoint-death machinery (which never
sets this latch), and a teardown-flavor conclusion follows —
realistically the baseline-violation flavor on a committed joiner;
the buffered-timeout flavor is precluded because the
coordinator-loss arm runs before the budget aging every poll,
discards the buffer on a terminal coordinator endpoint, and a
`Disconnected` endpoint can never deliver a snapshot to restart
the budget (it survives only the already-violation-reported
degenerate where the organic disconnect could not be applied and
the endpoint was left `Running`). The inverse order cannot
double-emit: the endpoint disconnects precede the push, a
`Disconnected` protocol endpoint never fires `Event::Disconnected`
(Running-arm only, latched once per incarnation), and endpoint
events never survive a poll's drain. Apps should treat a repeated
coordinator `Disconnected` as an idempotent teardown cue.

## Resuming every endpoint at the apply

Source: `P2PSession::apply_buffered_npeer_snapshot` in `src/sessions/p2p_session/hot_join.rs`.

Applies the buffered N-peer snapshot on its matching `JoinCommitted`
(the late apply): fresh-layer seek + inject at `S`, the one-frame
bridge simulation reaching state@`F` (see
`hot_join::apply_npeer_snapshot`),
un-defer of **all** remote endpoints, connection-status + checksum-grid
stamping, and the transition to `Running` real-from-`F` with the
`[LoadGameState(S), AdvanceFrame(bridge)]` batch queued for the user.

### Un-defer-all argument (audit finding F1)

`defer_input_processing` exists so the joiner cannot ack any peer's
inputs before the activation frame is known: an early ack would let the
sender trim its `pending_output` below `F`, permanently starving the
joiner of frames it needs. At apply time `F` is known and every frame
the joiner still needs is `>= F`:

- the coordinator's pending stream is contiguous across
  `[.., S] ∪ [F, ..]` (`F = S + 1`; it paused at `current = F`, so
  frame `S` is followed directly by `F`), and frames `<= S` are baked
  into the snapshot + bridge;
- every survivor's stream covers `[F, ..]` (the reopen-time backfill in
  `backfill_joiner_pending_inputs`);
- the bridge already seeded every queue with its slot's frame-`S`
  input.

Acking anything the joiner now receives is therefore safe: the trimmed
frames are exactly the frames it has consumed or never needs. The
2-peer path resumes only its single host endpoint.

## Endpoints whose slots are all carried dead

Source: `P2PSession::apply_buffered_npeer_snapshot` in `src/sessions/p2p_session/hot_join.rs`.

Each live survivor's stream must reach this joiner from F, so an
Input sent before its backfill that starts later is held back
(#1045). See `endpoint_carries_a_live_slot` for which endpoints get
the floor (#1051).

An endpoint whose slots are all carried dead takes the shape a
survivor gives a slot whose reactivation it has accepted: its handles
are reserved, which keeps its gossip out of the confirmed-frame and
disconnect folds, and it stays open (#1049). Unreserved, the slot's
next occupant handshakes with it before this joiner accepts that
reactivation, and the occupant's default `{connected, NULL}` status
mined the slot's freeze to NULL in the disconnect fold, below this
joiner's snapshot baseline: the joiner tore down. Closing it instead
would strand an occupant that already bound to it, because the
reactivation's rearm then starts a connection era the occupant
filters. It gets no late backfill: the reopen backfills the occupant
from its own activation frame (the joiner's own window from its F
could also overflow the occupant's output limit and tear this
joiner down). Being reserved, the endpoint also drops out of the
relay floor-round gate and the drop-quorum membership, suppresses
its `SyncTimeout`, and is re-armed if its occupant dies, matching
the coordinator's and every survivor's view of the slot.

## Withholding inputs from a reserved endpoint

Source: `HotJoinState::withholds_inputs_from_reserved` in `src/sessions/p2p_session.rs`.

Returns `true` when this session holds `endpoint` reserved and has not
started an input stream to it, so it withholds simulation inputs,
input-delay gap-fill included (#1057). There are two exceptions.

- The host of a two-machine session starts the stream before the join.
  Its activation frame is its last saved frame, whose input it may
  already have sent.
- The host of an open N-peer serve. It is paused, so only the gap-fill of
  a raised input delay can start the stream, and that starts exactly at
  the activation frame, which the joiner needs.

An N-peer joiner reserves the slots its snapshot carried dead (#1049). A
survivor reserves a slot it declared with `add_reserved_player`, a
dropped slot if it can serve, one whose `ReactivateSlot` it accepted
until the reopen, and again after an abort. The slot's occupant may bind to the endpoint long
before the reopen, but it defers inputs while it joins and sends no
acks, and the reopen starts its stream with a backfill from its own
activation frame
(`plan_joiner_backfill`). Inputs sent earlier would only fill `pending_output`, and at its limit the
overflow disconnect re-armed the endpoint under the occupant,
stranding it.

A started stream keeps flowing, unless the coordinator's `JoinAborted`
for a reopened attempt finds it unacknowledged: that discards it, so
the endpoint reads as not started again (#1074). An `Input`
message encodes `pending_output` as one run of consecutive frames from
its oldest, and the backfill counts a queue whose oldest frame is at
or below the activation frame as already covering it, so a gap left
after that frame would mislabel every later frame.

## Several machines that can serve

Source: `P2PSession::serve_goes_before` and `P2PSession::takes_part_in_another_join` in
`src/sessions/p2p_session/hot_join.rs` (#1250).

Every machine that reserves a slot can serve, and a joiner picks its host. So a session that can
serve is also a survivor in the joins of the other hosts. It never does both at once:

- While it takes part in another host's join, it defers its own.
- If a valid `ReactivateSlot` arrives while it serves, the serve of the host with the lower slot goes
  on. The other host aborts its own, which is safe at any time before the commit, and takes part. Its
  joiner gets `JoinAborted`, keeps asking, and is served next. Without this rule each host would wait
  for the other's ack until both time out.

A host defers only to an attempt that is still open. An open attempt holds the confirmed frame below
its activation frame. So once the confirmed frame has passed it, an attempt that the host has not
acked is over, and its outcome was lost. The host then forgets it. Otherwise it could never serve
again. A survivor applies the same rule when another host's `ReactivateSlot` arrives. If the
coordinator raises its input delay during the serve, the confirmed frame can pass the activation frame
early. A survivor that has not acked by then cannot take part any more, so nothing is lost.

Activation frames increase from one attempt to the next only for one coordinator. So a survivor
compares a directive only with closed attempts of the same sender.

## Pausing the N-peer coordinator

Source: `P2PSession::drive_frame` in `src/sessions/p2p_session.rs`.

N-peer hot-join coordinator PAUSE (chunk N2): like the 2-peer
pause, the simulation must not advance to a new frame while an N-peer
serve is open — the pause is what freezes the coordinator's last-sent
frame `L` and thereby caps every survivor's confirmed frame at `L`.
UNLIKE the 2-peer pause, rollback repair MUST still run: the serve's
wait-then-capture gate holds the snapshot until the coordinator's own
confirmed frame reaches `S = L` with no misprediction pending, and a
misprediction discovered DURING the wait (a survivor's late input for
a frame <= L differing from the prediction baked into saved state)
would otherwise never be repaired — the wait would deadlock into the
Phase-4 abort or, worse, a gate without the misprediction check would
serve a speculative state. The 2-peer arm keeps its exact empty
return: its sole remote slot is frozen for the entire serve (no
prediction episodes), so no rollback can pend there.

## Delivering a join's outcome

Source: `NPEER_JOIN_LIFECYCLE_RESENDS` and `NPeerPostServe` in `src/sessions/p2p_session.rs`.

The `NPEER_JOIN_LIFECYCLE_RESENDS` budget only paces the *proactive* fan-out; delivery to every reopened
participant is reliable-until-converged regardless: a reopened survivor
keeps re-acking `ReactivateSlotAck{h, F}` each poll until it hears the
outcome, and the joiner re-sends its `StateSnapshotAck` likewise — the
coordinator answers each straggler with one more
lifecycle resend. Past the burst, the coordinator also re-sends to each
survivor every poll until its concluded `ReactivateSlotAck` arrives, for up
to the serve timeout (#1084). One delivery then suffices rather than a ping
and a resend, and it reaches a survivor that is pending but has not yet
reopened, which sends no pings. A survivor must never *guess* the outcome
(observed input progress is not proof of a commit: a live joiner legally
feeds a reopened queue between the reopen and an eventual abort), so the
explicit message, or a close on commit evidence, is the only close.

`NPeerPostServe` carries `JoinCommitted`/`JoinAborted{h, F}` to the joiner and every survivor
for `NPEER_JOIN_LIFECYCLE_RESENDS` polls (best-effort, as above), then to each survivor that has not acknowledged it, every poll
until it does or the serve timeout's worth of polls runs out (#1084). A
survivor that misses the outcome stays reopened, and its slot holds the
whole mesh's confirmed frame below `F`; the coordinator cannot then advance
the frame-based retry backoff it owes, so re-sending only on a survivor ping
left the mesh frozen until a ping and a resend both got through.

The joiner re-acks every poll until it observes the outcome, and
`answer_npeer_snapshot_acks` sends it one more lifecycle message per ack, for
an abort as well as a commit: a buffered joiner never re-requests, so a lost
abort burst has no other re-delivery path (S34 fix round 1, CRITICAL-1).

### After the next serve opens

Source: `npeer_commit_blocks_serve` and `answer_npeer_snapshot_acks` in
`src/sessions/p2p_session/hot_join.rs`, `NPeerOutcome` in `src/sessions/p2p_session.rs` (#1148).

The coordinator keeps one `NPeerPostServe`, and opening a serve replaces it. With two joiners
queued for different slots, the second serve used to open one poll after the first concluded, so
one lost message stranded a peer: a buffered joiner stops requesting and waits for an outcome that
nobody sends any more, then tears down on its serve timeout, and a survivor has to guess the outcome
from the next `ReactivateSlot`. Two rules close this.

**A joiner is always answered.** `npeer_outcomes` keeps the last concluded attempt of each joiner
address. Each `StateSnapshotAck` for it is answered, whether or not another joiner's serve is open.
An ack for an older snapshot than that attempt's gets `JoinAborted`: an attempt that a later one
followed is over, and its slot is not live from it. No message from the joiner is taken as proof
that it heard an abort. In particular a `JoinRequest` is not, because one sent before the joiner
buffered the snapshot can arrive after the abort.

**After a commit, the next serve waits.** It stays deferred while a running survivor has not
acknowledged the commit, or while the joiner is running and has not sent input at or past `F`,
which it does only after it applies. An abort needs no such wait: without commit evidence a
survivor closes the attempt as aborted, which is right. The wait ends after the serve timeout's
worth of polls, whatever messages arrive, so a peer that never answers cannot block other joins for
good. Each deferred poll counts in `SessionMetrics::hot_join_serves_deferred`.

A commit also arms R3, as an abort does: the next serve needs a later snapshot frame. A survivor
orders attempts from one coordinator by activation frame alone, whichever slot they are for, so two
slots must not share one.

## Joins at a halted host

Source: `P2PSession::refuse_joins_when_halted` in `src/sessions/p2p_session/hot_join.rs`.

A host that failed closed never advances again, so a join would leave the
joiner on a dead session (#1175). From the next poll after the halt, for 2-peer
and N-peer serves alike:

- an open serve is aborted, even if the joiner's ack has already arrived;
- no new serve opens; and
- the joiner gets a Goodbye, and its endpoint is re-armed, so a rebuilt joiner
  is turned away just as fast.

An endpoint that also owns a live slot gets no Goodbye here, because it carries
a player. Issue #1186 covers join requests from such endpoints.

Survivors of an aborted N-peer serve get the usual `JoinAborted`. A join that
committed before the halt stays committed, and the halted host still announces
it, so the mesh cannot split over it.

A joiner that has applied no snapshot tears down when its host, halted or not,
says goodbye (see [Terminal joiner teardown](#terminal-joiner-teardown)). It
reports `Disconnected` and never runs; its state stays `HotJoining`, or becomes
`Synchronizing` if the ordinary path below also failed closed. The ordinary path cannot serve
it under `ContinueWithout`: the removal of the host would wait for a snapshot
that never comes. A joiner that already applied one takes the ordinary path:
under `ContinueWithout` it can fail closed to `Synchronizing` without that
event. Either way, the application rebuilds the session to join again.

An N-peer joiner that holds a buffered snapshot has acked it, so a coordinator
that leaves may have committed the join first. The survivors then count on the
joiner, and halt if it goes dark while they remove the coordinator. The commit
can arrive in the same poll as the Goodbye, or shortly after it. The joiner
therefore waits up to `NPEER_JOIN_COMMIT_GRACE` for it: a commit wins, and an
abort that arrives ends the wait. A dismissed joiner usually waits the full
time, because its host re-armed the endpoint and the abort no longer reaches
it. Under `DisconnectBehavior::Halt` there is no wait: the joiner halts on the
Goodbye, as that policy does for any lost peer.

## A coordinator that dies during a join

Source: `P2PSession::await_commit_without_host` and
`P2PSession::join_on_survivor_evidence` in
`src/sessions/p2p_session/hot_join.rs`.

A silent death of the coordinator (#1238) reaches the joiner as a timeout. What
the joiner does depends on what it holds:

- **No snapshot.** The joiner fails closed, says goodbye to every peer and goes
  dark. Without that, its endpoints kept answering, and the survivors that had
  reopened its slot waited for its inputs forever.
- **A buffered snapshot.** The coordinator may have committed. The joiner holds
  its own removal of the coordinator back, because without the snapshot it
  would report an empty history. It waits up to `NPEER_JOIN_COMMIT_GRACE` for
  proof of the commit, and leaves as above if none comes.

The proof can be a survivor's `DropPrepare` that removes the coordinator and
names the joiner as a voter. A survivor leaves a joining slot out of its
membership epoch until it knows the commit, whether the slot was dropped
earlier or reserved at build time. Only the attempt the joiner acked last can
have committed. The joiner first checks the message against the membership and
generations its snapshot carries, because an apply cannot be undone. It then
applies the snapshot and votes. In a mesh of
four that vote is needed: the removal takes three of four voters.

The joiner checks that it can reach a majority only when its removal starts.
Before the snapshot it still counts players that left long ago, so an earlier
check could fail without cause.

Two cases still end in a halt: the survivors know the commit, but their
`DropPrepare` arrives after the wait; and only some survivors know it, so they
do not agree on the voters.

A lone survivor also halts if the join did not commit. It is one of two voters
and cannot tell the coordinator's death from its own network failing.

## Closing a pending reactivation

Source: `PendingReactivation` in `src/sessions/p2p_session.rs`.

Created when a valid `ReactivateSlot{h, F}` directive arrives; normally cleared
by a matching `JoinCommitted` or `JoinAborted` from the directive's
coordinator (whose delivery the re-ack convergence loop makes reliable; see
`NPEER_JOIN_LIFECYCLE_RESENDS`). After the survivor acks
(`reopened == true`) it never self-reverts on a timeout guess — a
self-revert can race a commit it has not yet heard about, and the joiner's
protocol-level input acks would then let it prune `pending_output` for
inputs a re-frozen queue silently dropped (permanent silent desync). Nor
does it self-CLEAR on observed input progress — a live joiner legally feeds
the reopened queue before an eventual abort, so progress is not proof of a
commit. The ordinary re-freeze path is an explicit matching `JoinAborted`
(coordinator authority).

If that message can be overtaken, because the joiner's or coordinator's
endpoint died, a newer directive arrived, or a removal or user disconnect
targets the slot, `close_unheard_reopened_attempt` ends the attempt by the
evidence described in "Commit evidence for an unheard attempt".

## Buffered-attempt budget

Source: `BufferedNPeerSnapshot::polls_buffered` in `src/sessions/p2p_session.rs`.

Polls this attempt has spent buffered awaiting its lifecycle close
(chunk N5, S34 residual 2). The per-poll re-ack + the coordinator's
outcome-symmetric responder make a lost lifecycle BURST recoverable,
but a permanently lossy joiner-bound path (acks flow, closes never
arrive) — or a coordinator that keeps polling but never answers —
would otherwise leave the buffer waiting forever (a buffered joiner
stops requesting, so nothing else can ever unstick it). Incremented
once per `P2PSession::poll_remote_clients` while buffered; on
reaching the session's `hot_join.serve_timeout_polls` budget (the
serve-side symmetry partner: neither side outwaits the other's
conclusion by an unbounded margin) the buffer is discarded, the
attempt tombstoned, and the joiner TEARS DOWN TERMINALLY
(`P2PSession::teardown_joiner_terminal` — fix round 1,
MAJOR-1). An in-session retry is unsound here: the unheard close may
have been the COMMIT (this joiner already acked, so the barrier may
have fired), after which the slot is no longer reserved, a resumed
`JoinRequest` is silently ignored, and the committed-but-silent slot
stalls the whole mesh while the retrying joiner's own polling keeps
every endpoint alive. A superseding strictly-newer snapshot rebuilds
this struct, so the counter resets per attempt.

Budget units (honest trade): the budget counts THIS session's own
`poll_remote_clients` calls, not wall-clock time — a fast-polling
joiner shrinks the real-time window (at the validated floor of 2 it
is nearly immediate). With the terminal conclusion that trade is
safe: a too-small budget costs a clean bounded re-join (teardown →
the survivors' bounded slot recovery → fresh-session retry at a
strictly later frame), never a wedge — whereas the pre-fix
in-session retry turned the same underestimate into the permanent
commit-flavor stall above.

## Torn-down joiner contract

Source: `JoinerState::torn_down` in `src/sessions/p2p_session.rs`.

Terminal-teardown latch (chunk N5 fix round 1). Set by
`P2PSession::teardown_joiner_terminal` when this joiner
concludes its session is unrecoverable: the buffered-attempt timeout
fired with no lifecycle close (the attempt's outcome is unknowable —
a lost-commit world has no in-session recovery at all), the
committed joiner detected a disconnect fold it structurally cannot
comply with (a converged freeze below its snapshot baseline), or the
apply on the matching `JoinCommitted` failed after the coordinator
committed the slot (#965), or the running joiner cannot backfill its
activation window to a survivor whose handshake finished late
(#953). After a failed apply the session is still `HotJoining` and
its sync layer may be partly reset to `S`; `advance_frame` keeps
returning `NotSynchronized`, so it is never read.

Durable by design (the MAJOR-2 lesson: `is_synchronized()` latches
true for `Running | Disconnected | Shutdown` endpoints, so a bare
`Synchronizing` fail-closed state silently resumes on the next
disconnect-path event). While set:

- `check_initial_sync` refuses the
  `Synchronizing -> Running` flip, so `advance_frame` keeps returning
  `NotSynchronized` forever;
- the N-peer joiner poll arm is inert (nothing is drained, buffered,
  acked, or requested — no snapshot can half-resurrect the session);
- every remote endpoint has been disconnected (the session is DARK:
  no keepalives reach the mesh, which is the documented
  joiner-teardown contract — see "Joiner endpoint death while
  reopened" — that lets every survivor's ordinary disconnect
  timeout fire and recover the slot boundedly even if the app keeps polling).

The app observes the conventional endpoint-`Disconnected` event for
the coordinator (the same surface as coordinator-loss teardown) and
rebuilds with a fresh session.

## Frames a 2-peer serve can still re-simulate

Source: `P2PSession::below_two_peer_activation` in `src/sessions/p2p_session.rs`.

Caps a frame about to become final for spectators, the replay or the
public confirmed accessors below the earliest frame a 2-peer hot-join
serve could still activate a reserved slot at (#1037, #1046).

Such a serve activates at `F = two_peer_activation_frame`: the last
saved frame, or an earlier one while some frames still have to be
simulated again (#1338). The players then
re-simulate `[F, ..)` with the joiner's inputs. The confirmation fold
excludes the reserved slot, so it runs to the local slot's last frame:
past `F` by the input delay, and past it by more under sparse saving,
where `last_saved_frame` trails the current frame. Streaming or
recording those frames with the slot's frozen value would disagree with
the players. While the host runs solo, `F` falls only when a removal has
frames simulated again, which nothing past the cut has made final yet, or
when an advance fails after saving and its save is dropped (#933); the
serve gate then also refuses to activate at or below a recorded frame,
so every later serve activates past every frame this made final. An N-peer serve
(more than one remote endpoint) activates differently and flushes before
its commit, so it is left alone.

The serve also never activates at or below a slot's last frame, the
departed player's freeze after a graceful drop (`poll_hot_join_host`),
so frames through that freeze are already final. The cap is therefore
the lowest, over reserved slots, of `max(F - 1, freeze)`;
a never-occupied slot's freeze is NULL. The gate can only be stricter
than this (it also defers at or below a recorded frame), so the cap
never reaches a frame a serve could still re-simulate. The result is
never below `Frame::NULL`.

## Sub-floor inputs after a join

Source: `P2PSession::input_below_hot_join_activation_floor` in `src/sessions/p2p_session.rs`.

Chunk-N5 noise downgrade (S34 residual 5): `true` when an
out-of-sequence remote input is for a frame **strictly below** a
hot-join activation floor that applies to it — the legitimate
pre-activation replay window, where the input duplicates history this
session already owns and dropping it silently is provably harmless:

- **Joiner role** (any slot): every frame `< F` is baked into the
  loaded snapshot (and, for the N-peer role, the bridge), and the
  coordinator's pending stream legitimately starts below `F` (its
  pre-pause sends were never acked while the joiner deferred input
  processing) — the post-apply un-defer then replays that window into
  the session-level sequence check on every join.
- **Reactivated slot** (any role): the sync layer's armed
  `reactivation floor` marks frames `< F` as the pre-activation era served by the
  freeze/bridge machinery; a stale retransmit below it is a duplicate
  of that era.

Anything at or above the floor keeps full severity — a genuinely
out-of-sequence input above `F` is real evidence (only a misbehaving
peer can produce one: correct peers' retransmits always re-send the
full un-acked window, so a gap can never arrive from one).

## Re-arming a reserved endpoint whose peer went silent

Source: `P2PSession::handle_event_inner` in `src/sessions/p2p_session.rs`.

Re-arm the dead endpoint back to the pristine reserved
shape (chunk N5 fix round 1). The endpoint synchronized
with the now-silent joiner and has its `remote_conn_id`
locked to that era; left `Running`-but-mute it would
silently filter every FRESH session's handshake forever
— the slot would stay reserved yet never again be
joinable by a rebuilt peer (the documented teardown
recovery: a joiner that times out / loses its
coordinator rebuilds with a fresh session). The rebuild
is the same era-fenced primitive the graceful-drop path
uses (`UdpProtocol::rearm_for_rejoin`) and the mirror
of the survivor's directive-time terminal re-arm; a
resurrected previous-era peer cannot wedge the rebuilt
endpoint (fresh connection ID, and its own gameplay traffic is
dropped while the rebuilt endpoint synchronizes). Gated
on `is_running()`: only a synchronized endpoint can
have fired `Event::Disconnected`, and a rebuilt one is
`Synchronizing` (so this can never loop).

Liveness trade (fix round 2 disclosure): the protocol's
`Event::Disconnected` is a silence-timeout verdict, not
proof of death. A joiner that merely stalled past
`disconnect_timeout` and then recovers could previously
resume IN-SESSION (the endpoint kept its old connection ID, so
the recovered joiner's next `JoinRequest` reopened a
serve); post-rearm that still-alive joiner's packets
are connection ID-filtered and it must instead complete its own
bounded coordinator-loss teardown and rebuild with a
fresh session. The trade is deliberate and bounded in
BOTH directions: a transiently-stalled-but-alive joiner
now costs a bounded fresh-session re-join (was: free
in-session resume), while a genuinely dead joiner goes
from a PERMANENT wedge (`Running`-but-mute endpoint
filtering every fresh handshake forever) to the same
bounded re-join.

### A joiner that goes silent before the handshake finishes

Source: `UdpProtocol::restart_handshake` in `src/network/protocol/mod.rs`.

The first good sync reply locks `remote_conn_id`, several round trips before the
endpoint is `Running`. A joiner that dies in between never causes an
`Event::Disconnected`, so the re-arm above does not run (#1219). Instead, an
endpoint that waits for a joiner starts its handshake again by itself once the
locked joiner has been silent for longer than the disconnect timeout, or four
sync retry intervals if that is longer. It forgets the joiner's connection ID,
the completed round trips and the outstanding requests. When the handshake
completes, it also forgets a `Goodbye` received during it, so that a later
silence is still reported.
Any packet with the locked connection ID counts as a sign of life, also one that
the endpoint drops because it is not `Running` yet.

The endpoint keeps its own connection ID, unlike in a re-arm. A joiner that only
stalled may already be locked to that ID, and it can still finish. It is alive
and wants this slot, so it is not the departed peer that the ID change of a
re-arm shuts out.

## Reactivation floor

Source: `UdpProtocol::reactivation_floor` in `src/network/protocol/mod.rs`.

Per-slot reactivation floor for the gossip merge: the agreed
pre-activation bound (`F - 1`) of the most recent reactivation of each
slot whose COMMIT this session has local evidence of, armed by
`arm_reactivation_floor` and monotone
(`max`) across reactivations. While armed for a slot, the merge
ignores incoming `disconnected` claims whose freeze frame is STRICTLY
below the floor: those are stale pre-reactivation carriers (packets in
flight at the sender's status flip — every retransmit rebuilds the
status at send time, so only genuinely in-flight packets can be stale)
that would otherwise permanently re-stick the cache and make this
survivor fail closed on uncertified gossip (#1003). Sound threshold: every commit participant
stamps its local receipt for the slot at exactly `F - 1` when it
reopens, so a GENUINE post-reactivation re-drop's freeze frame — a
`min` over participants' receipts — is always `>= F - 1`, while every
pre-attempt claim carries the old freeze frame `f0 <= S = F - 1`.

**Lifecycle (commit-evidence-only arming; session-33 round-2 review
Finding 1):** the threshold theorem is valid only in COMMITTED worlds,
so the floor arms exactly when this session acquires commit evidence
(coordinator commit; survivor `JoinCommitted` receipt; commit-evidence
implied/local close) and NEVER at the pre-commit reopen. In an aborted
world the mesh's live convergence target IS the pre-attempt
`f0 < F - 1` — a floor armed at reopen would filter it forever,
pinning the survivor's confirmed frame at `F - 1` and stalling the
whole mesh behind it. Window coverage: pre-reopen the slot is
reserved/frozen at the f0 truth; from reopen to commit evidence the
session's pending-reactivation shield keeps the disconnect fold off
the slot (a re-stuck cache is tolerated and re-seeded at the
evidence point); from commit evidence on, the floor filters; an abort
restores the f0 truth with the floor still unarmed, so the genuine
drop gossip re-converges. The single ambiguous corner is `f0 == F - 1`
exactly (a serve opened at the very freeze frame, i.e. the coordinator
never advanced between the drop and the rejoin): a stale carrier is
then indistinguishable from an instant post-commit re-drop while the
player mesh ignores `ConnectionStatus::epoch` (only spectators read it)
— the same no-epoch root
cause as the session-31/32 residual corners, tracked as the epoch
wire-format future-work item. Bounded: `num_players` entries,
validated at construction.

## Arming the reactivation floor

Source: `UdpProtocol::arm_reactivation_floor` in `src/network/protocol/mod.rs`.

Arms the slot's `reactivation_floor` (see "Reactivation floor" above)
at `floor_frame` (`F - 1`), max-monotone across reactivations.

MUST be called only at a **commit-evidence point** (coordinator commit,
survivor `JoinCommitted` receipt, or a commit-evidence implied/local
close): the floor's `>= F - 1` re-drop theorem is valid only in
committed worlds. Arming at the (pre-commit) survivor reopen is a
liveness bug (session-33 round-2 review Finding 1): after an ABORT the
mesh's live convergence target is the pre-attempt freeze `f0 < F - 1`
— exactly what an armed floor filters — so a post-reopen-aborted
survivor would pin its confirmed frame at `F - 1` forever and stall
the mesh. The pre-commit window needs no floor: the session's
pending-reactivation shield exempts the slot from the disconnect-
convergence fold for the attempt's whole lifetime, and the
commit-receipt re-seed un-sticks any cache a stale claim re-stuck
mid-attempt.

Once armed the floor persists for the endpoint's lifetime (every
world in which it armed is committed, so the genuine convergence
target is always `>= F - 1`); only
`rearm_for_rejoin` resets it (constructor
rebuild) — and the rearmed endpoint is the JOINER's, which is
fold-excluded (reserved) until its own next reopen re-seeds it, so the
reset floor is never consulted while stale.

## Re-seeding a reactivated slot

Source: `UdpProtocol::seed_peer_connect_status_for_reactivation` in `src/network/protocol/mod.rs`.

Re-seeds this endpoint's cached view of `handle`'s connection status to
`{connected, last_frame}` — the N-peer slot-reactivation un-stick. The
seed deliberately does **not** arm the slot's `reactivation_floor`;
only `arm_reactivation_floor` does,
and only at commit-evidence points ("Reactivation floor" and "Arming the
reactivation floor" above show why a reopen-armed floor is a liveness bug).

The gossip merge (`merge_peer_connect_status`) is deliberately
**sticky-disconnected**: once a peer claims a slot disconnected, later
`connected` gossip never resurrects the cached view (that stickiness is
what makes drop convergence loss/reorder-safe, and it is also what makes
an *aborted* reactivation attempt's transient `connected` gossip
invisible to non-participants). A **committed** reactivation therefore
needs this explicit out-of-band reset, invoked by the session at its own
reactivation points (coordinator commit; survivor reopen and
commit-receipt) — every mesh member un-sticks its own caches when *it*
learns the slot is live. `last_frame` is seeded to `F - 1` (the agreed
pre-activation bound every reopening peer also stamps locally), which is
faithful: every participant of a committed attempt reopens the slot at
exactly `F`. Subsequent genuine gossip max-merges forward from there.
A pre-commit (reopen-time) seed is equally safe without a floor: a
stale `disconnected` claim re-sticking the cache mid-attempt is
tolerated by design — the session's pending-reactivation shield keeps
the fold off the slot for the attempt's lifetime, and the
commit-receipt re-seed un-sticks the cache again — while after an
ABORT the re-stuck `{disconnected, f0}` view is exactly the state the
mesh re-converges on.

## Joiner endpoint cache bootstrap

Source: `UdpProtocol::seed_peer_connect_status_for_joiner_bootstrap` in `src/network/protocol/mod.rs`.

Seeds this (freshly rebuilt joiner) endpoint's cached view of `handle`
to `status` WITHOUT arming the reactivation floor — the N-peer
joiner-endpoint cache bootstrap.

A rearmed joiner endpoint holds default `{connected, NULL}` caches for
EVERY slot; once it is un-reserved at the reactivation point, those
NULL terms enter the session's confirmed-frame fold and pin the
session's confirmed frame at `NULL` until the joiner's first own
gossip arrives — a mesh-wide stall window (and, for a capped survivor,
a gossip-silence wedge that can starve the coordinator's
wait-then-capture gate). The session therefore bootstraps the caches
at its reactivation point with claims the snapshot contract makes
faithful: the joiner participates only by acking the snapshot at
`S = F - 1`, which bakes in every slot's effects through `S`, so live
slots are claimed `{connected, min(local view, F - 1)}` and dropped
slots keep the agreed frozen view. Soundness: every fold consuming
these claims `min`s them with the folding session's own receipts, so a
bootstrap claim can never make a session confirm an input it does not
hold — it only stops the rebuilt endpoint from vetoing with `NULL`.
(The one fold that uses gossip alone, for a locally disconnected slot
that is not mesh-agreed, is safe because the caller caps each live seed
at its own receipt.)
The floor is NOT armed here: the floor's `>= F - 1` re-drop theorem
holds only for the reactivated slot itself (other slots can genuinely
re-drop below `F - 1` when a lagging third party's receipt trails the
snapshot frame).

The joiner seeds its own endpoints to live peers the same way when it
applies the snapshot (#1169), from the statuses it has just stamped. Its
link to a survivor can finish the handshake after its link to the
coordinator, and until that survivor's first `Input` arrives the default
view says `{connected, NULL}` for every slot. Next to the coordinator's
claim that a slot is dead, that reads as a freeze at `NULL`, below the
joiner's snapshot baseline, and the joiner used to tear itself down.

A seed is not proof of what that survivor holds: the coordinator's capture
gate does not consult a peer it has pruned or is still synchronizing with.
The seeds are safe for three other reasons:

- Live slots are claimed through at most `S`, which the state the joiner
  loaded already contains.
- Confirming past `S` needs real gossip from every running, unreserved
  peer, and each packet carries that peer's claims for all slots.
- A lower freeze that a survivor really claims still wins, because the
  gossip merge keeps the minimum. The joiner then fails closed.

## Connection IDs across a re-arm

Source: `UdpProtocol::rearm_for_rejoin` in `src/network/protocol/mod.rs`.

The rebuilt endpoint must NEVER reuse a recent era's conn_id. If a vacating
peer is still live when the slot re-arms (a voluntary leave: the session
removed the player while the remote process keeps running briefly), that
peer still holds the OLD conn_id as its learned `remote_conn_id`. With a reused
conn_id it would accept and answer the rebuilt endpoint's sync handshake; the
rebuilt endpoint would then complete synchronization against the doomed peer
and lock `remote_conn_id` to it — permanently filtering out the future
rejoiner (a silent liveness blackhole).

The fence is a **monotonic counter**: the rebuilt era's conn_id is the
previous era's conn_id plus one (skipping every ID whose low 16 bits
are zero). This is
strictly stronger than re-rolling a fresh random conn_id and excluding only
the *immediately-previous* value — it makes the conn_id distinct from EVERY
era while walking the `2^32 - 2^16` valid-ID namespace, so a ghost from
*any* recent era (not just the last one) can never match. Recurrence is
impossible until that namespace is exhausted, at no extra state. The
**initial** connection ID
stays randomly drawn — so two unrelated endpoints do not share a counter
origin and a stale packet from an earlier *connection* to the same address
is still filtered — and only the rearm transition is monotonic. The RNG
stream is still carried across the rebuild so the unrelated sync-request IDs
stay reproducible under a deterministic `protocol_rng_seed` and never reset.
