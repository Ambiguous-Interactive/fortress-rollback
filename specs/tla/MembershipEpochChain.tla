------------------------- MODULE MembershipEpochChain -------------------------
(***************************************************************************)
(* Membership-epoch chain safety for coordinated removals (#980).           *)
(*                                                                          *)
(* A `ContinueWithout` removal certifies that one voter endpoint leaves the *)
(* agreed membership epoch E. Each operation has its own deterministic     *)
(* coordinator (the lowest participant), so two removals over the same E   *)
(* can run concurrently on different coordinators. Raft's single-server     *)
(* change argument does not carry over: Raft serializes changes through one *)
(* elected leader, but here nothing but the certificate quorum stops two    *)
(* different successors of E from both being certified.                    *)
(*                                                                          *)
(* This module abstracts the cut, backfill and transport, and keeps only    *)
(* what decides which successor epochs exist:                              *)
(*                                                                          *)
(*   - `Ready(p, t)`: participant p votes to remove t from its current      *)
(*     epoch. A Ready is durable: the runtime leaves a readied operation    *)
(*     only by applying its commit or by failing closed, and fail-closed is *)
(*     permanent (`enter_fail_closed_disconnect_state_at`). So p votes for  *)
(*     at most one target per epoch. Repeated Ready for the same target     *)
(*     (a fallback re-prepare of the same removal) is the same vote.        *)
(*   - `Certify(E, t)`: some authority holds enough Ready votes for         *)
(*     removing t from E. Delivery is adversarial: any voter set the vote  *)
(*     rule allows can reach some authority, so partitions need no model.   *)
(*   - `Apply(p, E, t)`: a peer still on E adopts the successor E \ {t}.    *)
(*                                                                          *)
(* Failing closed needs no action: a halted peer only stops acting and      *)
(* keeps its votes, which stuttering already covers for safety.             *)
(*                                                                          *)
(* POLICY selects the witness threshold:                                    *)
(*                                                                          *)
(*   - "PreRemovalEpoch" (shipped, #980): a strict majority of E, the       *)
(*     target included, with the documented two-member exception (one       *)
(*     survivor certifies, since a majority of two needs the departing     *)
(*     peer). Matches `removal_certificate_quorum`.                         *)
(*   - "Participants" (pre-#980): a strict majority of E \ {t}. At four     *)
(*     members two disjoint halves each reach 2 of 3, so both certify and   *)
(*     the chain forks. `MembershipEpochChain_ParticipantQuorum.cfg` is the *)
(*     expected counterexample.                                             *)
(*                                                                          *)
(* SAFETY: every epoch any peer ever held, of two or more members, lies on  *)
(* one chain under set inclusion (`SuccessorsChain`). Forks among           *)
(* single-member epochs are the documented two-player exception: a          *)
(* two-member epoch cannot tell a crashed partner from a partition.        *)
(***************************************************************************)
EXTENDS FiniteSets, Naturals, TLC

CONSTANTS
    Peers,          \* the initial membership epoch
    POLICY,         \* "PreRemovalEpoch" | "Participants"
    MaxRemovals     \* bound on chain length, for a finite state space

ASSUME POLICY \in {"PreRemovalEpoch", "Participants"}
ASSUME MaxRemovals \in Nat /\ MaxRemovals < Cardinality(Peers)

VARIABLES
    epoch,   \* epoch[p]: the membership p currently holds
    votes,   \* set of [voter, epoch, target] Ready votes ever cast
    certs,   \* set of <<E, t>> certificates ever formed
    seen     \* every epoch any peer has held (history, for the invariant)

vars == <<epoch, votes, certs, seen>>

(* Peers are interchangeable and every invariant is symmetric in them. *)
Symm == Permutations(Peers)

(* Witnesses needed to remove one member from epoch E. *)
Quorum(E) ==
    IF POLICY = "PreRemovalEpoch"
    THEN IF Cardinality(E) <= 2 THEN 1 ELSE Cardinality(E) \div 2 + 1
    ELSE (Cardinality(E) - 1) \div 2 + 1

MinEpochSize == Cardinality(Peers) - MaxRemovals

Voters(E, t) == {v.voter : v \in {w \in votes : w.epoch = E /\ w.target = t}}

VotedOtherTarget(p, E, t) ==
    \E v \in votes : v.voter = p /\ v.epoch = E /\ v.target # t

TypeOK ==
    /\ epoch \in [Peers -> SUBSET Peers]
    /\ \A v \in votes : v.voter \in Peers /\ v.epoch \subseteq Peers /\ v.target \in Peers
    /\ \A c \in certs : c[1] \subseteq Peers /\ c[2] \in c[1]

Init ==
    /\ epoch = [p \in Peers |-> Peers]
    /\ votes = {}
    /\ certs = {}
    /\ seen = {Peers}

Ready(p, t) ==
    LET E == epoch[p] IN
    /\ p \in E
    /\ t \in E
    /\ t # p
    /\ Cardinality(E) > MinEpochSize
    /\ ~VotedOtherTarget(p, E, t)
    /\ votes' = votes \cup {[voter |-> p, epoch |-> E, target |-> t]}
    /\ UNCHANGED <<epoch, certs, seen>>

Certify(E, t) ==
    /\ <<E, t>> \notin certs
    /\ Cardinality(Voters(E, t)) >= Quorum(E)
    /\ certs' = certs \cup {<<E, t>>}
    /\ UNCHANGED <<epoch, votes, seen>>

Apply(p, E, t) ==
    /\ <<E, t>> \in certs
    /\ epoch[p] = E
    /\ p # t
    /\ epoch' = [epoch EXCEPT ![p] = E \ {t}]
    /\ seen' = seen \cup {E \ {t}}
    /\ UNCHANGED <<votes, certs>>

Next ==
    \/ \E p, t \in Peers : Ready(p, t)
    \/ \E v \in votes : Certify(v.epoch, v.target)
    \/ \E c \in certs, p \in Peers : Apply(p, c[1], c[2])

Spec == Init /\ [][Next]_vars

(* No two different removals are certified over one epoch of three or more. *)
NoForkedEpoch ==
    \A c1, c2 \in certs :
        (c1[1] = c2[1] /\ Cardinality(c1[1]) >= 3) => c1[2] = c2[2]

(* Every multi-member epoch ever held lies on one chain. *)
SuccessorsChain ==
    \A E1, E2 \in seen :
        (Cardinality(E1) >= 2 /\ Cardinality(E2) >= 2)
            => (E1 \subseteq E2 \/ E2 \subseteq E1)

(* A removal never needs the departing voter: the survivors alone suffice. *)
QuorumReachable ==
    \A E \in seen :
        Cardinality(E) >= 2 => Quorum(E) <= Cardinality(E) - 1

SafetyInvariant == TypeOK /\ NoForkedEpoch /\ SuccessorsChain /\ QuorumReachable

(* Non-vacuity witness: the chain really does shrink to its bound. Expected  *)
(* to be VIOLATED by MembershipEpochChain_Witness.cfg.                     *)
NeverReachesMinEpoch ==
    \A p \in Peers : Cardinality(epoch[p]) > MinEpochSize

=============================================================================
