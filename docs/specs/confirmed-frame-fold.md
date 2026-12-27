# Confirmed-Frame Fold

These notes explain how a `P2PSession` folds its confirmed frame: the gossip-min bound of
each remote slot, the double-failure-relay floor round, and the hot-join shields around them.
They were moved out of the source comments in `src/sessions/p2p_session/lifecycle.rs` and
`src/network/protocol/mod.rs` so the published crate does not ship them (#593); the code keeps
a short summary. Labels such as S41 or S55 name the design-review sessions that produced an
argument, and the TLA+ models they cite live in `specs/tla/`.

## Remote slot confirmed bound

Source: `P2PSession::remote_slot_confirmed_bound_with_topology` in `src/sessions/p2p_session/lifecycle.rs`.

Returns the `P2PSession::confirmed_frame` contribution for a **remote** slot,
or `None` when the slot's disconnect is mesh-agreed (the slot is then
excluded from the confirmed-frame minimum; its frozen input value
carries it).

### Why (GGPO `PollNPlayers` gossip-min semantics — the N0 freeze barrier)

Upstream GGPO's N-player confirmed frame (`PollNPlayers`) folds, for
every slot, the minimum over every endpoint's gossiped
`peer_connect_status[slot].last_frame`, **including the local view only
while `local_connect_status[slot]` is not disconnected** — once the
slot is locally disconnected the local term is skipped and only the
gossip terms remain. This helper mirrors that exactly:

- **Connected slot:** `min(local receipt, gossiped views)`. With no
  contributing endpoints the local receipt alone (pre-barrier value).
- **Locally disconnected, NOT yet mesh-agreed** (some running endpoint
  still reports the slot connected): the gossiped views ONLY — the
  local detection/freeze value is dropped from the fold.
- **Mesh-agreed** (locally disconnected and no running endpoint still
  reports it connected): `None`, the slot leaves the minimum.

Using local receipt alone (the pre-barrier behavior) lets a survivor's
confirmed frame race past the mesh-agreed freeze frame `F` of a
dropping peer under asymmetric loss, with two damage mechanisms:

