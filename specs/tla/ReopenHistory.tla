---- MODULE ReopenHistory ----
(***************************************************************************)
(* A slot is reopened for a joiner while a liar withholds its inputs       *)
(* (#1338, #1282).                                                         *)
(*                                                                         *)
(* A player left, and every survivor holds its inputs up to the cut. From  *)
(* then on the slot repeats its last input. The host pauses at a frame S,  *)
(* sends its state at S to the joiner, and the joiner's first input is the *)
(* one for S + 1. Each survivor first reopens the slot, which empties its  *)
(* queue, and tells the host.                                              *)
(*                                                                         *)
(* A survivor can be behind: it still misses an input of another player    *)
(* from before the cut, or it has simulated a frame with a wrong input of  *)
(* the slot and has not corrected that yet. It then simulates those frames *)
(* again, and the game reads the ones that are final. Both need the slot's *)
(* inputs from before the cut.                                             *)
(*                                                                         *)
(* "The rule for reopening a slot" in docs/specs/hot-join-lifecycle.md has *)
(* the rule in words.                                                      *)
(***************************************************************************)
EXTENDS Integers

CONSTANTS
    Machines,       \* the honest survivors, with the host
    Host,
    Victims,        \* get nothing from the liar, only copies from the others
    Unreached,      \* honest survivors that the joiner cannot reach
    Behind,         \* may still have to correct a frame when the player leaves
    Cut,            \* the last frame of the player that left
    MaxFrame,
    Window,         \* how far the host may be ahead of its confirmed frame
    LaterCuts,      \* another player can crash too, and is then removed at one of these frames
    MayReopenWhen,  \* "Always", or the cut is "Confirmed", or "Processed"
    Keeps,          \* what a reopen keeps: "All", what is in the "Queue", or "Nothing"
    KeepsDue,       \* a reopen keeps in mind which frames must be corrected
    HostWaits,      \* the host serves no frame before a cut
    EndsHopeless,   \* a serve ends as soon as another cut is after its frame
    HostReports,    \* the host tells the others about the removal even while it waits for them
    HostAsks,       \* the host asks for copies of missing inputs even while it waits for them
    LiarAnswers,    \* the liar says that it reopened the slot
    GoesAhead       \* the host does not wait for one survivor that is silent

ASSUME Host \in Machines /\ Cut + 1 < MaxFrame
ASSUME MayReopenWhen \in {"Always", "Confirmed", "Processed"}
ASSUME Keeps \in {"All", "Queue", "Nothing"}

None == 99      \* larger than each frame
Frames == 0..MaxFrame

VARIABLES
    got,        \* the liar's inputs that each machine has, up to this frame
    told,       \* what each machine told the others about that
    read,       \* the game has read every frame up to this one, and it was right
    wrong,      \* the state is wrong from this frame on
    due,        \* the slot's queue knows of a wrong frame
    redo,       \* the session simulates again from here
    queue,      \* the frames up to the cut for which the slot's queue has the input
    kept,       \* the same for what a reopen kept
    first,      \* the joiner's first frame at the last reopen: before it, only `kept` counts
    heard,      \* the machines that know that the host removed the player
    reopened,
    liarAnswered,
    hostFrame,  \* the newest frame that the host saved
    phase,      \* "none", "open", "captured", "joined"
    served,     \* S of the newest serve
    laterCut,
    lost        \* a machine needed an input that it no longer had

inputs == <<got, told>>
game == <<read, wrong, due, redo>>
slot == <<queue, kept, first>>
join == <<reopened, liarAnswered, phase, served>>
rest == <<hostFrame, heard, laterCut>>
vars == <<inputs, game, slot, join, rest, lost>>

Min(S) == CHOOSE x \in S: \A y \in S: x <= y

\* The newest frame whose inputs this machine has and knows everybody to have.
Confirmed(p) == Min({got[p]} \cup {told[q] : q \in Machines})

Init ==
    /\ got = [p \in Machines |-> 0]
    /\ told = got
    /\ read = got
    /\ wrong \in {w \in [Machines -> 1..Cut \cup {None}]: \A p \in Machines \ Behind: w[p] = None}
    /\ due = wrong
    /\ redo = [p \in Machines |-> None]
    /\ queue = [p \in Machines |-> 0..Cut]
    /\ kept = [p \in Machines |-> {}]
    /\ first = [p \in Machines |-> 0]
    /\ heard = {Host}
    /\ reopened = [p \in Machines |-> FALSE]
    /\ liarAnswered = FALSE
    /\ hostFrame \in 1..Window
    /\ phase = "none"
    /\ served = 0
    /\ laterCut = 0
    /\ lost = FALSE

----------------------------------------------------------------------------
(* The liar's inputs. Loss and delay are steps that come late.             *)

Receive(p) ==
    /\ got[p] < MaxFrame
    /\ \/ p \notin Victims
       \/ /\ \E q \in Machines \ {p}: got[q] > got[p]
          /\ p # Host \/ phase # "open" \/ HostAsks
    /\ got' = [got EXCEPT ![p] = @ + 1]
    /\ UNCHANGED <<told, game, slot, join, rest, lost>>

Tell(p) ==
    /\ told[p] # got[p]
    /\ told' = [told EXCEPT ![p] = got[p]]
    /\ UNCHANGED <<got, game, slot, join, rest, lost>>

\* The report travels with the inputs of the host, and a waiting host has no new ones.
Hear(p) ==
    /\ p \notin heard /\ (phase = "none" \/ HostReports)
    /\ heard' = heard \cup {p}
    /\ UNCHANGED <<inputs, game, slot, join, hostFrame, laterCut, lost>>

\* Whether the machine knows what the slot shows in this frame, up to the cut.
Known(p, f) == IF f < first[p] THEN f \in kept[p] ELSE f \in queue[p]

\* The first frame that has to be simulated again: a new input of the liar was predicted wrongly, or
\* the slot has a correction to make.
From(p) == Min({due[p], redo[p]} \cup (IF got[p] > read[p] THEN {read[p] + 1} ELSE {}))

Process(p) ==
    /\ From(p) # None
    /\ IF \A f \in From(p)..Cut: Known(p, f)
       THEN /\ read' = [read EXCEPT ![p] = Confirmed(p)]
            /\ wrong' = [wrong EXCEPT ![p] = IF From(p) <= @ THEN None ELSE @]
            /\ due' = [due EXCEPT ![p] = None]
            /\ redo' = [redo EXCEPT ![p] = None]
            /\ UNCHANGED lost
       ELSE /\ lost' = TRUE
            /\ UNCHANGED game
    /\ UNCHANGED <<inputs, slot, join, rest>>

----------------------------------------------------------------------------
(* The join.                                                               *)

Advance ==
    /\ phase \in {"none", "joined"}
    /\ hostFrame + 1 < MaxFrame /\ hostFrame < Confirmed(Host) + Window
    /\ hostFrame' = hostFrame + 1
    /\ UNCHANGED <<inputs, game, slot, join, heard, laterCut, lost>>

Open ==
    /\ phase = "none" /\ hostFrame > served
    /\ HostWaits => hostFrame >= Cut /\ hostFrame >= laterCut
    /\ phase' = "open" /\ served' = hostFrame
    /\ UNCHANGED <<inputs, game, slot, reopened, liarAnswered, rest, lost>>

MayReopen(p) ==
    CASE MayReopenWhen = "Always" -> TRUE
      [] MayReopenWhen = "Confirmed" -> Confirmed(p) >= Cut
      [] MayReopenWhen = "Processed" -> read[p] >= Cut /\ From(p) > Cut

\* As `set_reactivation_floor` does it: from the cut down to the first frame that is unknown.
History(p) ==
    CASE Keeps = "All" -> {f \in 0..Cut: \A g \in f..Cut: Known(p, g)}
      [] Keeps = "Queue" -> queue[p]
      [] Keeps = "Nothing" -> {}

\* The slot is live from F on, so what was simulated there is wrong too.
ReopenSlot(p) ==
    LET F == served + 1
    IN  /\ reopened' = [reopened EXCEPT ![p] = TRUE]
        /\ kept' = [kept EXCEPT ![p] = History(p)]
        /\ queue' = [queue EXCEPT ![p] = {}]
        /\ first' = [first EXCEPT ![p] = F]
        /\ due' = [due EXCEPT ![p] = None]
        /\ redo' = [redo EXCEPT ![p] = Min({@, F} \cup (IF KeepsDue THEN {due[p]} ELSE {}))]
        /\ wrong' = [wrong EXCEPT ![p] = Min({@, F})]
        /\ UNCHANGED read

Reopen(p) ==
    /\ p # Host /\ p \notin Unreached /\ phase \in {"open", "captured"} /\ ~reopened[p]
    /\ served + 1 > Cut /\ p \in heard /\ MayReopen(p)
    /\ ReopenSlot(p)
    /\ UNCHANGED <<inputs, liarAnswered, phase, served, rest, lost>>

LiarAnswer ==
    /\ LiarAnswers /\ phase \in {"open", "captured"} /\ ~liarAnswered
    /\ liarAnswered' = TRUE
    /\ UNCHANGED <<inputs, game, slot, reopened, phase, served, rest, lost>>

\* The snapshot holds final and correct states only, and no slot that is frozen after its frame.
Capture ==
    /\ phase = "open"
    /\ Confirmed(Host) >= served /\ served >= Cut /\ served >= laterCut
    /\ From(Host) > served
    /\ phase' = "captured"
    /\ UNCHANGED <<inputs, game, slot, reopened, liarAnswered, served, rest, lost>>

Silent == {p \in Machines \ {Host}: ~reopened[p]} \cup (IF liarAnswered THEN {} ELSE {"liar"})

Commit ==
    /\ phase = "captured" /\ MayReopen(Host)
    /\ Silent = {} \/ (GoesAhead /\ \E p \in Silent: Silent = {p})
    /\ phase' = "joined"
    /\ ReopenSlot(Host)
    /\ UNCHANGED <<inputs, liarAnswered, served, rest, lost>>

\* The survivors freeze the slot again. The queue stays empty.
End ==
    /\ phase' = "none"
    /\ reopened' = [p \in Machines |-> FALSE]
    /\ liarAnswered' = FALSE

\* The snapshot names the members, so a removal after the capture ends the serve. The model must have
\* a frame left for the next one.
Crash ==
    /\ laterCut = 0 /\ phase # "joined" /\ hostFrame + 1 < MaxFrame
    /\ \E c \in LaterCuts: laterCut' = c
    /\ IF phase = "captured" THEN End ELSE UNCHANGED <<phase, reopened, liarAnswered>>
    /\ UNCHANGED <<inputs, game, slot, hostFrame, heard, served, lost>>

EndHopeless ==
    /\ EndsHopeless /\ phase = "open" /\ (served < Cut \/ served < laterCut)
    /\ End
    /\ UNCHANGED <<inputs, game, slot, served, rest, lost>>

Next ==
    \/ \E p \in Machines: Receive(p) \/ Tell(p) \/ Hear(p) \/ Process(p) \/ Reopen(p)
    \/ Advance \/ Open \/ LiarAnswer \/ Capture \/ Commit \/ Crash \/ EndHopeless

\* Everything but a crash happens at some time. The model has no timeout: it would end each serve that
\* hangs, but only after ten seconds in which nobody plays.
Fairness ==
    /\ \A p \in Machines: /\ WF_vars(Receive(p)) /\ WF_vars(Tell(p)) /\ WF_vars(Hear(p))
                          /\ WF_vars(Process(p)) /\ WF_vars(Reopen(p))
    /\ WF_vars(Advance) /\ WF_vars(Open) /\ WF_vars(LiarAnswer)
    /\ WF_vars(Capture) /\ WF_vars(Commit) /\ WF_vars(EndHopeless)

SafetySpec == Init /\ [][Next]_vars

Spec == SafetySpec /\ Fairness

----------------------------------------------------------------------------

TypeOK ==
    /\ got \in [Machines -> Frames] /\ told \in [Machines -> Frames] /\ read \in [Machines -> Frames]
    /\ \A f \in {wrong, due, redo}: f \in [Machines -> Frames \cup {None}]
    /\ queue \in [Machines -> SUBSET Frames] /\ kept \in [Machines -> SUBSET Frames]
    /\ first \in [Machines -> Frames] /\ heard \subseteq Machines
    /\ reopened \in [Machines -> BOOLEAN] /\ liarAnswered \in BOOLEAN /\ lost \in BOOLEAN
    /\ hostFrame \in Frames /\ served \in Frames
    /\ phase \in {"none", "open", "captured", "joined"} /\ laterCut \in LaterCuts \cup {0}

\* No machine ever needs an input that it no longer has. Otherwise its session fails, or the game
\* cannot read a frame that is final.
NothingIsMissing == ~lost

\* A wrong state is always due for a correction. Otherwise the players silently differ.
NoWrongStateStays == \A p \in Machines: wrong[p] # None => From(p) <= wrong[p]

\* A machine that has not reopened the slot goes on with the old input, the others with the joiner's.
EverybodyReopened == phase = "joined" => \A p \in Machines: reopened[p]

\* The join ends well, although nobody waits for a timeout.
TheJoinerGetsIn == <>(phase = "joined")

\* For the witness: another player crashes only after everybody has reopened the slot once, and its
\* removal ends that serve.
CrashesAfterAReopen ==
    laterCut' # laterCut => served < laterCut' /\ \A p \in Machines \ {Host}: reopened[p]

WitnessSpec == Init /\ [][Next /\ CrashesAfterAReopen]_vars

\* For the witness: so a slot that is open in a serve after that has been reopened a second time. A
\* machine can still need a frame from before the cut then. Otherwise the rest would not say much.
NobodyNeedsTheHistoryTwice ==
    \A p \in Machines \ {Host}:
        ~(/\ reopened[p] /\ laterCut # 0 /\ served >= laterCut
          /\ kept[p] # {} /\ From(p) <= Cut)
====
