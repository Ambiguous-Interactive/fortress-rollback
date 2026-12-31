----------------------- MODULE RemovalHistoryAgreement -----------------------
(***************************************************************************)
(* Do two participants that commit a removal keep the same inputs of the    *)
(* removed player, also those before the last one? (#1317)                 *)
(*                                                                         *)
(* `RemovalCertificateAgreement.tla` assumes that each participant has all  *)
(* inputs. Here some lack the last ones, and others hand them over. A      *)
(* liar can hand each one something else.                                  *)
(*                                                                         *)
(* A player stopped. Its inputs are `True` for everybody that got them     *)
(* from the player itself. Frame 0 is one that all have. Each participant  *)
(* got the frames up to receipt[p], reported exposed[p] as final, and can   *)
(* still read its inputs from tail[p] on. A final frame is one that all    *)
(* others said they had, so exposed[p] is no higher than any honest receipt.*)
(*                                                                         *)
(* RULE                                                                    *)
(*   "LastInput"  - a vote shows the input at the cut only (before #1317). *)
(*   "AllInputs"  - a vote shows all inputs from a first frame on that the  *)
(*                  voter names. Another one counts it only if it can read  *)
(*                  them all, has the same, and got none before that frame  *)
(*                  from somebody else.                                    *)
(* REPORTS: "All", or "Any": the reports of some may be missing.           *)
(* READ: "Tail": inputs before tail[p] are gone. "Ring": the queue still    *)
(* holds them (it has twice as many places as it needs).                   *)
(* LINKS: "Up", or "Any": some pairs do not hear each other.                *)
(* FORGE: a liar passes on votes in the name of who is not heard.          *)
(* INVENTORY: what a participant claims to have in a second attempt.       *)
(*   "Own"  - what it got from the player itself.                          *)
(*   "Held" - also what somebody handed over in the first one.             *)
(*                                                                         *)
(* ABSTRACTION. Any cut can be chosen by anybody, any one that has the      *)
(* inputs can hand them over, and a participant may ignore any vote. A     *)
(* liar votes for everything, so it is only counted. No time: a vote takes  *)
(* any number of steps to arrive, and who decides with two votes of three  *)
(* waits until the third one, which it hears, has its vote. Every vote     *)
(* counts as seen, under whatever number and as Ready or Committed, and    *)
(* what a participant claims comes from itself. Not modeled: a second vote *)
(* for a cut that two others committed, how long a session waits, and who  *)
(* leads.                                                                  *)
(***************************************************************************)
EXTENDS Integers, FiniteSets, TLC

CONSTANTS PARTICIPANTS, LIARS, QUORUM, RULE, REPORTS, READ, LINKS, FORGE,
          INVENTORY

ASSUME LIARS \subseteq PARTICIPANTS
ASSUME RULE \in {"LastInput", "AllInputs"}
ASSUME REPORTS \in {"All", "Any"}
ASSUME READ \in {"Tail", "Ring"}
ASSUME LINKS \in {"Up", "Any"}
ASSUME FORGE \in BOOLEAN
ASSUME INVENTORY \in {"Own", "Held"}

LAST == 2
Frames == 0..LAST
True == 0
False == 1
Values == {True, False}
NONE == 9
Honest == PARTICIPANTS \ LIARS

VARIABLES
    receipt,    \* The last frame that p got from the player itself.
    claimed,    \* The last frame that p claims to have.
    exposed,    \* The last frame that p reported as final.
    tail,       \* The first frame that p can still read.
    link,       \* The pairs that hear each other.
    cut,        \* The cut that p took, or NONE.
    inputs,     \* inputs[p][f]: what p has for frame f, or NONE.
    votes,      \* [voter, cut, start, shown].
    seen,       \* <<voter, p>>: the vote arrived at p. Only matters if two of three decide.
    committed   \* The participants that committed.

vars == <<receipt, claimed, exposed, tail, link, cut, inputs, votes, seen, committed>>

Max(S) == CHOOSE x \in S: \A y \in S: y <= x
Min(S) == CHOOSE x \in S: \A y \in S: x <= y

Pairs == {pair \in SUBSET Honest: Cardinality(pair) = 2}

Init ==
    /\ receipt \in [Honest -> Frames]
    /\ claimed = receipt
    /\ exposed \in [Honest -> Frames]
    /\ \A p, q \in Honest: exposed[p] <= receipt[q]
    /\ tail \in [Honest -> Frames]
    /\ \A p \in Honest: tail[p] <= IF READ = "Ring" THEN 0 ELSE exposed[p]
    /\ link \in IF LINKS = "Up" THEN {Pairs} ELSE SUBSET Pairs
    /\ cut = [p \in Honest |-> NONE]
    /\ inputs = [p \in Honest |->
                    [f \in Frames |-> IF f <= receipt[p] THEN True ELSE NONE]]
    /\ votes = {}
    /\ seen = {}
    /\ committed = {}

Has(p, c) == \A f \in 0..c: inputs[p][f] # NONE
Lacks(p, c) == {f \in Frames: f > receipt[p] /\ f <= c}
Missing(p, c) == {f \in 0..c: inputs[p][f] = NONE}

(* What p could be given for the frames that it has no input for. An       *)
(* earlier attempt may have given it some, and it keeps them.              *)
Offers(p, c) ==
    {[f \in Missing(p, c) |-> inputs[q][f]]: q \in {it \in Honest: Has(it, c)}}
        \union IF LIARS = {} THEN {} ELSE [Missing(p, c) -> Values]

Take(p, c) ==
    /\ cut[p] = NONE /\ c >= exposed[p]
    /\ \E offer \in Offers(p, c):
         inputs' = [inputs EXCEPT ![p] =
                       [f \in Frames |-> IF f \in Missing(p, c) THEN offer[f] ELSE @[f]]]
    /\ cut' = [cut EXCEPT ![p] = c]
    /\ UNCHANGED <<receipt, claimed, exposed, tail, link, votes, seen, committed>>

(* The first frame that a vote of p shows. All that others can lack comes   *)
(* after exposed[p]. If the reports say that somebody can no longer read    *)
(* that far back, it starts later, but never after what somebody lacks. So  *)
(* that needs all reports: a liar can report any frames.                   *)
Starts(p, c) ==
    LET known == IF REPORTS = "All" THEN {Honest}
                 ELSE {k \in SUBSET Honest: p \in k}
        lies == IF LIARS = {} THEN {<<0, LAST>>} ELSE Frames \X Frames
        start(k, lie) ==
            LET first == Max({tail[q]: q \in k} \union {lie[1]})
                lowest == Min({claimed[q]: q \in k} \union {lie[2]})
                latest == IF k = Honest THEN Min({first, lowest + 1}) ELSE 0
            IN Min({Max({exposed[p], latest}), c})
    IN {start(k, lie): k \in known, lie \in lies}

Voted(p) == \E v \in votes: v.voter = p

(* The removal starts again before p voted. p reports anew what it has.     *)
Again(p) ==
    /\ cut[p] # NONE /\ ~Voted(p)
    /\ cut' = [cut EXCEPT ![p] = NONE]
    /\ claimed' = IF INVENTORY = "Own" THEN claimed
                  ELSE [claimed EXCEPT ![p] = Max({f \in Frames: Has(p, f)})]
    /\ UNCHANGED <<receipt, exposed, tail, link, inputs, votes, seen, committed>>

Vote(p) ==
    /\ cut[p] # NONE /\ ~Voted(p)
    /\ \E start \in Starts(p, cut[p]):
         votes' = votes \union
            {[voter |-> p, cut |-> cut[p], start |-> start,
              shown |-> [f \in Frames |->
                            IF f >= start /\ f <= cut[p] THEN inputs[p][f] ELSE NONE]]}
    /\ UNCHANGED <<receipt, claimed, exposed, tail, link, cut, inputs, seen, committed>>

Readable(p) == IF READ = "Ring" THEN 0 ELSE tail[p]

(* Whether p can count this vote.                                          *)
Fits(p, v) ==
    /\ v.cut = cut[p]
    /\ IF RULE = "LastInput"
       THEN v.shown[v.cut] = inputs[p][v.cut]
       ELSE /\ v.start >= Readable(p)
            /\ \A f \in Lacks(p, v.cut): v.start <= f
            /\ \A f \in v.start..v.cut: v.shown[f] = inputs[p][f]

Hears(p, q) == p = q \/ {p, q} \in link

(* Who votes, as p sees it. A liar does, for whatever p has. It can also    *)
(* vote in the name of who is not heard.                                   *)
CountedHonest(p) == {v.voter: v \in {w \in votes: Fits(p, w)}}
Counted(p) ==
    CountedHonest(p) \union LIARS
        \union IF FORGE /\ LIARS # {} THEN {q \in Honest: ~Hears(p, q)} ELSE {}

(* The vote of another one for something else, which may have committed it,  *)
(* or may still do so. p only knows better if both say that they got all   *)
(* inputs from the player itself, and the vote shows other ones.            *)
Lies(p, v) ==
    /\ receipt[p] >= Max({v.cut, cut[p]})
    /\ claimed[v.voter] >= v.cut \/ exposed[p] >= v.cut
    /\ \E f \in v.start..v.cut: v.shown[f] # True

MayWin(p, v) ==
    IF RULE = "LastInput"
    THEN /\ v.cut # cut[p]
         /\ inputs[p][v.cut] \in {NONE, v.shown[v.cut]}
    ELSE ~Fits(p, v) /\ ~Lies(p, v)

(* Two of three are enough if p hears the third one, that one has the vote  *)
(* of p, and did not vote for something else that may win.                 *)
TwoSuffice(p) ==
    /\ Cardinality(PARTICIPANTS) = 3
    /\ \E other \in PARTICIPANTS \ {p}:
         /\ other \in LIARS \/ other \in CountedHonest(p)
         /\ \A third \in Honest \ {p, other}:
              /\ Hears(p, third)
              /\ <<p, third>> \in seen
              /\ ~\E v \in votes:
                     v.voter = third /\ <<third, p>> \in seen /\ MayWin(p, v)

Arrive(p, q) ==
    /\ Cardinality(PARTICIPANTS) = 3
    /\ p # q /\ Voted(p) /\ Hears(p, q) /\ <<p, q>> \notin seen
    /\ seen' = seen \union {<<p, q>>}
    /\ UNCHANGED <<receipt, claimed, exposed, tail, link, cut, inputs, votes, committed>>

(* Two others that committed show a certificate. Their votes must fit too. *)
Certified(p) ==
    Cardinality(LIARS \union (committed \intersect CountedHonest(p))) >= 2

Commit(p) ==
    /\ p \notin committed /\ Voted(p)
    /\ \/ Cardinality(Counted(p)) >= QUORUM
       \/ TwoSuffice(p)
       \/ Certified(p)
    /\ committed' = committed \union {p}
    /\ UNCHANGED <<receipt, claimed, exposed, tail, link, cut, inputs, votes, seen>>

Next == \E p \in Honest:
    \/ \E c \in Frames: Take(p, c)
    \/ Again(p)
    \/ Vote(p)
    \/ Commit(p)
    \/ \E q \in Honest: Arrive(p, q)

Spec == Init /\ [][Next]_vars

Alike == Permutations(Honest)

-----------------------------------------------------------------------------
(* The match does not split.                                               *)
SameHistory ==
    \A p, q \in committed:
        /\ cut[p] = cut[q]
        /\ \A f \in 0..cut[p]: inputs[p][f] = inputs[q][f]

(* Without a liar, the new check refuses no vote for the same cut.         *)
EveryHonestVoteCounts ==
    \A v \in votes: cut[v.voter] = v.cut
        /\ \A p \in Honest: (cut[p] = v.cut) => Fits(p, v)

(* With one, it still refuses no vote of one that has the right inputs, if  *)
(* this session has them too.                                              *)
EveryTrueVoteCounts ==
    \A v \in votes, p \in Honest:
        (/\ cut[p] = v.cut
         /\ \A f \in 0..v.cut: inputs[p][f] = True /\ inputs[v.voter][f] = True)
        => Fits(p, v)

(* Nobody ignores the vote of an honest one: it may have committed.        *)
OnlyLiarsLie == \A v \in votes, p \in Honest: cut[p] # NONE => ~Lies(p, v)

-----------------------------------------------------------------------------
(* The cut of an honest leader: the last frame that two claim to have, so   *)
(* one of them is honest. If a report is missing, one claim is enough: the  *)
(* missing one may have the frame too, and may have reported it as final.  *)
CutOf(k, high) ==
    IF k = PARTICIPANTS /\ Cardinality(k) > 2
    THEN Max({f \in Frames: Cardinality({q \in k: high[q] >= f}) >= 2})
    ELSE Max({high[q]: q \in k})

(* What an honest leader p may know. A liar claims any frame.               *)
LeaderCuts(p) ==
    {[from |-> k, cut |-> CutOf(k, [q \in k |-> IF q \in LIARS THEN lie ELSE claimed[q]])]:
        k \in {it \in SUBSET PARTICIPANTS: p \in it /\ Cardinality(it) >= 2},
        lie \in Frames}

(* Nobody loses a frame that it reported as final. With all reports, an     *)
(* honest one has all inputs up to the cut from the player itself.         *)
LeaderCutIsSafe ==
    \A p \in Honest: \A it \in LeaderCuts(p):
        /\ \A q \in Honest: it.cut >= exposed[q]
        /\ it.from = PARTICIPANTS => \E q \in Honest: receipt[q] >= it.cut

(* Falsifiable on purpose: all commit, and one of them lacked inputs.      *)
NobodyFinishes ==
    ~(committed = Honest /\ \E p \in Honest: receipt[p] + 1 < cut[p])
===============================================================================
