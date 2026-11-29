(*
 * TLAPS proof module for CoordinatorFailover (#658).
 *
 * Work in progress. The approved model strengthening
 * `ASSUME IsFiniteSet(PEERS)` is in CoordinatorFailover.tla. This module
 * checks the parts that are stable:
 *
 *   - the quorum-intersection core (`QuorumSetsIntersect`,
 *     `AtMostOneFromQuorum`);
 *   - `Init => IndInv`;
 *   - `TypeInvariant` and `ChosenCutsInCuts` preservation;
 *   - `ReadyCount` monotonicity when one peer becomes ready.
 *
 * The `ReadyFallback`/`ReadyCoordinator` cases for `SingleReadyTranscript`
 * and `CommittedHasQuorum`, and the `Commit` case for
 * `CommittedMatchesReady`, are not yet checked. Do not wire this module into
 * a CI gate or cite it as an unconditional proof until `Inductive` and
 * `SpecImpliesAtMostOne` are present and green.
 *)
---- MODULE CoordinatorFailoverProofs ----
EXTENDS CoordinatorFailover, FiniteSetTheorems, TLAPS

ReadySet(c) == {p \in PEERS: ready[p] /\ readyCut[p] = c}

ChosenCutsInCuts ==
    /\ cutChosen => cut \in Cuts
    /\ coordinatorCutChosen => coordinatorCut \in Cuts

CommittedHasQuorum ==
    \A p \in PEERS: committed[p] => ReadyCount(readyCut[p]) >= QUORUM

IndInv ==
    /\ TypeInvariant
    /\ SingleReadyTranscript
    /\ CommittedMatchesReady
    /\ ChosenCutsInCuts
    /\ CommittedHasQuorum

LEMMA QuorumSetsIntersect ==
    ASSUME NEW c \in Cuts, NEW d \in Cuts, c # d,
           Cardinality(ReadySet(c)) >= QUORUM,
           Cardinality(ReadySet(d)) >= QUORUM,
           IsFiniteSet(PEERS), Cardinality(PEERS) = 4, QUORUM = 3
    PROVE  FALSE
PROOF
  <1>1. ReadySet(c) \subseteq PEERS BY DEF ReadySet
  <1>2. ReadySet(d) \subseteq PEERS BY DEF ReadySet
  <1>3. ReadySet(c) \cap ReadySet(d) = {}
    BY DEF ReadySet
  <1>4. IsFiniteSet(ReadySet(c)) BY FS_Subset, <1>1, IsFiniteSet(PEERS)
  <1>5. IsFiniteSet(ReadySet(d)) BY FS_Subset, <1>2, IsFiniteSet(PEERS)
  <1>6. Cardinality(ReadySet(c)) \in Nat BY FS_CardinalityType, <1>4
  <1>7. Cardinality(ReadySet(d)) \in Nat BY FS_CardinalityType, <1>5
  <1>8. Cardinality(ReadySet(c)) + Cardinality(ReadySet(d)) > Cardinality(PEERS)
    BY <1>6, <1>7
  <1>9. ReadySet(c) \cap ReadySet(d) # {}
    BY FS_MajoritiesIntersect, <1>1, <1>2, <1>8, <1>3, IsFiniteSet(PEERS)
  <1>10. QED BY <1>3, <1>9

THEOREM AtMostOneFromQuorum ==
    ASSUME NEW p \in PEERS, NEW q \in PEERS,
           committed[p], committed[q],
           TypeInvariant, SingleReadyTranscript,
           CommittedMatchesReady, CommittedHasQuorum,
           IsFiniteSet(PEERS), Cardinality(PEERS) = 4, QUORUM = 3
    PROVE  commitCut[p] = commitCut[q]
PROOF
  <1>1. ready[p] /\ commitCut[p] = readyCut[p]
    BY DEF CommittedMatchesReady
  <1>2. ready[q] /\ commitCut[q] = readyCut[q]
    BY DEF CommittedMatchesReady
  <1>3. readyCut[p] \in Cuts \union {NO_CUT}
    BY DEF TypeInvariant
  <1>4. readyCut[q] \in Cuts \union {NO_CUT}
    BY DEF TypeInvariant
  <1>5. readyCut[p] # NO_CUT
    BY <1>1 DEF SingleReadyTranscript
  <1>6. readyCut[q] # NO_CUT
    BY <1>2 DEF SingleReadyTranscript
  <1>7. readyCut[p] \in Cuts BY <1>3, <1>5
  <1>8. readyCut[q] \in Cuts BY <1>4, <1>6
  <1>9. ReadyCount(readyCut[p]) >= QUORUM BY DEF CommittedHasQuorum
  <1>10. ReadyCount(readyCut[q]) >= QUORUM BY DEF CommittedHasQuorum
  <1>11. ReadyCount(readyCut[p]) = Cardinality(ReadySet(readyCut[p]))
    BY DEF ReadyCount, ReadySet
  <1>12. ReadyCount(readyCut[q]) = Cardinality(ReadySet(readyCut[q]))
    BY DEF ReadyCount, ReadySet
  <1>13. CASE readyCut[p] # readyCut[q]
    <2>1. FALSE
      BY <1>7, <1>8, <1>9, <1>10, <1>11, <1>12, <1>13,
         QuorumSetsIntersect
    <2>2. QED BY <2>1
  <1>14. QED BY <1>1, <1>2, <1>13

THEOREM InitEstablishes ==
    ASSUME Cardinality(PEERS) = 4, QUORUM = 3, IsFiniteSet(PEERS),
           MAX_RECEIPT \in Nat, MAX_CUT \in Nat
    PROVE  Init => IndInv
PROOF
  <1>1. Init => TypeInvariant
  PROOF
    <2>1. Init => phase \in [PEERS -> Phases] BY DEF Init, Phases
    <2>2. Init => reported \in [PEERS -> BOOLEAN] BY DEF Init
    <2>3. Init => receipt \in [PEERS -> Receipts] BY DEF Init, Receipts
    <2>4. Init => grace \in BOOLEAN BY DEF Init
    <2>5. Init => acting \in BOOLEAN BY DEF Init
    <2>6. Init => cut \in Cuts \union {NO_CUT} BY DEF Init, Cuts
    <2>7. Init => cutChosen \in BOOLEAN BY DEF Init
    <2>8. Init => ready \in [PEERS -> BOOLEAN] BY DEF Init
    <2>9. Init => readyCut \in [PEERS -> Cuts \union {NO_CUT}] BY DEF Init, Cuts
    <2>10. Init => committed \in [PEERS -> BOOLEAN] BY DEF Init
    <2>11. Init => commitCut \in [PEERS -> Cuts \union {NO_CUT}] BY DEF Init, Cuts
    <2>12. Init => coordinatorCut \in Cuts \union {NO_CUT} BY DEF Init, Cuts
    <2>13. Init => coordinatorCutChosen \in BOOLEAN BY DEF Init
    <2>14. QED BY <2>1, <2>2, <2>3, <2>4, <2>5, <2>6, <2>7, <2>8,
                   <2>9, <2>10, <2>11, <2>12, <2>13 DEF TypeInvariant
  <1>2. Init => SingleReadyTranscript BY DEF Init, SingleReadyTranscript
  <1>3. Init => CommittedMatchesReady BY DEF Init, CommittedMatchesReady
  <1>4. Init => ChosenCutsInCuts BY DEF Init, ChosenCutsInCuts
  <1>5. Init => CommittedHasQuorum BY DEF Init, CommittedHasQuorum
  <1>6. QED BY <1>1, <1>2, <1>3, <1>4, <1>5 DEF IndInv

LEMMA TypePreserved ==
    ASSUME Cardinality(PEERS) = 4, QUORUM = 3, IsFiniteSet(PEERS),
           MAX_RECEIPT \in Nat, MAX_CUT \in Nat
    PROVE  TypeInvariant /\ Next => TypeInvariant'
BY DEF TypeInvariant, Next, ElapseGrace, Takeover, Prepare, Report,
       ChooseFallbackCut, ChooseCoordinatorCut, ReadyFallback,
       ReadyCoordinator, Commit, Cuts, Phases, Receipts

LEMMA ChosenCutsPreserved ==
    ASSUME Cardinality(PEERS) = 4, QUORUM = 3, IsFiniteSet(PEERS),
           MAX_CUT \in Nat, MAX_RECEIPT \in Nat
    PROVE  ChosenCutsInCuts /\ Next => ChosenCutsInCuts'
BY DEF ChosenCutsInCuts, Next, ElapseGrace, Takeover, Prepare, Report,
       ChooseFallbackCut, ChooseCoordinatorCut, ReadyFallback,
       ReadyCoordinator, Commit, Cuts, FallbackGroup

LEMMA ReadyCountMonotone ==
    ASSUME NEW c \in Cuts, NEW p \in PEERS, NEW pc \in Cuts,
           ~ready[p], IsFiniteSet(PEERS)
    PROVE  Cardinality({q \in PEERS:
                (q = p \/ ready[q]) /\
                (IF q = p THEN pc ELSE readyCut[q]) = c}) >=
           Cardinality({q \in PEERS: ready[q] /\ readyCut[q] = c})
PROOF
  <1>1. \A q \in PEERS: ready[q] /\ readyCut[q] = c => q # p
    OBVIOUS
  <1>2. \A q \in PEERS: ready[q] /\ readyCut[q] = c =>
              (q = p \/ ready[q]) /\
              (IF q = p THEN pc ELSE readyCut[q]) = c
    BY <1>1
  <1>3. {q \in PEERS: ready[q] /\ readyCut[q] = c} \subseteq
        {q \in PEERS: (q = p \/ ready[q]) /\
                (IF q = p THEN pc ELSE readyCut[q]) = c}
    BY <1>2
  <1>4. IsFiniteSet({q \in PEERS: (q = p \/ ready[q]) /\
                (IF q = p THEN pc ELSE readyCut[q]) = c})
    BY FS_Subset
  <1>5. QED BY <1>3, <1>4, FS_Subset

====
