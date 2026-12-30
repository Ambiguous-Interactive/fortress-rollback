--------------------- MODULE RemovalCertificateAgreement ---------------------
(***************************************************************************)
(* Can two participants commit different certificates for one removal?      *)
(* (#573)                                                                  *)
(*                                                                         *)
(* `CoordinatedReadyDigest.tla` has one hard-coded authority, so it cannot  *)
(* reach two commits under any rule. This module removes that assumption:  *)
(* the deterministic coordinator (0) and the acting fallback (1) both pick  *)
(* cuts and certify, participants retry, and histories may differ because  *)
(* the removed player sent different inputs to different peers.            *)
(*                                                                         *)
(* ABSTRACTION. Every choice here allows more than production does:        *)
(*   - Votes and cut announcements are never lost from the pool, and any   *)
(*     participant may act on any of them at any time, or never. This      *)
(*     covers loss, reordering, relays and partitions.                     *)
(*   - The fallback may act at any time; no silence window is needed.      *)
(*   - A participant adopts a cut from either authority, or from any vote. *)
(*   - Failing closed needs no action: a halted peer only stops, which     *)
(*     stuttering covers. Its votes stay in the pool.                      *)
(* One membership epoch. Epoch changes are `MembershipEpochChain.tla`.     *)
(*                                                                         *)
(* RULE                                                                    *)
(*   "Shipped"     - counts only votes equal to the local lock, and a      *)
(*                   participant that voted never votes again.             *)
(*   "CountByCut"  - counts every vote for the cut, whatever its digest.   *)
(*   "VoteAgain"   - a participant that voted may drop its attempt and     *)
(*                   vote in a retry (fail closed is not permanent).       *)
(* QUORUM is `removal_certificate_quorum`: 3 for four participants (an     *)
(* epoch of five). 2 is the control.                                       *)
(* EQUIVOCATION: whether the removed player may have sent different inputs.*)
(* LIARS: participants that say anything (#1305). Every vote, announcement *)
(* and certificate that they could send is there from the start, and each  *)
(* honest participant may act on any of them, or on none. So a liar can    *)
(* tell each one something else. Nobody can speak for somebody else:       *)
(* production ignores a relayed word while its author is heard. While it   *)
(* is not heard, a liar can, and the model leaves that out. It also leaves *)
(* out the certificate of a liar that does not lead. The                   *)
(* invariants are about the honest participants.                           *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS PARTICIPANTS, QUORUM, RULE, EQUIVOCATION, LIARS

ASSUME {0, 1} \subseteq PARTICIPANTS
ASSUME RULE \in {"Shipped", "CountByCut", "VoteAgain"}
ASSUME EQUIVOCATION \in BOOLEAN
ASSUME LIARS \subseteq PARTICIPANTS

Authorities == {0, 1}
Attempts == {1, 2}
Cuts == {1, 2}
Values == {0, 1}
NONE == 9
Honest == PARTICIPANTS \ LIARS
LyingAuthorities == LIARS \cap Authorities

VARIABLES
    below,      \* below[p]: the removed player's input before the cut, at p.
    at,         \* at[p]: its input at the cut, at p. The digest covers this.
    attempt,    \* attempt[p]: the operation p takes part in.
    cut,        \* cut[p]: the cut p adopted, or NONE.
    lock,       \* lock[p]: the digest p requires, or NONE.
    announced,  \* Cut announcements: [attempt, cut].
    votes,      \* Every Ready ever sent: [voter, attempt, cut, digest].
    certs,      \* Every certificate ever sent: [attempt, cut, digest].
    committed   \* committed[p]: the certificate p applied, or NONE.

vars == <<below, at, attempt, cut, lock, announced, votes, certs, committed>>

NoCert == [attempt |-> NONE, cut |-> NONE, digest |-> NONE]

Init ==
    /\ below \in [PARTICIPANTS -> Values]
    /\ at \in [PARTICIPANTS -> Values]
    /\ \A p \in LIARS: below[p] = 0 /\ at[p] = 0
    /\ (EQUIVOCATION \/ \A p, q \in Honest:
                            below[p] = below[q] /\ at[p] = at[q])
    /\ attempt = [p \in PARTICIPANTS |-> 1]
    /\ cut = [p \in PARTICIPANTS |-> NONE]
    /\ lock = [p \in PARTICIPANTS |-> NONE]
    /\ announced = IF LyingAuthorities = {} THEN {}
                   ELSE [attempt: Attempts, cut: Cuts]
    /\ votes = [voter: LIARS, attempt: Attempts, cut: Cuts, digest: Values]
    /\ certs = IF LyingAuthorities = {} THEN {}
               ELSE [attempt: Attempts, cut: Cuts, digest: Values]
    /\ committed = [p \in PARTICIPANTS |-> NoCert]

Open(p) == committed[p] = NoCert

Voted(p) == \E v \in votes: v.voter = p /\ v.attempt = attempt[p]

(* Votes p can count. Taking all of them is the adversary's best case.     *)
Counted(p) ==
    {v \in votes: /\ v.attempt = attempt[p]
                  /\ v.cut = cut[p]
                  /\ (RULE = "CountByCut" \/ v.digest = lock[p])}

Certifiable(p) == Voted(p) /\ Cardinality(Counted(p)) >= QUORUM

(* An authority selects a cut. The two may select different ones.          *)
PickCut(p, c) ==
    /\ p \in Authorities /\ Open(p) /\ cut[p] = NONE
    /\ cut' = [cut EXCEPT ![p] = c]
    /\ announced' = announced \union {[attempt |-> attempt[p], cut |-> c]}
    /\ UNCHANGED <<below, at, attempt, lock, votes, certs, committed>>

AdoptCut(p) ==
    /\ Open(p) /\ cut[p] = NONE
    /\ \E a \in announced:
         /\ a.attempt = attempt[p]
         /\ cut' = [cut EXCEPT ![p] = a.cut]
    /\ UNCHANGED <<below, at, attempt, lock, announced, votes, certs, committed>>

(* An authority's Ready, or a certificate, locks the digest.               *)
AdoptDigest(p) ==
    /\ Open(p) /\ cut[p] # NONE /\ lock[p] = NONE
    /\ \E d \in {v.digest: v \in {w \in votes: /\ w.voter \in Authorities
                                               /\ w.attempt = attempt[p]
                                               /\ w.cut = cut[p]}}
                \union {c.digest: c \in {x \in certs: /\ x.attempt = attempt[p]
                                                      /\ x.cut = cut[p]}}:
         lock' = [lock EXCEPT ![p] = d]
    /\ UNCHANGED <<below, at, attempt, cut, announced, votes, certs, committed>>

(* `coordinated_drop_mark_ready`: a lock that disagrees with the local      *)
(* history fails closed, so voting is disabled.                            *)
Vote(p) ==
    /\ Open(p) /\ cut[p] # NONE /\ ~Voted(p)
    /\ lock[p] \in {NONE, at[p]}
    /\ lock' = [lock EXCEPT ![p] = at[p]]
    /\ votes' = votes \union {[voter |-> p, attempt |-> attempt[p],
                               cut |-> cut[p], digest |-> at[p]]}
    /\ UNCHANGED <<below, at, attempt, cut, announced, certs, committed>>

Certificate(p) == [attempt |-> attempt[p], cut |-> cut[p], digest |-> lock[p]]

(* An authority certifies and applies; anyone else applies a certificate    *)
(* equal to its own lock (`coordinated_drop_apply_commit`).                 *)
Commit(p) ==
    /\ Open(p) /\ Certifiable(p)
    /\ (p \in Authorities \/ Certificate(p) \in certs)
    /\ certs' = certs \union {Certificate(p)}
    /\ committed' = [committed EXCEPT ![p] = Certificate(p)]
    /\ UNCHANGED <<below, at, attempt, cut, lock, announced, votes>>

(* A superseded attempt is retried only before it has a cut. Later, any     *)
(* abort halts the participant for good; the Rust test                     *)
(* `a_participant_that_voted_never_votes_again` pins that. Its old vote     *)
(* stays in `votes` while the others may go on in attempt 2.               *)
Retry(p) ==
    /\ Open(p) /\ attempt[p] = 1
    /\ (cut[p] = NONE \/ RULE = "VoteAgain")
    /\ attempt' = [attempt EXCEPT ![p] = 2]
    /\ cut' = [cut EXCEPT ![p] = NONE]
    /\ lock' = [lock EXCEPT ![p] = NONE]
    /\ UNCHANGED <<below, at, announced, votes, certs, committed>>

Next == \E p \in Honest:
    \/ \E c \in Cuts: PickCut(p, c)
    \/ AdoptCut(p)
    \/ AdoptDigest(p)
    \/ Vote(p)
    \/ Commit(p)
    \/ Retry(p)

Spec == Init /\ [][Next]_vars

Pairs == {<<p, q>> \in Honest \X Honest: ~Open(p) /\ ~Open(q)}

(* No two participants apply different certificates for the removal.       *)
OneCertificate ==
    \A pq \in Pairs: committed[pq[1]] = committed[pq[2]]

(* The exact failure #573 asks about.                                      *)
OneDigestPerCut ==
    \A pq \in Pairs:
        committed[pq[1]].cut = committed[pq[2]].cut
            => committed[pq[1]].digest = committed[pq[2]].digest

(* The committed value is the applier's own.                               *)
CommittedValueIsLocal ==
    \A p \in Honest: Open(p) \/ committed[p].digest = at[p]

(* Holds only without equivocation: the digest covers the cut frame alone. *)
FullHistoriesAgree ==
    \A pq \in Pairs: below[pq[1]] = below[pq[2]] /\ at[pq[1]] = at[pq[2]]

(* Falsifiable on purpose: everybody commits, after a retry.               *)
NobodyFinishes ==
    \E p \in PARTICIPANTS: Open(p) \/ committed[p].attempt = 1
===============================================================================