- **Window floor (the mechanism the red repros actually hit):** the
  race lets `current_frame` run so far that the `F + 1` rollback
  target falls below the rollback-window floor. The session then
  re-simulated only from the floor, leaving every frame in
  `(F, floor)` permanently uncorrected; it now fails closed instead (see
  [Rollback reach](#rollback-reach)) (the constant post-floor offset
  in the red-test output shows the frozen-value re-roll itself had
  SUCCEEDED — only the resimulation was clamped short).
- **Ring eviction (extreme stagger only):** the dropped slot's input
  at `F` is genuinely lost only once the input ring wraps over it
  (receipt stagger >= the ring capacity, twice the configured queue
  length since #894), at which point the convergence re-roll
  `set_frozen_value_at(F)` / first-freeze `freeze_at(F)` fail-safes
  into a stale value. Note that
  `set_last_confirmed_frame`'s logical discard alone does NOT defeat
  the re-roll: `discard_confirmed_frames` only moves the ring's
  tail/length, and `confirmed_input` indexes the ring modulo its
  capacity without a tail check, so a "discarded" frame's bytes remain
  readable until physically overwritten.

Folding the gossiped views caps the confirmed frame itself, which
closes both mechanisms at `N == 3`; at `N >= 4` it strictly narrows
them (see the documented residuals below).

### Soundness of dropping the local term once locally disconnected

The bound may then EXCEED the local freeze value `L_local` — that is
safe:

- Frames above `L_local` are confirmed via the frozen-value branch (the
  sync layer serves the frozen `last_confirmed_input` for a
  disconnected slot past its `last_frame`), which is self-consistent
  regardless of confirmation pacing — no real input above `L_local` is
  ever needed for them.
- Any future converged freeze `F'` is the min over the convergence
  fold's terms ({the possibly mined-down local view} ∪ {running
  endpoints' reported values}; see
  `P2PSession::update_player_disconnects`). Case 1: `F'` equals the local
  term. The mining-down of that term only ever comes from
  endpoint-term overrides (`update_player_disconnects` passes a
  `queue_min_confirmed` folded over endpoint terms into
  `P2PSession::disconnect_player_at_frames`), and the gossip-only bound is
  <= every endpoint term, hence <= any such override — so
  `confirmed <= override`, the re-roll input at the override frame is
  retained (discard runs through `confirmed - 1`), and the
  `override + 1` rollback target stays inside the rollback window
  (the throttle caps `current <= confirmed + rollback_window`). If `F'`
  is the ORIGINAL local detection value (never mined), no re-roll below
  it is ever needed — the frozen value was captured at detection time,
  when the pre-detection bound (which still folded the local term) had
  held `confirmed <= L_local`. Case 2: `F'` equals some endpoint `j`'s
  term: the gossip-only bound <= our cache of `j`'s term <= `F'`
  directly. Either way confirmation never outruns data needed for any
  future convergence.
- **Liveness (why the local term is dropped):** connect-status
  gossip travels only in Input messages, a session capped at
  `confirmed + rollback_window` with a fully-acked send queue sends no
  Input messages, and `update_player_disconnects` runs in
  `advance_frame` BEFORE the throttle. Under asymmetric loss both
  survivors can burn their entire window against the lagging receipt
  `F` before either detects the drop; folding the local detection value
  would then keep BOTH bounds at `F` — both capped, both gossip-mute
  (KeepAlives carry no connect status). Before the connect-status
  nudge existed this was a permanent, silent deadlock; with the nudge
  it would still hold every staggered release hostage to the nudge
  cadence. Gossip-only folding (GGPO parity) instead lifts the low
  survivor's bound to its peer's stale-HIGHER gossiped view
  immediately, restoring headroom so its ordinary Input packets deliver
  the `disconnected@F` gossip and the mesh converges without waiting on
  any timer.

### Liveness closure: the connect-status nudge

Gossip-only folding alone is NOT enough for liveness. The common clean
drop (zero stagger: every survivor's receipt of the dying peer is
EXACTLY equal, e.g. a process kill on a quiet link) leaves every
post-detection gossip-only bound equal to the other survivors' stale
`connected@F` caches = `F`; with every survivor capped and fully
acked, no Input message ever carries the disconnected gossip and mesh
agreement is unreachable — a permanent pin. At `N >= 4` the staggered
variant deadlocks too: only the min-receipt survivor regains headroom,
while the others each wait forever for another MUTE peer's gossip.
Both pins are closed at the protocol level: while
`P2PSession::connect_status_nudge_needed` reports a locally-disconnected,
not-yet-mesh-agreed slot, every running remote endpoint that is
**input-idle** (no real Input message sent for a keepalive interval
and an empty send queue — active input traffic already carries the
status, so the nudge never alters an advancing session's packet
stream) re-sends a status-bearing duplicate Input message built from
its retained `last_acked_input` on the keepalive cadence
(`UdpProtocol::send_connect_status_nudge`) — so a drop's hold is now
bounded by ~`disconnect_timeout` + the nudge cadence + delivery,
even when every survivor is gossip-mute. Regression-pinned by the
clean-drop and N=4 mutual-mute repros in `tests/sessions/peer_drop.rs`.

**Asymmetric cutoff (the nudge stops before everyone has agreed):**
`P2PSession::connect_status_nudge_needed` clears on LOCAL mesh agreement,
but release is a GLOBAL condition — a peer that has not yet agreed
still needs this session's view. From the cutoff on, that view rides
only this session's real Input traffic: its next fresh send and the
`running_retry_interval` retransmission of any still-unacked pending
Input. The retransmission timer is therefore load-bearing for global
release, which is why `on_input` refreshes its pacer
(`running_last_input_recv`) only for packets that stage at least one
NEW frame — a progress-free packet stream (e.g. a still-nudging peer
on the keepalive cadence) must never suppress it (see the gate in
`UdpProtocol::on_input` and the blackout regression in
`tests/sessions/peer_drop.rs`).

### `N >= 4` corners and their closure

The barrier closes the desync at `N == 3` and strictly narrows it at
`N >= 4`. Two `N >= 4` corners were originally documented here as open;
**Session 41 arbitrated both red-test-first** and found they collapse to
ONE genuine residual. The unifying invariant: confirmation can outrun a
freeze frame ONLY when the low value's source endpoint LEAVES this
session's fold (fold-membership asymmetry). Both folds —
`P2PSession::remote_slot_confirmed_bound_with_topology` (the confirmed bound) and
`P2PSession::update_player_disconnects` (the freeze override) — iterate the
identical `is_running()` / non-reserved endpoint set, so a term in one
fold is in the other (the membership is identical unconditionally).
Within any snapshot the bound equals the applied freeze in the
general-drop case both corners live in; an active reopened hot-join
reactivation instead clamps the bound conservatively ABOVE the raw terms
(`attempt_clamp`) while the override skips that handle — `bound >=
override`, never an overrun. Neither corner is a regression (the
pre-barrier code had no bound at all). Both require at least three
survivors.

- **Stale-echo freeze — NOTABUG (arbitrated S41).** A stale-low term
  held by a STILL-RUNNING endpoint is folded into the confirmed bound
  AND the override identically, so confirmation is pinned AT the freeze
  value and never overruns it (proven by the `stale_echo_*` unit probes
  and `p2p_n4_stale_echo_freeze_*` in `tests/sessions/peer_drop.rs`,
  where the victim is pinned low with byte-identical confirmed state).
  The only cross-call escape — a still-running endpoint adopting a lower
  freeze on its disconnect-flip (`merge_peer_connect_status`'s
  first-disconnect `last_frame = remote.last_frame`) below an
  already-confirmed frame — is UNREACHABLE in a full mesh: for any
  endpoint to gossip a low `{disconnected, F}` we would adopt, some
  running endpoint must have gossiped that low `F`, and broadcast gossip
  (every input packet carries the full connect-status vector; the merge
  runs even for undecodable packets) delivers the same low `F` to US,
  pinning our own bound at `F` before we can confirm past it. The escape
  requires that source endpoint to be absent from our fold — i.e. the
  double-failure relay below. (`N == 3` is doubly safe: a survivor has
  one other survivor endpoint, so the flipping packet IS the term it
  would min.)
- **Double-failure relay — CLOSED (arbitrated S41, fixed S55).** The one
  genuine residual. When the global-min origin survivor DIES (its
  endpoint goes non-running and is pruned from BOTH folds) AFTER
  relaying its low freeze `F` to a third survivor but BEFORE delivering
  it to us, and the relay is loss-delayed, our bound (no longer folding
  the dead origin) could otherwise confirm and DISCARD the dropped
  slot's real inputs in `(F, window_floor]`; the relayed
  `{disconnected, F}` then lands, the rollback target `F + 1` is below
  the prediction-window floor (such a session used to stay live; it now
  [fails closed](#rollback-reach)), and the
  discarded frames keep our real-input state while the relaying survivor
  froze at `F` — a permanent cross-survivor confirmed-STATE divergence
  whose CONVERGED confirmed inputs still match (frozen at `F` on both),
  so no input comparison can reveal it; only an application-supplied
  state checksum covering the affected frames would. This is the
  `N >= 4` instance of the discard-before-convergence residual the
  barrier closed at `N == 3`; it needs TWO simultaneous failures (origin
  death + relay delay).

  The sequence-numbered floor round closes it: while the relay topology
  is engaged (`P2PSession::pessimistic_floor_relay_topology`), every poll
  solicits each folded relay's CURRENT pessimistic queue-min floor over
  the dedicated `FloorRequest`/`FloorReply` channel
  (`P2PSession::pessimistic_floors`), which surfaces a departed origin's low
  even after its endpoint leaves this fold. Until a reply for the current
  prune generation is fresh, `P2PSession::slot_round_incomplete` holds the
  slot's contribution at the current confirmed frame, so the contested
  window is never confirmed and discarded; once the reply lands, the fold
  consumes the reorder-immune `min(last_frame, round_floor)` and
  convergence follows down. The policy is machine-verified
  (`AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55).
  The hold and release are pinned by
  `confirmed_frame_post_prune_unreplied_relay_holds_at_last_confirmed`
  and `remote_slot_confirmed_bound_consumes_relay_floor_round_after_prune`;
  the end-to-end partitioned-certificate choreography
  `p2p_n4_double_failure_certificate_partition_fails_closed` /
  `p2p_n5_double_failure_certificate_partition_fails_closed` in
  `tests/sessions/peer_drop.rs` guards the held frontier.

