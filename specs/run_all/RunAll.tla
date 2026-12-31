---- MODULE RunAll ----
EXTENDS Naturals, TLC

CONSTANTS Statements, MaxRuns, MaxResults

States == {"Idle", "Running", "Reading", "Stopping"}
Events == {"Start", "MoreRows", "NextResult", "Succeeded", "Failed", "StopRequested", "Interrupted"}
Queues == {"Waiting", "Last"}
Policies == {"StopOnError", "ContinueOnError"}

Illegal == <<"Illegal", "Illegal">>
End(q) == <<"Idle", IF q = "Waiting" THEN "EndEarly" ELSE "End">>
Advance(q) == IF q = "Waiting" THEN <<"Running", "Submit">> ELSE <<"Idle", "End">>
Move(s, e, q, p) ==
    CASE e = "Start" -> IF s = "Idle" /\ q = "Waiting" THEN Advance(q) ELSE Illegal
      [] s = "Idle" /\ e = "NextResult" -> <<"Running", "OpenNextResult">>
      [] s = "Idle" /\ e \notin {"Start", "NextResult"} -> <<"Idle", "None">>
      [] s = "Stopping" /\ e = "StopRequested" -> <<"Stopping", "None">>
      [] s = "Stopping" /\ e \notin {"Start", "StopRequested"} -> End(q)
      [] s = "Running" /\ e = "MoreRows" ->
            IF q = "Waiting" THEN <<"Reading", "ReadRest">> ELSE <<"Idle", "End">>
      [] s = "Reading" /\ e = "MoreRows" -> <<"Reading", "None">>
      [] s \in {"Running", "Reading"} /\ e = "NextResult" -> <<"Running", "OpenNextResult">>
      [] s \in {"Running", "Reading"} /\ e = "Succeeded" -> Advance(q)
      [] s \in {"Running", "Reading"} /\ e = "Failed" ->
            IF p = "StopOnError" THEN End(q) ELSE Advance(q)
      [] s \in {"Running", "Reading"} /\ e = "StopRequested" -> <<"Stopping", "None">>
      [] s \in {"Running", "Reading"} /\ e = "Interrupted" -> End(q)
      [] OTHER -> Illegal
Legal == {x \in States \X Events \X Queues \X Policies : Move(x[1], x[2], x[3], x[4]) # Illegal}
Transitions ==
    {LET m == Move(x[1], x[2], x[3], x[4]) IN <<x[1], x[2], x[3], x[4], m[1], m[2]>> : x \in Legal}

VARIABLES state, policy, submitted, settled, failed, engine, results, runs, told, stopped
vars == <<state, policy, submitted, settled, failed, engine, results, runs, told, stopped>>

All == 1..Statements
Queue == IF ~told /\ submitted < Statements THEN "Waiting" ELSE "Last"

TypeOK ==
    /\ state \in States /\ policy \in Policies
    /\ submitted \in 0..Statements
    /\ settled \subseteq All /\ failed \subseteq All
    /\ engine \in {"None", "Running", "Paused", "Reading"}
    /\ results \in 0..MaxResults /\ runs \in 0..MaxRuns
    /\ told \in BOOLEAN /\ stopped \in BOOLEAN

Init ==
    /\ state = "Idle" /\ policy \in Policies /\ submitted = 0
    /\ settled = {} /\ failed = {} /\ engine = "None"
    /\ results = 0 /\ runs = 0 /\ told = FALSE /\ stopped = FALSE

Start ==
    LET move == Move(state, "Start", "Waiting", policy) IN
    /\ runs < MaxRuns /\ move # Illegal
    /\ state' = move[1] /\ submitted' = 1 /\ engine' = "Running"
    /\ settled' = {} /\ failed' = {} /\ results' = 0 /\ runs' = runs + 1
    /\ told' = FALSE /\ stopped' = FALSE
    /\ policy' \in Policies

Report(event, after) ==
    LET move == Move(state, event, Queue, policy) IN
    /\ move # Illegal
    /\ state' = move[1]
    /\ submitted' = IF move[2] = "Submit" THEN submitted + 1 ELSE submitted
    /\ results' = CASE move[2] = "Submit" -> 0
                    [] move[2] = "OpenNextResult" -> results + 1
                    [] OTHER -> results
    /\ engine' = CASE move[2] \in {"Submit", "OpenNextResult"} -> "Running"
                   [] move[2] = "ReadRest" -> "Reading"
                   [] OTHER -> after
    /\ told' = (told \/ move[2] = "EndEarly")
    /\ UNCHANGED <<policy, runs>>
Settle == settled' = settled \cup {submitted}

PageWithMoreRows ==
    /\ engine = "Running" /\ Report("MoreRows", "Paused")
    /\ Settle /\ UNCHANGED <<failed, stopped>>
StatementSucceeds ==
    /\ engine \in {"Running", "Reading"} /\ Report("Succeeded", "None")
    /\ Settle /\ UNCHANGED <<failed, stopped>>
ResultSetEnds ==
    /\ engine \in {"Running", "Reading"} /\ results < MaxResults
    /\ Report("NextResult", "None")
    /\ Settle /\ UNCHANGED <<failed, stopped>>
StatementFails ==
    /\ engine \in {"Running", "Reading"} /\ Report("Failed", "None")
    /\ Settle /\ failed' = failed \cup {submitted} /\ UNCHANGED stopped
UserReadsTheLastResult ==
    /\ engine = "Paused" /\ state = "Idle"
    /\ \/ Report("Succeeded", "None")
       \/ results < MaxResults /\ Report("NextResult", "None")
    /\ stopped' = FALSE /\ UNCHANGED <<settled, failed>>
UserStops ==
    /\ state # "Idle" /\ ~stopped /\ Report("StopRequested", engine)
    /\ stopped' = TRUE /\ UNCHANGED <<settled, failed>>
ConnectionEnds ==
    /\ state # "Idle" /\ Report("Interrupted", "None")
    /\ Settle /\ UNCHANGED <<failed, stopped>>

Engine == PageWithMoreRows \/ StatementSucceeds \/ ResultSetEnds \/ StatementFails
Next == Start \/ Engine \/ UserReadsTheLastResult \/ UserStops \/ ConnectionEnds
Spec == Init /\ [][Next]_vars /\ WF_vars(Engine)

EachStatementRunsOrIsReported == state = "Idle" /\ runs > 0 => settled = All \/ told
AWholeRunIsNotReportedAsStopped == told => settled # All
StatementsRunInOrder == settled = 1..submitted \/ settled = 1..(submitted - 1)
ARunWaitsOnTheEngine == state # "Idle" => engine \in {"Running", "Reading"}
AFailureStopsTheRun == policy = "StopOnError" => \A i \in failed : submitted = i
ARunningScriptIsNotReplaced == [][state # "Idle" => runs' = runs]_vars
NothingStartsAfterAStop == [][stopped /\ state # "Idle" => submitted' = submitted /\ results' = results]_vars
EveryRunEnds == (state # "Idle") ~> (state = "Idle")
====
