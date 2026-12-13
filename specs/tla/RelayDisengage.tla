---------------------------- MODULE RelayDisengage ----------------------------
(***************************************************************************)
(* Certificate-aware model of the double-failure relay gate (#995).        *)
(*                                                                         *)
(* QUESTION. After a first drop D1 is final, may a survivor stop running   *)
(* the double-failure floor round (`relay_topology_visiting_fold_endpoints`*)
(* stops counting D1's pruned endpoint), so that a later double failure    *)
(* (origin ORIGIN and target TARGET) still cannot make two survivors       *)
(* confirm different inputs for TARGET?                                    *)
(*                                                                         *)
(* WHY A NEW MODEL. `DoubleFailureRelay.tla` freezes the dropped slot      *)
(* locally at a queue-min, with no certificate. Since #1010 a running      *)
(* `ContinueWithout` session freezes a remote slot only by applying a      *)
(* quorum-certified coordinated-drop commit, and uncertified disconnect    *)
(* gossip halts it. This module models that regime.                        *)
(*                                                                         *)
(* WHAT IS MODELED (production names in brackets).                         *)
(*  - One contested slot, TARGET's. TARGET crashed before the model starts:*)
(*    each survivor's receipt `recv` is final (adversarial at Init) and    *)
(*    every cached view starts at the sender's true receipt (warm gossip; a*)
(*    real cache is never above it, so this is the permissive choice).     *)
(*  - ORIGIN crashes at any time (`Crash`). Any survivor in PRUNABLE can be*)
(*    timed out by any other at any time, crashed or merely partitioned    *)
(*    (`Timeout`). A timeout prunes the endpoint, resets floor freshness   *)
(*    [`reset_floor_round_on_prune`], and starts or queues a coordinated   *)
(*    drop, or fails closed when local plus running remotes are not a      *)
(*    strict majority of the epoch [`automatic_drop_survivor_quorum_met`]. *)
(*  - Coordinated drops of TARGET and of every PRUNABLE survivor, one      *)
(*    active per survivor [`coordinated_drop.active` / `queued` /          *)
(*    `deferred_prepares`]. An active attempt caps confirmation at `held`  *)
(*    [`held_at` in `confirmed_frame`]. `Certify` needs a strict majority  *)
(*    of the operation's pre-removal epoch [`removal_certificate_quorum`]  *)
(*    with Ready votes (cut >= held), and TARGET's cut is the quorum's     *)
(*    maximum receipt. `Apply` freezes at the cut, records the fence       *)
(*    [`committed`] and prunes the endpoint, or fails closed when the cut  *)
(*    is below `held` [`coordinated_drop_apply_commit`]. A certificate a   *)
(*    survivor cannot apply, including its own removal, fails it closed    *)
(*    [`coordinated_drop_unseen_commit_corroborated`].                     *)
(*  - Gossip with the production merge [`merge_peer_connect_status`], and  *)
(*    the #1010 rule: a running survivor whose fold reports TARGET         *)
(*    disconnected while no coordinated state covers the slot halts, then  *)
(*    gossips its own uncertified queue-min [`update_player_disconnects`,  *)
(*    `DisconnectEventPolicy::Emit` -> `Halt`]. Halted survivors keep      *)
(*    gossiping and answering floor requests.                              *)
(*  - The confirmation fold [`remote_slot_confirmed_bound_observation_     *)
(*    over`], including TARGET's own endpoint while it runs, the floor     *)
(*    round [`pessimistic_floors`, `round_floor`, `floor_round_is_fresh`,  *)
(*    `slot_round_incomplete`], and the gate under test (GATE).            *)
(*  - The first drop D1 is abstract: it is committed and mesh-agreed at    *)
(*    every survivor from Init and its endpoint is pruned everywhere, so   *)
(*    the gate starts disengaged (the state #995 is about). A removed      *)
(*    survivor's slot is mesh-agreed once s and every peer s folds have    *)
(*    committed its removal, read from their true state, so the gate       *)
(*    disengages as early as the production rule could. (A survivor where  *)
(*    D1 is still settling counts D1's endpoint, which keeps its gate on:  *)
(*    by GateOnlyLowersTarget that only removes behaviors.) The floor      *)
(*    round is kept only as its minimum (see FloorRound).                  *)
(*                                                                         *)
(* GATE (the relay-topology predicate):                                    *)
(*  - "AlwaysOn":   the round is always consumed (DoubleFailureRelay's     *)
(*                  verified `AsyncAckSoundRoundSeq`).                     *)
(*  - "Production": main today: a pruned endpoint and >= 2 running remotes.*)
(*                  D1 stays pruned, so after any drop this is "running    *)
(*                  remotes >= 2" for the rest of the session (#995).      *)
(*  - "Disengage":  the #995 rule. A pruned endpoint stops counting once   *)
(*                  its slot is committed and mesh-agreed, unless a running*)
(*                  relay reports TARGET disconnected at a frame not yet   *)
(*                  mesh-agreed here. Keeps the >= 2 conjunct.             *)
(*  - "MeshAgreedOnly": the requested mutation (mesh agreement alone). In  *)
(*                  this regime a slot is locally disconnected only by a   *)
(*                  commit, so it drops only the propagation clause.       *)
(*  - "Off":        the round is never consumed and never holds.           *)
(*                                                                         *)
(* RESULT AND ITS ARGUMENT. Every gate only lowers a survivor's target     *)
(* below the one-hop bound "Off" uses (a round floor is folded with `min`, *)
(* the hold caps at the current confirmed frame; GateOnlyLowersTarget      *)
(* checks it in every state), no other action reads the gate, and          *)
(* `AdvanceConfirm` may stop anywhere up to the target. So every gated     *)
(* behavior is also a behavior of "Off", and "Off" passing covers every    *)
(* gate, the mutation included. "Off" passes because:                      *)
(*  1. TARGET's cut is the maximum receipt of a strict-majority quorum Q.  *)
(*  2. A running survivor's local-plus-running set stays a strict majority *)
(*     of its epoch (each timeout re-checks it, or the survivor halts), so *)
(*     it meets Q, and its fold therefore always holds some q in Q (or is  *)
(*     in Q), whose cached view is at most recv[q] <= cut. A prune also    *)
(*     starts a drop that caps the pruner at `held` until it commits.      *)
(*  3. So nobody confirms TARGET's real input above the cut, and every     *)
(*     running freeze is the cut.                                          *)
(* The floor round guarded against a freeze BELOW a pruned observer's      *)
(* confirmation, made by a local queue-min. A certificate freezes at the   *)
(* quorum's maximum, so that hazard does not exist in this regime.         *)
(* MUTATION "UncertifiedFreeze" restores the pre-#1010 adoption: a         *)
(* survivor outside the quorum freezes at its own queue-min and keeps      *)
(* running. Its freeze can sit below the cut the others confirm, and the   *)
(* model diverges whatever the gate.                                       *)
(*                                                                         *)
(* BOUNDS. With four members after D1 (three survivors) every TARGET       *)
(* quorum holds every survivor; a survivor outside the quorum needs five.  *)
(*                                                                         *)
(* SCOPE (each item is a behavior this model does NOT include).            *)
(*  - TARGET inputs arriving after an operation starts (a live target, or  *)
(*    delayed packets): a quorum member's receipt can then pass the cut    *)
(*    before it commits. That window does not depend on the floor round.   *)
(*  - Uncertified freezes that keep running, outside MUTATION              *)
(*    "UncertifiedFreeze": the hot-join residuals (`Suppress` lowering an  *)
(*    unfenced freeze, `converge_reserved_slot_freeze`). DoubleFailureRelay*)
(*    checks the disengage gate in that regime.                            *)
(*  - A TARGET attempt that aborts and restarts in a newer epoch: TARGET's *)
(*    certificate applies only to a matching active attempt (a survivor    *)
(*    removal's certificate may abort the active attempt, which re-queues).*)
(*  - Every other slot's inputs (other slots only bound confirmation       *)
(*    further).                                                            *)
(***************************************************************************)
EXTENDS Integers, FiniteSets, TLC

CONSTANTS
    SURVIVORS,   \* survivors of D1 (model values); the epoch is SURVIVORS \cup {TARGET}
    PRUNABLE,    \* survivors whose endpoints may time out at the others
    ORIGIN,      \* the survivor that crashes in the double failure
    TARGET,      \* the contested slot's owner (model value, not a survivor)
    NOATT,       \* "no active attempt" (model value)
    MAX_FRAME,   \* highest frame
    RECEIPTS,    \* allowed final receipts of TARGET at each survivor
    GATE,        \* the relay-topology predicate under test (see the header)
    MUTATION     \* "None", or "UncertifiedFreeze" (see UncertifiedHalt)

ASSUME ORIGIN \in PRUNABLE /\ PRUNABLE \subseteq SURVIVORS
ASSUME TARGET \notin SURVIVORS
ASSUME NOATT \notin SURVIVORS \cup {TARGET}
ASSUME Cardinality(SURVIVORS) >= 3
ASSUME MAX_FRAME \in Nat /\ MAX_FRAME >= 1
ASSUME RECEIPTS \subseteq 0..MAX_FRAME /\ RECEIPTS # {}
ASSUME GATE \in {"AlwaysOn", "Production", "Disengage", "MeshAgreedOnly", "Off"}
ASSUME MUTATION \in {"None", "UncertifiedFreeze"}

NULL == -1
Frames == 0..MAX_FRAME
FrameOrNull == Frames \union {NULL}
Targets == PRUNABLE \union {TARGET}
Members == SURVIVORS \union {TARGET}
Status == [disc: BOOLEAN, last: Frames]
Cert == [set: BOOLEAN, ep: SUBSET Members, cut: FrameOrNull]

\* Variables a mode never reads stay pinned at Init, so they add no states there.
RoundModes == GATE # "Off"
DisengageModes == GATE \in {"Disengage", "MeshAgreedOnly"}

MinOf(S) == CHOOSE x \in S : \A y \in S : x <= y
MaxOf(S) == CHOOSE x \in S : \A y \in S : x >= y
Min2(x, y) == IF x <= y THEN x ELSE y

VARIABLES
    up,          \* [SURVIVORS -> BOOLEAN]: process alive (only ORIGIN crashes)
    halted,      \* [SURVIVORS -> BOOLEAN]: failed closed (permanent)
    recv,        \* [SURVIVORS -> Frames]: final receipt of TARGET's inputs
    xFrozen,     \* [SURVIVORS -> FrameOrNull]: TARGET's local freeze (NULL = connected)
    conf,        \* [SURVIVORS -> FrameOrNull]: exposed confirmed frame
    rec,         \* [SURVIVORS -> [Frames -> FrameOrNull]]: source frame recorded for TARGET
    prunedX,     \* [SURVIVORS -> BOOLEAN]: TARGET's endpoint is no longer running here
    pruned,      \* [SURVIVORS -> SUBSET PRUNABLE]: survivor endpoints no longer running here
    cache,       \* [SURVIVORS -> [SURVIVORS -> Status]]: cache[s][o] = s's view of o's TARGET status
    att,         \* [SURVIVORS -> Targets \cup {NOATT}]: the active coordinated drop
    held,        \* [SURVIVORS -> FrameOrNull]: confirmation cap of the active attempt
    attEp,       \* [SURVIVORS -> SUBSET Members]: the active attempt's epoch
    queued,      \* [SURVIVORS -> SUBSET Targets]: queued intents and deferred prepares
    done,        \* [SURVIVORS -> SUBSET Targets]: committed fences
    cert,        \* [Targets -> Cert]: the certificate, once a quorum is Ready
    rf,          \* [SURVIVORS -> FrameOrNull]: s's floor round for TARGET, folded into every
                 \*   endpoint term; NULL = no round completed since s's last prune (see FloorRound)
    offConfirm   \* [SURVIVORS -> BOOLEAN]: ghost, s confirmed while its gate was off

vars == <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
          attEp, queued, done, cert, rf, offConfirm>>

\* Every variable but the witness ghost, which nothing reads. A passing config
\* uses it as its VIEW, so the ghost does not multiply the states.
SafetyView == <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
                attEp, queued, done, cert, rf>>

\* Safety-only symmetry: ORIGIN is distinguished; the other prunable survivors are
\* interchangeable, and so are the survivors that never time out.
SurvivorSymmetry == Permutations(PRUNABLE \ {ORIGIN}) \union Permutations(SURVIVORS \ PRUNABLE)

-----------------------------------------------------------------------------
(* Derived state.                                                           *)

Running(s) == up[s] /\ ~halted[s]
\* The survivor endpoints s folds [`fold_endpoints`]; TARGET's endpoint is separate.
FoldPeers(s) == SURVIVORS \ ({s} \union pruned[s])
XRunning(s) == ~prunedX[s]
Ep(s) == Members \ done[s]
LocalDisc(s) == xFrozen[s] # NULL
LocalLast(s) == IF LocalDisc(s) THEN xFrozen[s] ELSE recv[s]
OwnStatus(o) == [disc |-> LocalDisc(o), last |-> LocalLast(o)]

\* TARGET mesh-agreed at s: locally disconnected and no running endpoint reports it
\* connected (TARGET's own endpoint reports itself connected while it runs).
XMeshAgreed(s) ==
    /\ LocalDisc(s)
    /\ ~XRunning(s)
    /\ \A o \in FoldPeers(s) : cache[s][o].disc

RunningRemotes(s) == Cardinality(FoldPeers(s)) + (IF XRunning(s) THEN 1 ELSE 0)

\* #995 clause 2: no running relay reports a slot disconnected at a frame not yet
\* mesh-agreed here, read from s's caches as production must read it.
NoPropagatingFreeze(s) == \A o \in FoldPeers(s) : cache[s][o].disc => XMeshAgreed(s)

\* A removed survivor's slot, mesh-agreed at s: s committed o's removal and so did
\* every survivor s still folds (a running session disconnects a remote slot only
\* by a commit). Read from their true state, the earliest any report could say so,
\* so the gate disengages as early as the production rule could.
SurvivorSlotAgreed(s, o) == o \in done[s] /\ \A p \in FoldPeers(s) : o \in done[p]

\* `observer_pruned_a_peer` under each rule. D1's endpoint is pruned at every
\* survivor, and D1 is committed and mesh-agreed everywhere from Init.
ObserverPrunedAPeer(s) ==
    CASE GATE = "Disengage" ->
            \/ \E o \in pruned[s] : ~(o \in done[s] /\ SurvivorSlotAgreed(s, o))
            \/ prunedX[s] /\ ~(TARGET \in done[s] /\ XMeshAgreed(s))
            \/ ~NoPropagatingFreeze(s)
      [] GATE = "MeshAgreedOnly" ->
            \/ \E o \in pruned[s] : ~SurvivorSlotAgreed(s, o)
            \/ prunedX[s] /\ ~XMeshAgreed(s)
      [] OTHER -> TRUE

GateOn(s) ==
    CASE GATE = "Off" -> FALSE
      [] GATE = "AlwaysOn" -> TRUE
      [] OTHER -> ObserverPrunedAPeer(s) /\ RunningRemotes(s) >= 2

\* A relay's reply [`pessimistic_floors`]: its own status and every running
\* endpoint it folds that reports TARGET disconnected.
PessFloor(r) ==
    MinOf({LocalLast(r)} \union {cache[r][o].last : o \in {p \in FoldPeers(r) : cache[r][p].disc}})

\* One endpoint's term in the fold. A fresh, non-null round floor lowers it.
Folded(s, o) ==
    IF GateOn(s) /\ rf[s] # NULL
    THEN Min2(cache[s][o].last, rf[s])
    ELSE cache[s][o].last

\* [`remote_slot_confirmed_bound`]. TARGET's endpoint contributes its self-claim,
\* which is at least every receipt of its inputs. MAX_FRAME = slot excluded.
Bound(s) ==
    LET terms == {Folded(s, o) : o \in FoldPeers(s)} \union (IF XRunning(s) THEN {MAX_FRAME} ELSE {})
        anyConn == (\E o \in FoldPeers(s) : ~cache[s][o].disc) \/ XRunning(s)
    IN IF ~LocalDisc(s)
       THEN IF terms = {} THEN LocalLast(s) ELSE Min2(LocalLast(s), MinOf(terms))
       ELSE IF anyConn THEN MinOf(terms) ELSE MAX_FRAME

\* TARGET's own endpoint answered the post-D1 round, but TARGET is dead, so the
\* first prune at s leaves it unfresh for good.
XFresh(s) == pruned[s] = {} /\ ~prunedX[s]

\* [`slot_round_incomplete`]: an endpoint reports TARGET connected without a fresh reply.
Hold(s) ==
    /\ GateOn(s)
    /\ \/ \E o \in FoldPeers(s) : ~cache[s][o].disc /\ rf[s] = NULL
       \/ XRunning(s) /\ ~XFresh(s)

ConfTarget(s) ==
    LET b == IF Hold(s) THEN Min2(Bound(s), conf[s]) ELSE Bound(s)
    IN IF att[s] # NOATT THEN Min2(b, held[s]) ELSE b

\* The target with the gate off: the one-hop fold, no round floor, no hold.
OffBound(s) ==
    LET terms == {cache[s][o].last : o \in FoldPeers(s)} \union (IF XRunning(s) THEN {MAX_FRAME} ELSE {})
        anyConn == (\E o \in FoldPeers(s) : ~cache[s][o].disc) \/ XRunning(s)
    IN IF ~LocalDisc(s)
       THEN IF terms = {} THEN LocalLast(s) ELSE Min2(LocalLast(s), MinOf(terms))
       ELSE IF anyConn THEN MinOf(terms) ELSE MAX_FRAME

OffTarget(s) == IF att[s] # NOATT THEN Min2(OffBound(s), held[s]) ELSE OffBound(s)

RecordValue(s, g) == IF LocalDisc(s) /\ g > xFrozen[s] THEN xFrozen[s] ELSE g

\* #1010: the fold reports TARGET disconnected but no coordinated state covers it.
UncertifiedPending(s) ==
    /\ ~LocalDisc(s)
    /\ att[s] # TARGET
    /\ TARGET \notin queued[s]
    /\ TARGET \notin done[s]
    /\ \E o \in FoldPeers(s) : cache[s][o].disc

QueueMin(s) == MinOf({recv[s]} \union {cache[s][o].last : o \in FoldPeers(s)})

\* [`automatic_drop_survivor_quorum_met`]: local plus running remotes, target excluded.
QuorumOK(s, t) ==
    LET reach == ({s} \union (FoldPeers(s) \ {t})
                  \union (IF t # TARGET /\ XRunning(s) THEN {TARGET} ELSE {})) \cap Ep(s)
    IN 2 * Cardinality(reach) > Cardinality(Ep(s))

\* A prune resets every endpoint's freshness at s [`reset_floor_freshness`].
ResetFresh(s) ==
    /\ rf' = IF RoundModes THEN [rf EXCEPT ![s] = NULL] ELSE rf

-----------------------------------------------------------------------------
TypeOK ==
    /\ up \in [SURVIVORS -> BOOLEAN]
    /\ halted \in [SURVIVORS -> BOOLEAN]
    /\ recv \in [SURVIVORS -> Frames]
    /\ xFrozen \in [SURVIVORS -> FrameOrNull]
    /\ conf \in [SURVIVORS -> FrameOrNull]
    /\ rec \in [SURVIVORS -> [Frames -> FrameOrNull]]
    /\ prunedX \in [SURVIVORS -> BOOLEAN]
    /\ pruned \in [SURVIVORS -> SUBSET PRUNABLE]
    /\ cache \in [SURVIVORS -> [SURVIVORS -> Status]]
    /\ att \in [SURVIVORS -> Targets \union {NOATT}]
    /\ held \in [SURVIVORS -> FrameOrNull]
    /\ attEp \in [SURVIVORS -> SUBSET Members]
    /\ queued \in [SURVIVORS -> SUBSET Targets]
    /\ done \in [SURVIVORS -> SUBSET Targets]
    /\ cert \in [Targets -> Cert]
    /\ rf \in [SURVIVORS -> FrameOrNull]
    /\ offConfirm \in [SURVIVORS -> BOOLEAN]

\* After D1: every survivor completed a post-D1 round and confirmed frame 0
\* (every receipt covers it, so no later cut can differ there), and every cache
\* holds the sender's final receipt.
Init ==
    /\ up = [s \in SURVIVORS |-> TRUE]
    /\ halted = [s \in SURVIVORS |-> FALSE]
    /\ recv \in [SURVIVORS -> RECEIPTS]
    /\ xFrozen = [s \in SURVIVORS |-> NULL]
    /\ conf = [s \in SURVIVORS |-> 0]
    /\ rec = [s \in SURVIVORS |-> [g \in Frames |-> IF g = 0 THEN 0 ELSE NULL]]
    /\ prunedX = [s \in SURVIVORS |-> FALSE]
    /\ pruned = [s \in SURVIVORS |-> {}]
    /\ cache = [s \in SURVIVORS |-> [o \in SURVIVORS |-> [disc |-> FALSE, last |-> recv[o]]]]
    /\ att = [s \in SURVIVORS |-> NOATT]
    /\ held = [s \in SURVIVORS |-> NULL]
    /\ attEp = [s \in SURVIVORS |-> Members]
    /\ queued = [s \in SURVIVORS |-> {}]
    /\ done = [s \in SURVIVORS |-> {}]
    /\ cert = [t \in Targets |-> [set |-> FALSE, ep |-> {}, cut |-> NULL]]
    /\ rf = [s \in SURVIVORS |-> MinOf({recv[o] : o \in SURVIVORS \ {s}})]
    /\ offConfirm = [s \in SURVIVORS |-> FALSE]

-----------------------------------------------------------------------------
(* Actions.                                                                 *)

Crash ==
    /\ up[ORIGIN]
    /\ up' = [up EXCEPT ![ORIGIN] = FALSE]
    /\ UNCHANGED <<halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
                   attEp, queued, done, cert, rf, offConfirm>>

\* o's status reaches s [`merge_peer_connect_status`]. A crashed sender sends
\* nothing; a halted one still polls; a pruned endpoint's packets are dropped.
Gossip(o, s) ==
    /\ o # s
    /\ up[o] /\ up[s]
    /\ o \in FoldPeers(s)
    /\ LET c == cache[s][o]
           n == OwnStatus(o)
           new == IF n.disc /\ ~c.disc THEN n
                  ELSE IF n.disc /\ c.disc THEN [disc |-> TRUE, last |-> Min2(c.last, n.last)]
                  ELSE IF ~n.disc /\ ~c.disc
                       THEN [disc |-> FALSE, last |-> IF c.last >= n.last THEN c.last ELSE n.last]
                  ELSE c
       IN /\ new # c
          /\ cache' = [cache EXCEPT ![s][o] = new]
    /\ UNCHANGED <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, att, held,
                   attEp, queued, done, cert, rf, offConfirm>>

\* s completes a floor round: every endpoint it folds has answered since s's last
\* prune [`floor_round_is_fresh`]. A dead endpoint never answers, so a round
\* waits for every crashed peer to be pruned. A halted relay still answers.
\* ABSTRACTION: the fold takes the minimum over every term, so the replies matter
\* only through their minimum, which is all `rf` keeps; and the replies are
\* taken at one instant. Both only remove behaviors, and GateOnlyLowersTarget
\* (with the "Off" config) covers every behavior the round could add or remove.
FloorRound(s) ==
    /\ RoundModes
    /\ Running(s)
    /\ GateOn(s)
    /\ \A o \in FoldPeers(s) : up[o]
    /\ LET f == MinOf({PessFloor(o) : o \in FoldPeers(s)} \union {MAX_FRAME})
       IN /\ rf[s] # f
          /\ rf' = [rf EXCEPT ![s] = f]
    /\ UNCHANGED <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
                   attEp, queued, done, cert, offConfirm>>

\* Start an operation for t, or queue it behind the active one.
StartOrQueue(s, t) ==
    IF att[s] = NOATT
    THEN /\ att' = [att EXCEPT ![s] = t]
         /\ held' = [held EXCEPT ![s] = conf[s]]
         /\ attEp' = [attEp EXCEPT ![s] = Ep(s)]
         /\ UNCHANGED queued
    ELSE /\ queued' = [queued EXCEPT ![s] = @ \union {t}]
         /\ UNCHANGED <<att, held, attEp>>

Covers(s, t) == att[s] = t \/ t \in queued[s]
IsPruned(s, t) == IF t = TARGET THEN prunedX[s] ELSE t \in pruned[s]

\* t's endpoint times out at s: TARGET (crashed), ORIGIN after its crash, or a
\* PRUNABLE survivor behind a partition.
Timeout(s, t) ==
    /\ Running(s)
    /\ t # s
    /\ ~IsPruned(s, t)
    /\ t \notin done[s]
    /\ IF t = TARGET
       THEN /\ prunedX' = [prunedX EXCEPT ![s] = TRUE]
            /\ UNCHANGED pruned
       ELSE /\ pruned' = [pruned EXCEPT ![s] = @ \union {t}]
            /\ UNCHANGED prunedX
    /\ ResetFresh(s)
    /\ IF ~QuorumOK(s, t)
       THEN /\ halted' = [halted EXCEPT ![s] = TRUE]
            /\ UNCHANGED <<att, held, attEp, queued>>
       ELSE /\ UNCHANGED halted
            /\ IF Covers(s, t) THEN UNCHANGED <<att, held, attEp, queued>>
               ELSE StartOrQueue(s, t)
    /\ UNCHANGED <<up, recv, xFrozen, conf, rec, cache, done, cert, offConfirm>>

\* s admits a prepare for t from an operation in its own epoch (a prepare with
\* another participant set is discarded). A target does not admit its own removal.
Admit(s, t) ==
    /\ Running(s)
    /\ t # s
    /\ t \notin done[s]
    /\ ~Covers(s, t)
    /\ \E p \in SURVIVORS : att[p] = t /\ attEp[p] = Ep(s)
    /\ StartOrQueue(s, t)
    /\ UNCHANGED <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, done,
                   cert, rf, offConfirm>>

\* A strict majority of the operation's pre-removal epoch is Ready. A Ready vote
\* is durable, so a quorum member may have crashed or halted since.
Certify(t) ==
    /\ ~cert[t].set
    /\ \E E \in {attEp[p] : p \in {q \in SURVIVORS : att[q] = t}} :
       \E Q \in SUBSET {p \in SURVIVORS : att[p] = t /\ attEp[p] = E} :
          /\ 2 * Cardinality(Q) > Cardinality(E)
          /\ LET cut == IF t = TARGET THEN MaxOf({recv[q] : q \in Q}) ELSE NULL
             IN /\ t = TARGET => \A q \in Q : held[q] <= cut
                /\ cert' = [cert EXCEPT ![t] = [set |-> TRUE, ep |-> E, cut |-> cut]]
    /\ UNCHANGED <<up, halted, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
                   attEp, queued, done, rf, offConfirm>>

\* s can apply t's certificate: its active attempt, or a survivor removal whose
\* prepare was deferred behind the active attempt in the same epoch (the newer
\* authority epoch makes the active attempt terminal; its intent is re-queued).
CanApply(s, t) ==
    /\ cert[t].set
    /\ \/ att[s] = t /\ attEp[s] = cert[t].ep
       \/ t # TARGET /\ t \in queued[s] /\ cert[t].ep = Ep(s)

\* s applies t's certificate. A TARGET cut below `held` would rewrite exposed
\* history, so s fails closed instead. Applying disconnects t's endpoint, which
\* is a prune for the floor round. The next queued operation then starts in the
\* new epoch with `held` at the current confirmed frame.
Apply(s, t) ==
    /\ Running(s)
    /\ CanApply(s, t)
    /\ IF t = TARGET /\ held[s] > cert[t].cut
       THEN /\ halted' = [halted EXCEPT ![s] = TRUE]
            /\ UNCHANGED <<xFrozen, prunedX, pruned, att, held, attEp, queued, done, rf>>
       ELSE LET newDone == done[s] \union {t}
                rest == (queued[s] \ {t}) \union (IF att[s] \in {NOATT, t} THEN {} ELSE {att[s]})
            IN /\ UNCHANGED halted
               /\ done' = [done EXCEPT ![s] = newDone]
               /\ xFrozen' = IF t = TARGET THEN [xFrozen EXCEPT ![s] = cert[t].cut] ELSE xFrozen
               /\ prunedX' = IF t = TARGET THEN [prunedX EXCEPT ![s] = TRUE] ELSE prunedX
               /\ pruned' = IF t = TARGET THEN pruned ELSE [pruned EXCEPT ![s] = @ \union {t}]
               /\ IF ~IsPruned(s, t) THEN ResetFresh(s) ELSE UNCHANGED rf
               /\ IF rest = {}
                  THEN /\ att' = [att EXCEPT ![s] = NOATT]
                       /\ held' = [held EXCEPT ![s] = NULL]
                       /\ UNCHANGED attEp
                  ELSE \E u \in rest :
                       /\ att' = [att EXCEPT ![s] = u]
                       /\ held' = [held EXCEPT ![s] = conf[s]]
                       /\ attEp' = [attEp EXCEPT ![s] = Members \ newDone]
               /\ queued' = [queued EXCEPT ![s] = rest \ {att'[s]}]
    /\ UNCHANGED <<up, recv, conf, rec, cache, cert, offConfirm>>

\* A certificate s cannot apply (no matching attempt, or its own removal) fails it closed.
UnseenCommit(s, t) ==
    /\ Running(s)
    /\ cert[t].set
    /\ t \notin done[s]
    /\ ~CanApply(s, t)
    /\ halted' = [halted EXCEPT ![s] = TRUE]
    /\ UNCHANGED <<up, recv, xFrozen, conf, rec, prunedX, pruned, cache, att, held,
                   attEp, queued, done, cert, rf, offConfirm>>

\* #1010: uncertified disconnect gossip halts s. s's own status then reports its
\* uncertified queue-min, which it keeps gossiping.
\* MUTATION "UncertifiedFreeze" restores the pre-#1010 adoption (still reachable
\* through the hot-join residuals): s freezes TARGET at its queue-min, which
\* disconnects TARGET's endpoint (a prune), and keeps running.
UncertifiedHalt(s) ==
    /\ Running(s)
    /\ UncertifiedPending(s)
    /\ xFrozen' = [xFrozen EXCEPT ![s] = QueueMin(s)]
    /\ IF MUTATION = "UncertifiedFreeze"
       THEN /\ UNCHANGED halted
            /\ prunedX' = [prunedX EXCEPT ![s] = TRUE]
            /\ IF ~prunedX[s] THEN ResetFresh(s) ELSE UNCHANGED rf
       ELSE /\ halted' = [halted EXCEPT ![s] = TRUE]
            /\ UNCHANGED <<prunedX, rf>>
    /\ UNCHANGED <<up, recv, conf, rec, pruned, cache, att, held, attEp, queued,
                   done, cert, offConfirm>>

\* MUTATION "UncertifiedFreeze" only: an uncommitted freeze converges down to a
\* lower reported freeze (`DisconnectEventPolicy::Suppress`).
UncertifiedLower(s) ==
    /\ MUTATION = "UncertifiedFreeze"
    /\ Running(s)
    /\ LocalDisc(s)
    /\ TARGET \notin done[s]
    /\ \E o \in FoldPeers(s) :
          /\ cache[s][o].disc
          /\ cache[s][o].last < xFrozen[s]
          /\ xFrozen' = [xFrozen EXCEPT ![s] = cache[s][o].last]
    /\ UNCHANGED <<up, halted, recv, conf, rec, prunedX, pruned, cache, att, held, attEp,
                   queued, done, cert, rf, offConfirm>>

\* Confirmation advances to any frame up to the target. Production applies
\* `update_player_disconnects` before it folds, so a pending #1010 halt runs first.
AdvanceConfirm(s) ==
    /\ Running(s)
    /\ ~UncertifiedPending(s)
    /\ LET t == ConfTarget(s)
       IN \E n \in Frames :
            /\ n > conf[s]
            /\ n <= t
            /\ conf' = [conf EXCEPT ![s] = n]
            /\ rec' = [rec EXCEPT ![s] = [g \in Frames |->
                         IF g > conf[s] /\ g <= n THEN RecordValue(s, g) ELSE rec[s][g]]]
    /\ offConfirm' = IF DisengageModes /\ ~GateOn(s)
                     THEN [offConfirm EXCEPT ![s] = TRUE] ELSE offConfirm
    /\ UNCHANGED <<up, halted, recv, xFrozen, prunedX, pruned, cache, att, held, attEp,
                   queued, done, cert, rf>>

Next ==
    \/ Crash
    \/ \E o, s \in SURVIVORS : Gossip(o, s)
    \/ \E s \in SURVIVORS :
          \/ UncertifiedHalt(s) \/ UncertifiedLower(s) \/ AdvanceConfirm(s) \/ FloorRound(s)
          \/ \E t \in Targets : Timeout(s, t) \/ Admit(s, t) \/ Apply(s, t) \/ UnseenCommit(s, t)
    \/ \E t \in Targets : Certify(t)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Safety. Every survivor is compared, including halted and crashed ones: a *)
(* record, once exposed, may never differ from another survivor's record.   *)

NoConfirmedDivergence ==
    \A s1, s2 \in SURVIVORS : \A g \in Frames :
        (rec[s1][g] # NULL /\ rec[s2][g] # NULL) => rec[s1][g] = rec[s2][g]

\* A running survivor's freeze is TARGET's certified cut.
RunningFreezeIsCertified ==
    \A s \in SURVIVORS :
        (~halted[s] /\ LocalDisc(s)) => cert[TARGET].set /\ xFrozen[s] = cert[TARGET].cut

\* Nobody ever exposes TARGET's real input above the cut.
NoRealInputAboveCut ==
    cert[TARGET].set =>
        \A s \in SURVIVORS, g \in Frames : rec[s][g] = g => g <= cert[TARGET].cut

\* A survivor that committed TARGET exposes exactly the certified history.
CommittedHistoryIsCertified ==
    \A s \in SURVIVORS : TARGET \in done[s] =>
        \A g \in Frames : rec[s][g] # NULL =>
            rec[s][g] = IF g <= cert[TARGET].cut THEN g ELSE cert[TARGET].cut

\* The gate only ever lowers a survivor's target below the "Off" target, and no
\* other action reads the gate. So every gated behavior is, projected onto the
\* non-round variables, also a behavior of GATE = "Off": a config that checks
\* this with any gate, plus the "Off" config passing, covers that gate.
GateOnlyLowersTarget ==
    \A s \in SURVIVORS : Running(s) => ConfTarget(s) <= OffTarget(s)

SafetyInvariant ==
    /\ TypeOK
    /\ GateOnlyLowersTarget
    /\ NoConfirmedDivergence
    /\ RunningFreezeIsCertified
    /\ NoRealInputAboveCut
    /\ CommittedHistoryIsCertified

-----------------------------------------------------------------------------
(* Non-vacuity witnesses: each is expected to be VIOLATED, which shows the   *)
(* named situation is reachable.                                            *)

\* A running survivor confirmed while its gate was off, and the gate is on
\* again: either a later prune or a relay's report of an unsettled freeze
\* re-engaged it (D1 is final from Init, so nothing else can). The witness
\* accepts either cause.
WitnessGateReengages ==
    ~\E s \in SURVIVORS :
        /\ Running(s)
        /\ offConfirm[s]
        /\ GateOn(s)

\* Both drops final at a survivor whose gate is off again and which confirmed
\* every frame, while another running survivor confirmed frozen frames too.
\* The gate may be off because the drops settled or because fewer than two
\* remotes still run; with three survivors a pruned ORIGIN leaves one, so the
\* witness accepts either cause.
WitnessBothDropsFinalGateOff ==
    ~\E s, t \in SURVIVORS :
        /\ s # t
        /\ Running(s) /\ Running(t)
        /\ ~GateOn(s)
        /\ ORIGIN \in done[s] /\ TARGET \in done[s]
        /\ XMeshAgreed(s)
        /\ conf[s] = MAX_FRAME
        /\ \E g \in Frames : rec[t][g] # NULL /\ rec[t][g] < g
=============================================================================