The S41/S42/S44 arbitration still explains why the wire round (rather
than a cheaper alternative) is required: a dead-survivor TOMBSTONE fold
regresses liveness (a dead laggard's retained low term pins a still-live
slot forever — `Tombstone` cfg, conflicting with the S25
`is_running()`-filter arbitration), and the NO-WIRE / cache-only
"inherited floor" is UNSOUND via the *corroborate-then-drop race* — a
peer corroborates connected-above-floor and then drops the slot low with
its disconnect gossip still in flight, so we confirm+lock real inputs
above the freeze (`InheritedFloor` cfg). A cache lags the corroborator's
own in-flight drop, so PASSIVE gossip alone cannot be the commitment —
the fresh-ack *round* (not just a wire field) is necessary. Byzantine
peers are out of scope entirely.

### `N == 2` identity (normal operation)

The only remote slot's gossip term is that peer's SELF-claim, which is
always >= the direct receipt term (a packet carrying inputs through
frame `k` carries a self-claim `>= k`), so the connected-slot min
collapses to the local receipt. After the `N == 2` remote drops, its
endpoint is disconnected (not running), the fold is empty and the slot
is excluded exactly as before. One named transient window falls
outside this identity, in the strictly CONSERVATIVE direction
(the bound dips below the pure local receipt; nothing is confirmed
early):

- **Hot-join activation:** the host reopens the joined slot with a
  synthetic `last_frame = F - 1` while the rebuilt endpoint's status
  cache is still the default `{connected, NULL}`, so
  `P2PSession::confirmed_frame` reports `Frame::NULL` (not `F - 1`) until
  the joiner's first input packet delivers real gossip.

### Release/liveness of the connected-slot hold

The bound rises as gossip lands (every input packet carries
connect-status; the merge runs even for undecodable packets), a
never-detecting survivor follows via the propagated disconnect path in
`P2PSession::update_player_disconnects`, and a dead survivor's endpoint
times out (not running) and leaves the fold — so a hold is bounded by
~`disconnect_timeout` plus gossip delivery (plus the nudge cadence
when survivors are input-idle, see above). One bounded delay worth
naming: a `DisconnectBehavior::Halt` peer inside an otherwise
`ContinueWithout` mesh stops advancing (and therefore stops gossiping
fresh views) the moment it halts, so it holds the other survivors'
bounds until ITS endpoints time out and leave their folds — bounded by
the same `disconnect_timeout`, but a real added delay. While held,
`advance_frame` returns `Ok` with no `AdvanceFrame` request (the
normal prediction-window throttle), never an error.

### Hot-join reserved endpoints

Reserved/rearmed hot-join endpoints can sit `Running` with a freshly
reset default `{connected, NULL}` status cache before their joiner
activates; folding them would pin the bound to `Frame::NULL` forever
(e.g. a host whose joiner abandons the join mid-handshake), so they are
skipped — matching how `remote_is_connected` and `check_initial_sync`
gate them out. **Fold alignment (cross-reference):**
`P2PSession::update_player_disconnects`' endpoint fold carries the same
reserved-endpoint guard (aligned when the N-peer survivor machinery made
reserved endpoints coexist with multi-survivor folds): without it, a
reserved endpoint's default `{connected, NULL}` cache would both block
mesh agreement and mine convergence overrides down to `NULL` there.

## Rollback reach

Source: `P2PSession::rollback_load_target` in `src/sessions/p2p_session/lifecycle.rs`.

