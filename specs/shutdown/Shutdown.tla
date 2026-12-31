---- MODULE Shutdown ----
EXTENDS Naturals, FiniteSets, TLC

CONSTANT Connections

States == {"Open", "Disconnecting", "Flushing", "Stopped"}
Events == {"Close", "Disconnected", "Flushed", "HistoryLost", "FlushFailed", "Discard"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Open" /\ e = "Close" -> "Disconnecting"
      [] s = "Disconnecting" /\ e = "Disconnected" -> "Flushing"
      [] s = "Flushing" /\ e = "Flushed" -> "Stopped"
      [] s = "Flushing" /\ e \in {"HistoryLost", "FlushFailed"} -> "Open"
      [] e = "Discard" -> "Stopped"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

VARIABLES state, open, unsaved, lost, reported, discarded
vars == <<state, open, unsaved, lost, reported, discarded>>

TypeOK ==
    /\ state \in States /\ open \subseteq Connections
    /\ unsaved \in BOOLEAN /\ lost \in BOOLEAN /\ reported \in BOOLEAN /\ discarded \in BOOLEAN
Init ==
    /\ state = "Open" /\ open = {} /\ unsaved = FALSE /\ lost = FALSE
    /\ reported = TRUE /\ discarded = FALSE

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)
Accepts == state = "Open"

Connect(c) ==
    /\ Accepts /\ c \notin open /\ open' = open \cup {c}
    /\ UNCHANGED <<state, unsaved, lost, reported, discarded>>
Execute ==
    /\ Accepts /\ open # {} /\ unsaved' = TRUE
    /\ UNCHANGED <<state, open, lost, reported, discarded>>
Close ==
    /\ Fire("Close")
    /\ UNCHANGED <<open, unsaved, lost, reported, discarded>>
ConnectionEnds(c) ==
    /\ c \in open /\ open' = open \ {c}
    /\ UNCHANGED <<state, unsaved, lost, reported, discarded>>
AllEnded ==
    /\ open = {} /\ Fire("Disconnected")
    /\ UNCHANGED <<open, unsaved, lost, reported, discarded>>
HistoryWriteFails ==
    /\ state \in {"Disconnecting", "Flushing"} /\ unsaved
    /\ unsaved' = FALSE /\ lost' = TRUE /\ reported' = FALSE
    /\ UNCHANGED <<state, open, discarded>>
Flush ==
    /\ state = "Flushing"
    /\ unsaved' = FALSE
    /\ IF lost
       THEN Fire("HistoryLost") /\ lost' = FALSE /\ reported' = TRUE
       ELSE Fire("Flushed") /\ UNCHANGED <<lost, reported>>
    /\ UNCHANGED <<open, discarded>>
FlushFails ==
    /\ Fire("FlushFailed")
    /\ UNCHANGED <<open, unsaved, lost, reported, discarded>>
Discard ==
    /\ Fire("Discard") /\ state # "Stopped" /\ discarded' = TRUE
    /\ UNCHANGED <<open, unsaved, lost, reported>>

EveryConnectionEnds == \E c \in Connections : state = "Disconnecting" /\ ConnectionEnds(c)
Next ==
    \/ \E c \in Connections : Connect(c) \/ ConnectionEnds(c)
    \/ Execute \/ Close \/ AllEnded \/ HistoryWriteFails \/ Flush \/ FlushFails \/ Discard
Spec == Init /\ [][Next]_vars
        /\ WF_vars(EveryConnectionEnds) /\ WF_vars(AllEnded) /\ WF_vars(Flush \/ FlushFails)

TheFlushFollowsTheLastConnection == state = "Flushing" => open = {}
ACleanCloseKeepsTheHistory == state = "Stopped" /\ ~discarded => ~unsaved /\ ~lost
LostHistoryIsReported == state = "Stopped" /\ ~discarded => reported
NoWorkStartsWhileClosing ==
    [][state # "Open" => open' \subseteq open /\ (unsaved' => unsaved)]_vars
AStoppedWorkspaceStaysStopped == [][state = "Stopped" => state' = "Stopped"]_vars
ClosingEnds == state \in {"Disconnecting", "Flushing"} ~> state \in {"Open", "Stopped"}
====
