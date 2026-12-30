---- MODULE Plan ----
EXTENDS Naturals, Sequences, TLC

CONSTANT Runs

States == {"Closed", "Estimating", "Estimated", "Unplanned", "Measuring", "Stopping",
           "Measured", "Stopped", "Failed", "Lost"}
Events == {"Open", "Planned", "PlanFailed", "Measure", "Finish", "Fail", "Stop",
           "Disconnect", "Close"}
Settled == {"Estimated", "Measured", "Stopped", "Failed"}
Busy(s) == s \in {"Estimating", "Measuring", "Stopping"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Closed" /\ e = "Open" -> "Estimating"
      [] s = "Estimating" /\ e = "Planned" -> "Estimated"
      [] s = "Estimating" /\ e = "PlanFailed" -> "Unplanned"
      [] s \in Settled /\ e = "Measure" -> "Measuring"
      [] s = "Measuring" /\ e = "Finish" -> "Measured"
      [] s = "Measuring" /\ e = "Fail" -> "Failed"
      [] s = "Measuring" /\ e = "Stop" -> "Stopping"
      [] s = "Stopping" /\ e \in {"Finish", "Fail"} -> "Stopped"
      [] (Busy(s) \/ s \in Settled) /\ e = "Disconnect" -> "Lost"
      [] s # "Closed" /\ e = "Close" -> "Closed"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

Tone(s) == IF s \in {"Unplanned", "Failed", "Lost"} THEN "Error" ELSE "Neutral"
Body(s) == CASE s \in {"Closed", "Estimating"} -> "None"
             [] s = "Unplanned" -> "Empty"
             [] OTHER -> "Content"
Presentation == {<<s, Tone(s), Busy(s), Body(s), "Unchanged", FALSE>> : s \in States}

Levels == {"Silent", "ConfirmWrites", "ConfirmAll", "ReadOnly"}
Kinds == {"Read", "Write"}
Gate(l, k) == CASE k = "Write" -> "Reject"
                [] l = "ConfirmAll" -> "Confirm"
                [] OTHER -> "Run"
Gates == {<<l, k, Gate(l, k)>> : <<l, k>> \in Levels \X Kinds}

VARIABLES phase, level, kind, token, requests, queue, running, stopped, replies, changed,
          connected
vars == <<phase, level, kind, token, requests, queue, running, stopped, replies, changed,
          connected>>
server == <<queue, running, replies, changed, connected>>

Tokens == 1..Runs
NoRequest == [kind |-> "Read", consent |-> TRUE]

TypeOK ==
    /\ phase \in States /\ level \in Levels /\ kind \in Kinds
    /\ token \in 0..Runs /\ requests \in [Tokens -> [kind : Kinds, consent : BOOLEAN]]
    /\ queue \in Seq(Tokens) /\ running \in 0..Runs
    /\ stopped \in SUBSET Tokens /\ replies \in Seq(Tokens \X {"Finish", "Fail"})
    /\ changed \in BOOLEAN /\ connected \in BOOLEAN
Init ==
    /\ phase = "Closed" /\ level \in Levels /\ kind = "Read"
    /\ token = 0 /\ requests = [t \in Tokens |-> NoRequest]
    /\ queue = <<>> /\ running = 0 /\ stopped = {} /\ replies = <<>>
    /\ changed = FALSE /\ connected = TRUE

Fire(e) == Allowed(phase, e) /\ phase' = Step(phase, e)

OpenSheet ==
    /\ connected /\ Fire("Open") /\ kind' \in Kinds
    /\ UNCHANGED <<level, token, requests, stopped, server>>
Estimate ==
    /\ connected /\ queue = <<>> /\ running = 0
    /\ (Fire("Planned") \/ Fire("PlanFailed"))
    /\ UNCHANGED <<level, kind, token, requests, stopped, server>>

Permitted(consent) == Gate(level, kind) = "Run" \/ (Gate(level, kind) = "Confirm" /\ consent)
Measure ==
    /\ connected /\ token < Runs /\ Allowed(phase, "Measure")
    /\ \E consent \in BOOLEAN :
        IF Permitted(consent)
        THEN /\ Fire("Measure") /\ token' = token + 1
             /\ requests' = [requests EXCEPT ![token + 1] = [kind |-> kind, consent |-> consent]]
             /\ queue' = Append(queue, token + 1)
        ELSE /\ phase' = Step(Step(phase, "Measure"), "Fail")
             /\ UNCHANGED <<token, requests, queue>>
    /\ UNCHANGED <<level, kind, running, stopped, replies, changed, connected>>
Stop ==
    /\ Fire("Stop") /\ stopped' = stopped \cup {token}
    /\ UNCHANGED <<level, kind, token, requests, server>>
CloseSheet ==
    /\ Fire("Close")
    /\ stopped' = IF phase \in {"Measuring", "Stopping"} THEN stopped \cup {token} ELSE stopped
    /\ UNCHANGED <<level, kind, token, requests, server>>

Begin ==
    /\ connected /\ running = 0 /\ queue # <<>>
    /\ queue' = Tail(queue)
    /\ IF Head(queue) \in stopped
       THEN replies' = Append(replies, <<Head(queue), "Fail">>) /\ UNCHANGED <<running, changed>>
       ELSE /\ running' = Head(queue) /\ replies' = replies
            /\ changed' = (changed \/ requests[Head(queue)].kind = "Write")
    /\ UNCHANGED <<phase, level, kind, token, requests, stopped, connected>>
End ==
    /\ connected /\ running # 0 /\ running' = 0
    /\ \E outcome \in {"Finish", "Fail"} :
        /\ running \in stopped => outcome = "Fail"
        /\ replies' = Append(replies, <<running, outcome>>)
    /\ UNCHANGED <<phase, level, kind, token, requests, queue, stopped, changed, connected>>
EndStopped == running \in stopped /\ End
Receive ==
    /\ replies # <<>> /\ replies' = Tail(replies)
    /\ LET reply == Head(replies) IN
        IF reply[1] = token /\ phase \in {"Measuring", "Stopping"}
        THEN Fire(reply[2])
        ELSE phase' = phase
    /\ UNCHANGED <<level, kind, token, requests, queue, running, stopped, changed, connected>>
Disconnect ==
    /\ connected /\ connected' = FALSE /\ queue' = <<>> /\ running' = 0
    /\ UNCHANGED <<phase, level, kind, token, requests, stopped, replies, changed>>
NoticeLoss ==
    /\ ~connected /\ replies = <<>> /\ Fire("Disconnect")
    /\ UNCHANGED <<level, kind, token, requests, stopped, server>>

Next ==
    \/ OpenSheet \/ Estimate \/ Measure \/ Stop \/ CloseSheet
    \/ Begin \/ End \/ Receive \/ Disconnect \/ NoticeLoss
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Estimate) /\ WF_vars(Begin) /\ WF_vars(EndStopped)
    /\ WF_vars(Receive) /\ WF_vars(NoticeLoss)

OnlyAReadRuns == running # 0 => requests[running].kind = "Read"
MeasuringNeverChangesData == ~changed
ARunHasTheConsentOfItsLevel ==
    running # 0 /\ level = "ConfirmAll" => requests[running].consent
MeasuredShowsAFinishedRun == phase = "Measured" => token \notin stopped
AStoppedRunIsNeverShown == [][phase = "Stopping" => phase' # "Measured"]_vars
OnlyAnOpenSheetMeasures == running # 0 /\ running \notin stopped => phase \in {"Measuring", "Lost"}
EstimatingEnds == phase = "Estimating" ~> phase # "Estimating"
StoppingEnds == phase = "Stopping" ~> phase # "Stopping"
ALostConnectionEndsTheMeasure ==
    (phase = "Measuring" /\ ~connected) ~> phase # "Measuring"
AClosedSheetFreesTheServer == phase = "Closed" ~> (running = 0 \/ phase # "Closed")
====