A session has two limits (#1244). It advances only while it is less than `max_prediction` frames past
the inputs it received, and less than `rollback_window` past the confirmed frame. `rollback_window`
is `max_prediction` with one remote machine, where received inputs are confirmed at once, and twice
that with more, where confirmation waits one more trip for the reports. The confirmed frame itself
does not depend on either limit, so nothing in the fold above changes.

Everything that reaches back from the current frame covers the rollback window: the saved states,
the rollback floor, the forced save of sparse saving, the checksum cells, the replay refresh, the
frames a hot-join host serves, and the input queues. The received inputs that an endpoint keeps to
decode later packets still cover `max_prediction`: on each link both sides stay within
`max_prediction` frames of the other's inputs, as with two machines.

A rollback can only start inside the rollback window, at an input the queues
still hold, and in sparse mode at a checkpoint. If the first wrong frame lies
below all of those, the frames in between can never be corrected. The session
used to re-simulate the part it could reach, warn, and run on with a state it
knew was wrong. It now fails closed at the first wrong frame (#1176): the
advance returns `NotSynchronized`, `confirmed_frame()` and replay checksums stop
there, and spectators get no further frames. A poll that learns of such a
correction halts at once, so the application cannot read a confirmed frame past
it. Frames already sent to spectators cannot be taken back.

A certified drop never needs this, for any number of players:

- the cut is at or above `held_at` on every participant that applies it, because
  a lower one is refused and fails closed;
- `held_at` is at or above every frame the session ever confirmed; and
- the current frame is at most `rollback_window` past the last confirmed frame,
  and inputs are kept from the frame before it.

So the rollback to the cut starts at the window floor at the lowest. Uncertified
gossip about a connected player freezes nothing: from one peer it is
[doubted](coordinated-removal.md#false-reports-of-a-removal), from two it fails
closed (#1003). What is left is
a freeze lowered without a certificate: the hot-join corners in
[Pending-reactivation clamp](#pending-reactivation-clamp) and
[Reactivation shield](#reactivation-shield), which need a mesh of 4 or more and
a second failure during the join.

Two cases are outside this check:

- **Lockstep** never rolls back and never needs to. It simulates a frame only
  once the frame is confirmed, so an accepted cut is never below a frame it ran.
- **A save the application never filled.** If the chosen start frame has no
  state to load, the advance returns an error, the session frame does not move,
  and the next call retries, because the save may still arrive. Until then
  `confirmed_frame()` and the replay are not capped.

Sparse saving also rolls back only to force a save. No frame is wrong then, so
that rollback may start later than asked and never halts the session.

## Relay-topology gate

Source: `P2PSession::pessimistic_floor_relay_topology` in `src/sessions/p2p_session/lifecycle.rs`.

The **fold-membership-asymmetry gate** (Session 41's unifying invariant)
for the double-failure-relay fix — slot-independent, so it is computed
once and shared by `P2PSession::remote_slot_confirmed_bound_with_topology` (which consumes a
relay's fresh round floor) and `P2PSession::slot_round_incomplete` (which arms
the post-prune fresh-ack hold).

The residual — and hence any need to consume a relay's PESSIMISTIC floor
instead of its own `last_frame` — can arise ONLY when a low-value origin
has LEFT this session's fold, i.e. this session has PRUNED a remote
endpoint (an explicit `remove_player` or a disconnect timeout drove it
non-running) AND a separate RELAY peer is still running to surface that
pruned origin's low. Two conditions, both required:

1. `observer_pruned_a_peer`: at least one non-running, non-reserved
   remote — the origin that left the fold. With every remote still
   running, the one-hop fold folds each live peer's view directly (a
   still-running endpoint's stale-low is the S41 *stale-echo* NOTABUG,
   caught unconditionally).
2. `>= 2` running, non-reserved remotes — the residual is an N>=4
   phenomenon (observer + pruned origin + a distinct RELAY + the dropped
   slot). A 2-survivor mesh (one running remote after a drop) has no
   relay, so the S32 barrier already converges it; consuming the
   pessimistic floor there only adds a two-hop circular lag that
   needlessly pins confirmation.

Gating on both keeps steady-state AND N<=3 post-drop pacing at the one-hop
minimum (ZERO added cost / no liveness pin) while still closing the
residual the instant the N>=4 relay topology forms. **Soundness:**
`specs/tla/DoubleFailureRelay.tla`'s `Baseline` (no pessimistic floor)
violates `NoConfirmedDivergence` ONLY when an origin is pruned
(`gone`/per-observer `pruned`) in the relay topology; outside it the
one-hop fold is sound, so restricting the floor's consumption to that
window is a sound strict subset of the model-verified unconditional
`AsyncSoundTarget`. Reserved hot-join endpoints (a slot awaiting its
joiner) are neither a prune nor a relay, so they are excluded from both.

**Caveat (#1003):** that model freezes locally, with no certificate, and
with this gate added it violates `NoConfirmedDivergence` at N=4.
Production reached the same divergence through uncertified gossip
adoption. Now such a report is doubted, or fails closed if two peers send it,
so a running session no longer newly freezes a live slot from gossip alone. The model does not describe that
regime yet; a certificate-aware model is tracked with #995.

### Leaving the fold

An endpoint is in the fold while it runs and is not reserved for a hot-join. When
one leaves, every relay must answer a new round before its floor is trusted again
(`P2PSession::reset_floor_round_on_prune`). Besides an ordinary drop, that happens
on a survivor that has reopened a joiner's slot, because the joiner is then in its
fold before the host commits the join (#1167):

- The joiner dies. The survivor reserves the slot again and re-arms the endpoint
  in the same poll.
- The host aborts the serve. The survivor reserves the slot again while the
  joiner's endpoint keeps running.
- The survivor misses that abort and learns of it from the retry's
  `ReactivateSlot`. It closes the old attempt and reopens the slot in one poll.

A joiner has one more case: applying its snapshot reserves each slot carried dead,
whose next occupant may already run with it.

So the reset runs at the step that takes the endpoint out:
`P2PSession::disconnect_player_at_frames` for a drop,
`P2PSession::restore_pre_reopen_frozen_state` for an aborted attempt, and
`P2PSession::apply_buffered_npeer_snapshot` for a joiner. Each poll
and advance also compares every endpoint's membership with the last check, and a
re-arm carries the last observed value over to the rebuilt endpoint. A reserved
endpoint that stops was not in the fold, so it resets nothing.

## Settling the floor round

Source: `P2PSession::every_drop_settled` in `src/sessions/p2p_session/lifecycle.rs`.

`true` when no drop this session knows of can still need the floor
round (#995).

Let `S` be the slots this session committed under a quorum
certificate (`coordinated_drop.committed`) that are locally
disconnected. The drops are settled when every pruned endpoint's slots
are in `S` and every running, non-reserved relay reports exactly `S`
disconnected: each pruned slot is then committed and mesh-agreed, and
no relay reports a disconnect that is not settled here.

A certificate freezes a slot at the cut, the maximum receipt of a
strict-majority quorum, so the hazard the round guards against (a
queue-min freeze below what a pruned observer confirmed) needs an
uncertified freeze. A relay that holds one for a slot outside `S` (a
reserved slot, an aborted reopen, a `Suppress` lowering of an unfenced
freeze) reports a set other than `S`, which keeps the round engaged.
The hot-join paths that reopen, restore, or reseed a slot are in
neither model, so the round also stays engaged while a reactivation or
serve is in flight (`HotJoinState::reactivation_in_flight`). A later
prune leaves an endpoint with no commit, which re-engages the gate, and
`P2PSession::reset_floor_round_on_prune` resets every relay's freshness for
it; `P2PSession::drive_floor_round` also resets it while the gate is off,
so re-engaging without a prune waits for a fresh round too.

`specs/tla/RelayDisengage.tla` checks the rule with certified freezes:
every gate there, `Off` included, keeps `NoConfirmedDivergence`.
`DoubleFailureRelay.tla` has no commits, so its `..._Disengage` rule
never disengages; there the two weakened rules (`..._MeshAgreedOnly`,
`..._Uncommitted`) diverge, which is why both conjuncts are kept. This
check is slightly stricter than the modeled rule: a committed slot
whose endpoint is not pruned (a reserved hot-join slot) must be
mesh-agreed too, which only keeps the round on longer.

The relay gate reaches this only after a prune with at least two
running relays; `P2PSession::apply_settled_drop_cuts` also runs it on every
advance while a drop is committed (#986). A relay reports at least `S`
when it reports every member, so it reports exactly `S` when its
disconnected count (`UdpProtocol::peer_disconnected_count`) is `|S|`.
Both callers therefore rely on that count being exact in release
builds: the disconnect fold's fail-closed handling of uncertified
gossip (#1003) runs only when this check fails, for example when a
relay reports a slot outside `S`. One walk over the
endpoints, `O(R * C)` for `R` remote endpoints and `C` committed
slots, plus one map lookup per pruned slot. Allocation-free: up to
`SETTLED_SLOTS_INLINE` settled slots are copied to the stack once.

## Post-prune hold

Source: `P2PSession::slot_round_incomplete` in `src/sessions/p2p_session/lifecycle.rs`.

Returns `true` when slot `handle` must take the **post-prune fresh-ack
HOLD** of the double-failure-relay floor round (the verified-sound mode
`AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55 — the
connected-relay reorder facet; this subsumes the S49 cold-cache facet
`AsyncAckSoundFresh`): the relay-topology gate
(`P2PSession::pessimistic_floor_relay_topology`) is engaged AND some folded
running, non-reserved remote reports `handle` **connected** but has NOT
yet delivered a `FloorReply` for the current prune generation
(`UdpProtocol::floor_round_is_fresh` is `false`).

Such a connected relay's connect-status `last_frame` cannot be trusted as
its floor: it is its own (possibly high) receipt, NOT a freeze, so it can
hide a departed origin's low the relay still folds. We must complete a
fresh post-prune **round** — issue a `FloorRequest`, await the relay's
reorder-immune `FloorReply` — before trusting its floor. While the round
is incomplete,
`P2PSession::confirmed_frame` caps such a slot's contribution at the current
confirmed frame (the spec's `CurBound` hold), holding until every folded
connected relay replies at the current generation or the slot mesh-agrees.
(A relay reporting `handle` **disconnected** is excluded: its `last_frame`
IS its authoritative queue-min freeze — merged reorder-safely by
`merge_peer_connect_status` — so `P2PSession::remote_slot_confirmed_bound_with_topology`
folds it directly with no round, the S53 disconnected-relay closure.)

This is the **observer-side fresh-ack ROUND**: a `Prune` resets freshness
for every relay (`UdpProtocol::reset_floor_freshness`), so a fresh prune
re-arms the hold until the round completes again — exactly the
spec's "complete a post-prune round before trusting any relay's floor."
It defeats the **stale-first race** the passive `ConnectionStatus.epoch`
gate could not (`AsyncAckSoundEpoch`, machine-DISPROVEN in S52): a
reordered stale-HIGH gossip floor never lands in the round's dedicated
reply cache (`UdpProtocol::round_floor`) and never marks the round fresh.

**ZERO COST OUTSIDE THE RELAY TOPOLOGY:** `relay_topology` requires this
session to have pruned a remote AND ≥2 remotes still running (the N≥4
double-failure shape), so in 2-/3-peer sessions and the steady state this
always returns `false` and confirmation paces at the one-hop minimum.

## Pending-reactivation clamp

Source: `P2PSession::remote_slot_confirmed_bound_observation_over` in `src/sessions/p2p_session/lifecycle.rs`.

N-peer pending-reactivation shield, bound leg (companion to the
fold shield in `update_player_disconnects`): while this survivor
holds the REOPENED attempt `(handle, F)`, the attempt owns the
slot's status, but the paused coordinator (and any not-yet-reopened
survivor) keeps gossiping the pre-attempt `{disconnected, f0}`
truth, re-sticking this session's caches (the merge floor is
deliberately NOT armed pre-commit — see
`UdpProtocol::arm_reactivation_floor`). Folding those claims raw
would dip this survivor's confirmed bound to `f0` for the whole
attempt, freezing its own advance and stalling spectator/replay
flushes mid-join. They are therefore folded CLAMPED to the seeded
`F - 1` — the value the reopen seed stamped and the commit-receipt
re-seed would restore — never skipped (session-33 round-3 review
Finding 1: a skip removes the cap with the dip, and a post-reopen
ABORTED world then lets a leaked survivor confirm past `F`).

Soundness, quantified over BOTH worlds:

- **Aborted (or still-open) world:** the clamp guarantees
  `confirmed < F` while the pending is held, so the eventual
  restore (`disconnect_frame = min(.., F)`) never re-simulates a
  frame this session already confirmed. The cap is engaged before
  `confirmed` could cross `F`: crossing requires every live peer's
  slot bound `>= F`, hence receiving each live peer's inputs at
  `>= F` — and every validated `Input` packet merges that peer's
  full connect-status vector first (`UdpProtocol::on_input` hoists
  the merge), delivering its `{disconnected, f0}` claim for
  `handle` (every participant that has CONCLUDED the attempt holds
  `{disconnected, f0}` in an aborted world: never-reopened peers
  kept it, reopened peers restore it once the abort reaches them,
  the coordinator never left it pre-commit — but a STILL-PENDING
  reopened peer that has not heard the abort keeps gossiping a
  CONNECTED claim the legal leak may have raised past `F`, which
  folds raw; see the residual below). Input gossip now always merges;
  graceful disconnect uses a separate Goodbye body. Frames
  in `(f0, F)` confirmed under the clamp are frozen-served
  byte-identically on every peer (the sync-layer reactivation
  floor serves `(v0, Disconnected)` there), so nothing leaks —
  `(f0, v0)` is mesh-uniform here as a real precondition, not an
  assumption: directive acceptance and the serve open both
  fail-closed-defer until the slot's freeze convergence has landed
  (session-33 round-5 review Finding 1), with the N>=4
  fold-pruning relay lowering the documented residual.
  Residual (the true boundary): the cap requires at least one
  folded DISCONNECTED claim — or a folded STALE connected claim
  `<= F - 1` (a starved still-pending survivor's reopen seed, or
  a contract-honoring joiner's self-claim), which pins the min
  raw. A still-pending reopened survivor folds a CONNECTED claim
  the legal leak may have raised past `F`, and connected claims
  never clamp — so the uncapped region is: coordinator dead (or
  pruned from this fold) AND every folded live peer itself a
  still-pending reopened leak-fed survivor; only-the-joiner-left
  (everyone-else-dead) is its degenerate sub-shape, not the whole
  region. Consequence: in the coordinator-DEAD shape every
  survivor that crosses `F` holds the same leg-1 evidence and the
  eventual closes COMMIT-ARM CONSISTENTLY with each other (if any
  folded peer were starved/restored, its claim would instead
  pin/clamp everyone below `F` and all closes abort-arm) — no
  disagreeing live counterpart. The asymmetric coordinator-PRUNED
  variant (alive and folded in another survivor's fold, link-dead
  toward this one) does have a living divergence counterpart, but
  additionally requires a full disconnect-timeout link death plus
  sustained suppression of the per-poll re-ack-driven abort
  re-delivery. All variants are bounded by the chunk-N4 joiner
  contract (no self-claim past `F - 1` pre-commit; teardown on
  coordinator loss), and resolution defers to the
  joiner-endpoint-death close.
- **Committed world:** the clamp is transiently conservative — the
  bound holds at `F - 1` until the `JoinCommitted` receipt clears
  the pending (~1 RTT, the same conservative-lag class as the rest
  of the design), after which the re-seed + armed floor take over
  and the bound follows the normal rules. A committed-era re-drop
  claim `{disconnected, >= F}` arriving early is also clamped —
  conservative, and the evidence read
  (`npeer_attempt_commit_evidence`) reads the raw caches, so close
  discrimination is unaffected.
- **Mid-attempt (the dip the shield was built for):** the clamp is
  `F - 1`, not `f0`, so the spectator/replay flush keeps draining
  through `F - 1` (pinned by the spectator-flush test).

## Consuming a relay's round floor

Source: `P2PSession::remote_slot_confirmed_bound_observation_over` in `src/sessions/p2p_session/lifecycle.rs`.

Double-failure-relay fix (audit follow-up; verified-sound mode
`AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55):
for a CONNECTED relay in the N>=4 relay topology, fold its
PESSIMISTIC confirmed floor — the `min` over its own receipt/freeze
AND every source IT folds — surfacing a departed global-min origin's
low that THIS session has already pruned from its own fold, so we
hold confirmation at the mesh minimum instead of confirming +
discarding the dropped slot's real inputs above a freeze the
relaying survivor will agree to (the N>=4 discard-before-convergence
residual). The pessimistic floor is always `<= last_frame`, so this
never confirms HIGHER than the legacy fold (no safety regression).

The floor is read from the **reorder-immune round-reply cache**
(`UdpProtocol::round_floor`): `round_floor` is written ONLY by a
`FloorReply` whose `round_seq` is strictly newer than the latest
accepted, does not exceed any request actually issued, and reports
every slot — so a reordered stale, unsolicited, or incomplete reply
is rejected (the connected-relay reorder hazard a plain
`Input`-gossip floor cache could not survive). We fold
it ONLY when the round is FRESH for
this generation (`floor_round_is_fresh`); while it is not fresh the
relay contributes its (high) `last_frame` here and
`P2PSession::confirmed_frame`'s `slot_round_incomplete` HOLD caps the
slot at the current confirmed frame — never advancing on an
unconfirmed connected-relay floor. A relay that has replied but with
`Frame::NULL` for this slot (it reports no floor) folds `last_frame`
alone. This is the spec's `min(PessimisticFloor, roundFloor)` with
the post-prune `ackFresh` hold; it closes the connected-relay reorder
sub-shape (the last open player-vs-player desync) and subsumes the
S50 warm gossip-floor consume and the S49/S51 cold-cache hold.

**Fold the MIN of `last_frame` AND the round floor** (not the round
floor alone): `PessimisticFloor` in the spec already folds every
folded peer's reorder-safe `last_frame`, and a relay's round reply
can go STALE if the relay lowers its OWN view of the slot AFTER
replying but BEFORE the observer's next prune re-issues the round
(the relay does not re-reply unsolicited). `last_frame`, merged
REORDER-SAFELY by `merge_peer_connect_status` (it converges a
disconnect down and never resurrects), then carries the relay's
freshly-lowered view; the round floor adds the departed origin's low
the observer can no longer see directly. The min folds both.

**Mid-game-drop reorder facet, DISCONNECTED-relay sub-shape (S53).**
A relay reporting the slot **disconnected** folds its connect-status
`last_frame` — that term IS its authoritative queue-min freeze
(equal to the true floor for a disconnected slot), reorder-safe, so
confirmation can never outrun the freeze via a disconnected relay.

**Poll-only disconnected relay (#444).** The freeze term is only
authoritative once the relay has MINED its status. A relay that is
being polled without advancing (application pause, `AppModel::Obey`
wait pause, CPU stall) can answer a FRESH floor round with a floor
below its un-mined `status.last_frame`: the round's pessimistic
fold already includes a lower disconnected peer view the status
merge has not applied yet. Ignoring that fresh floor lets the
observer confirm past the true freeze before the relay advances
and mines down. Folding the `min` of both terms is safe in every
ordering: the round reply is generation-fresh and reorder-immune,
and it can only lower the bound (never raise it), exactly like the
connected-relay path. A stale-HIGH round reply stays ignored by
the `min` (the status freeze wins), preserving the S53 reorder
guarantee.

## Pessimistic floors

Source: `P2PSession::pessimistic_floors` in `src/sessions/p2p_session/lifecycle.rs`.

Computes this peer's per-slot **pessimistic confirmed floor** vector — the
double-failure-relay fix's pessimistic queue-min report, delivered in a
`FloorReply` when this peer is a
relay answering an observer's floor-round request (verified-sound mode
`AsyncAckSoundRoundSeq` in
`specs/tla/DoubleFailureRelay.tla`).

This is the **canonical** definition of the floor's fold; the observer's
reply cache (`UdpProtocol::round_floor`) and the consumer
(`P2PSession::remote_slot_confirmed_bound_with_topology`) both describe themselves by
deferring to `P2PSession::pessimistic_floors`, so the one fact lives in one place.

For each slot, the value is `min` over (a) this peer's own
`local_connect_status[slot].last_frame` (its own receipt/freeze) and (b)
every running, non-reserved remote endpoint that reports the slot
**DISCONNECTED** — its `peer_connect_status(slot).last_frame`, a committed
FREEZE. A remote that reports the slot **connected** (a live RECEIPT) is
NOT folded, and a `Frame::NULL` disconnected view (no info) is skipped.

**Why only disconnected views?** The residual's low is always a departed
origin's *committed freeze* — a slot the origin reports DISCONNECTED at
frame `F`. Surfacing that is the round's whole purpose: an observer that
has pruned the origin from its own fold can still hold its confirmation at
`F` (the observer consumes a relay's reply in
`P2PSession::remote_slot_confirmed_bound_with_topology`), instead of confirming + discarding
the dropped slot's real inputs above the freeze the mesh will later agree
to. A *connected* receipt, by contrast, is a live value the observer
already folds directly one-hop; folding a relay's (possibly stale, lagging,
or dropping-but-not-yet-pruned) connected receipt of a LIVE slot as a
two-hop low would circularly pin live-slot confirmation in a capped mesh.

**Deviation from the spec, and why it stays sound.** The verified
`AsyncAckSoundRoundSeq` mode's `PessimisticFloor` folds EVERY non-pruned
folded source's `cacheLast` regardless of its connected/disconnected state;
this `src/` fold is a STRICT SUBSET (disconnected sources only). It is sound
because the residual's binding safety low — a frame the observer would
wrongly confirm + discard above — is always a committed FREEZE (a
disconnected term, `>=` the mesh global-min). The omitted *connected*
`cacheLast` terms are real RECEIPTS (`>=` the sender's own receipt `>=` the
global-min), never a freeze below it, so dropping them cannot raise the
floor above any freeze the mesh will agree to. The spec keeps those
connected terms only as conservative liveness lag (the same term the
*unsound* `Tombstone` candidate over-retained); the subset removes that lag
— required here because the `src/` model, unlike the one-slot spec, has LIVE
slots whose connected receipts would otherwise circularly pin.

The endpoint-set membership mirrors `P2PSession::remote_slot_confirmed_bound_with_topology`
(skip non-running and reserved hot-join endpoints). The consumer applies
the mirror-image fallback (a reported `Frame::NULL` is read as "use
`last_frame`").

Because remote connected/no-info views are not folded, this yields
`Frame::NULL` for a slot ONLY when this peer's OWN receipt
(`local_connect_status[slot].last_frame`) is `Frame::NULL` and no remote
reports a lower freeze — i.e. this peer is itself cold for the slot. A
receiver reads that `Frame::NULL` as "fall back to `last_frame`" — see
`P2PSession::remote_slot_confirmed_bound_with_topology`, which folds `last_frame` whenever
the reported floor is `Frame::NULL`.

## Cold-start gossip hold

Source: `P2PSession::gossip_holds_confirmation_below_receipts` in `src/sessions/p2p_session/lifecycle.rs`.

Cold-start / catch-up gossip hold (the no-drop sibling of the
drop-awaiting-agreement nudge arm): `true` when the mesh-gossip fold
pins `confirmed_frame` **strictly below** the
local-receipt-only fold — i.e. every input needed to confirm further
has already been received locally, and only some running remote
endpoint's stale cached view of a slot (possibly its initial
`Frame::NULL`, never updated by any `Input` packet) holds confirmation
back.

Why this needs a dedicated liveness carrier: connect-status gossip
rides only `Input` messages. At `N >= 3`, if a peer sends its entire
initial window's inputs before hearing a third peer's first
input (transient startup loss/jitter/reorder is enough), its last
gossip leaves that slot's view at `Frame::NULL` in every receiver's
cache. Once **every** peer exhausts its rollback window
(`current - confirmed >= rollback_window`) with fully-acked send
queues, no peer ever sends another `Input` — `KeepAlive`,
`QualityReport`, and `InputAck` carry no connect status — so the stale
caches never refresh and the whole mesh deadlocks permanently at
`confirmed == NULL` on a perfectly healed network, every session
`Running`. (Found by the deterministic simulation fleet; the 0.9.0
nudge closed exactly this gossip-mute mechanism, but only while a
local drop awaited mesh agreement.)

While this condition holds, each input-idle endpoint re-sends one
status-bearing duplicate input per keepalive interval (the existing
nudge wire shape — receivers treat it as a stale retransmission), so
every peer's contribution to the others' folds catches up to its real
receipts and the fold releases.

The condition deliberately requires BOTH legs of the deadlock
signature:

1. **The rollback window is exhausted**
   (`current - confirmed >= rollback_window`): a healthy `N >= 3` mesh
   *permanently* paces `confirmed` roughly one gossip delivery behind
   the local receipts (GGPO `PollNPlayers` parity — see
   `confirmed_frame`), so "gossip binds" alone
   is the ordinary steady state, not a stall; while the window has
   room, real input traffic flows and carries gossip organically.
   Only a session that can no longer advance has lost its carrier. A session that stops at the first
   limit misses inputs, which the sender's retransmission brings, so it needs no nudge.
2. **Gossip, not receipts, is what binds**
   (`confirmed < receipt_fold`): when confirmation is receipt-bound (a
   peer's inputs are genuinely missing locally) no nudge fires —
   pending-output retransmission owns that recovery path.

At `N == 2` the fold never binds below the receipt (the peer's
gossiped self-claim always covers the inputs it sent), so this arm is
inert there. In lockstep (`max_prediction == 0`) leg 1 is satisfied
whenever confirmation stalls at all, which is exactly the intended
carrier semantics there.

## Reactivation shield

Source: `P2PSession::update_player_disconnects` in `src/sessions/p2p_session/lifecycle.rs`.

N-peer reactivation shield — REOPENED attempts only (session-33
round-5 review Finding 1). While this survivor holds the
REOPENED attempt for `handle`, the attempt owns the slot's
status: the paused coordinator (and any not-yet-reopened
survivor) keeps gossiping the slot's pre-attempt `disconnected`
state until the attempt concludes, and folding that stale
gossip here would re-apply the drop and re-freeze the
just-reopened LIVE slot, wedging the attempt.

Both windows, both worlds:

- PRE-reopen (NOT skipped): the slot is still frozen +
  disconnected, and the freeze-frame convergence re-adjust IS
  the correctness mechanism — survivors freeze a dying peer's
  slot at different frames, and the global-min mine-down +
  frozen-value re-roll + gap re-simulation are what make the
  mesh's `(f0, v0)` uniform. Skipping it here (the pre-round-5
  filter) deferred the re-adjust while the slot's
  confirmed-fold exclusion stood, letting this survivor confirm
  the un-converged gap with receipts no other peer serves
  (silent confirmed divergence in committed worlds) and arming
  the deferred mine-down against already-confirmed history (the
  `WrongSavedFrame` wedge in aborted ones). The acceptance-time
  convergence gate (`handle_reactivate_directive`) makes a
  pending-held re-adjust unreachable on a full mesh; if one
  lands anyway (the documented N>=4 fold-pruning relay class —
  a lowering relayed through a peer this session cannot fold),
  the dedicated reserved-slot arm of `update_player_disconnects` applies the
  convergence WITHOUT the generic endpoint teardown and refreshes the pending's
  captured pre-freeze snapshot, so a later abort restores the
  CONVERGED freeze (`converge_reserved_slot_freeze`).
- REOPENED (skipped): in a committed world the commit re-seeds
  `{connected, F - 1}` mesh-wide and the freeze era is over; in
  an aborted world the restore re-asserts the (refreshed)
  captured freeze and the next pending-free call of this fold
  re-derives any convergence the reopened window deferred —
  recompute-per-call, nothing latched. Residual (documented): a
  lowering that first arrives DURING the reopened window
  requires the same N>=4 relay double-failure (acceptance was
  convergence-gated and full-mesh claims are monotone-down),
  and its post-restore re-adjust then targets confirmed history
  — the same outcome the relay residual produces through the
  generic disconnect path with no attempt involved. If the target is
  out of reach, the session fails closed ([Rollback reach](#rollback-reach)).

## Accepting a floor reply

Source: `UdpProtocol::on_floor_reply` in `src/network/protocol/mod.rs`.

On receiving a `FloorReply`, accept it ONLY when all three guards pass;
any failure DROPS the reply, leaving every floor-round field untouched
(the conservative `slot_round_incomplete` hold then keeps capping the
slot — never advancing on an unvalidated relay floor):

1. **Reorder/duplicate.** Its echoed `round_seq` must be STRICTLY NEWER
   than the latest accepted (`floor_reply_seq`). An older/equal
   seq is a reordered stale (or duplicate) reply — dropping it is what
   makes `round_floor` reorder-immune (a plain `Input`-gossip
   floor cache could not survive a reordered stale-HIGH packet).
2. **Solicitation.** Its `round_seq` must not be serial-newer than the
   latest request this endpoint actually issued
   (`floor_request_seq`). A reply
   echoing a never-issued seq is forged or corrupt; accepting it would
   advance `floor_reply_seq` past every legitimate future reply (a
   permanent round stall) and spuriously flip
   `floor_round_is_fresh` — handing peer-controlled state into the
   floor cache (mirrors the request-tracking gate in
   `on_sync_reply`).
3. **Completeness.** Its `floors` must cover EVERY slot
   (`len >= num_players`). Accepting a reply RELEASES the
   `slot_round_incomplete` hold for this relay, so a short vector would
   leave the omitted slots reading a stale prior round while the hold is
   down — re-opening the connected-relay over-confirmation the round
   exists to prevent. The honest relay always reports every slot
   (`P2PSession::pessimistic_floors` is `num_players` long), so this
   rejects only malformed replies.

An accepted reply OVERWRITES the reply cache with the relay's reported
floors (the spec's `roundFloor' = AckReportFloor`) — every slot, since the
length is checked first, so no slot survives from a prior round — and
advances `floor_reply_seq`. If its seq exceeds the prune threshold
(`floor_prune_seq`) it also latches the round POST-PRUNE fresh
(`floor_round_is_fresh`) until the next prune. Excess entries beyond
`num_players` are ignored; a reported `Frame::NULL` slot makes the session
fold fall back to `last_frame`.
