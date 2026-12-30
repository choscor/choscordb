---- MODULE StoreSession ----
EXTENDS Naturals, TLC

CONSTANT MaxRuns

Modes == {"Own", "OnDemand"}
States == {"Empty", "Connecting", "Ready", "Working", "Stopping", "Lost", "Closed"}
Events == {"Start", "Connected", "ConnectFail", "Done", "StoreLost", "Interrupt",
           "Stopped", "StopFail", "Close"}
Busy(s) == s \in {"Connecting", "Working", "Stopping"}
WithoutStore(m) == IF m = "Own" THEN "Lost" ELSE "Empty"

Illegal == "Illegal"
Step(m, s, e) ==
    CASE e = "Start" /\ s = "Empty" /\ m = "OnDemand" -> "Connecting"
      [] e = "Start" /\ s = "Ready" -> "Working"
      [] e = "Connected" /\ s = "Connecting" -> "Working"
      [] e = "ConnectFail" /\ s = "Connecting" -> "Empty"
      [] e = "Interrupt" /\ s = "Connecting" -> "Empty"
      [] e = "Interrupt" /\ s = "Working" -> "Stopping"
      [] e = "Done" /\ s = "Working" -> "Ready"
      [] e = "StoreLost" /\ s = "Working" -> WithoutStore(m)
      [] e = "Stopped" /\ s = "Stopping" -> "Ready"
      [] e = "StopFail" /\ s = "Stopping" -> WithoutStore(m)
      [] e = "Close" /\ s \in {"Empty", "Ready", "Lost"} -> "Closed"
      [] OTHER -> Illegal
Allowed(m, s, e) == Step(m, s, e) # Illegal
Transitions ==
    {<<m, s, e, Step(m, s, e)>> :
        <<m, s, e>> \in {p \in Modes \X States \X Events : Allowed(p[1], p[2], p[3])}}

VARIABLES mode, state, run, owner, connection, server, cancelled, closing, report
vars == <<mode, state, run, owner, connection, server, cancelled, closing, report>>

Runs == 1..MaxRuns
Reports == {"None", "Done", "Failed", "Refused", "Interrupted", "Lost", "Unconfirmed"}
Statements == [run : Runs, on : 1..(MaxRuns + 1)]

TypeOK ==
    /\ mode \in Modes /\ state \in States
    /\ run \in 0..MaxRuns /\ owner \in 0..MaxRuns
    /\ connection \in 0..(MaxRuns + 1)
    /\ server \subseteq Statements
    /\ cancelled \subseteq Runs
    /\ closing \in BOOLEAN
    /\ report \in [Runs -> Reports]
Init ==
    /\ mode \in Modes
    /\ state = IF mode = "Own" THEN "Ready" ELSE "Empty"
    /\ connection = IF mode = "Own" THEN 1 ELSE 0
    /\ run = 0 /\ owner = 0 /\ server = {} /\ cancelled = {} /\ closing = FALSE
    /\ report = [r \in Runs |-> "None"]

Fire(e) == Allowed(mode, state, e) /\ state' = Step(mode, state, e)
Statement(r, on) == [run |-> r, on |-> on]
Interrupted == closing \/ owner \in cancelled
End(result) == owner' = 0 /\ report' = [report EXCEPT ![owner] = result]

Start ==
    /\ owner = 0 /\ run < MaxRuns
    /\ Fire("Start")
    /\ run' = run + 1 /\ owner' = run + 1
    /\ server' = IF state = "Ready" THEN server \cup {Statement(run + 1, connection)} ELSE server
    /\ UNCHANGED <<mode, connection, cancelled, closing, report>>
Refuse ==
    /\ owner = 0 /\ run < MaxRuns
    /\ ~Allowed(mode, state, "Start")
    /\ run' = run + 1
    /\ report' = [report EXCEPT ![run + 1] = "Refused"]
    /\ UNCHANGED <<mode, state, owner, connection, server, cancelled, closing>>
Cancel ==
    /\ \E r \in 1..run : report[r] = "None" /\ cancelled' = cancelled \cup {r}
    /\ UNCHANGED <<mode, state, run, owner, connection, server, closing, report>>
Connected ==
    /\ ~Interrupted
    /\ Fire("Connected")
    /\ connection' = connection + 1
    /\ server' = server \cup {Statement(owner, connection + 1)}
    /\ UNCHANGED <<mode, run, owner, cancelled, closing, report>>
ConnectFail ==
    /\ ~Interrupted
    /\ Fire("ConnectFail")
    /\ End("Failed")
    /\ UNCHANGED <<mode, run, connection, server, cancelled, closing>>
Done ==
    /\ ~Interrupted
    /\ Fire("Done")
    /\ \E result \in {"Done", "Failed"} : End(result)
    /\ server' = server \ {Statement(owner, connection)}
    /\ UNCHANGED <<mode, run, connection, cancelled, closing>>
StoreLost ==
    /\ ~Interrupted
    /\ Fire("StoreLost")
    /\ End("Lost")
    /\ UNCHANGED <<mode, run, connection, server, cancelled, closing>>
Interrupt ==
    /\ Interrupted
    /\ Fire("Interrupt")
    /\ IF state = "Connecting" THEN End("Interrupted") ELSE UNCHANGED <<owner, report>>
    /\ UNCHANGED <<mode, run, connection, server, cancelled, closing>>
Stopped ==
    /\ Fire("Stopped")
    /\ End("Interrupted")
    /\ server' = server \ {Statement(owner, connection)}
    /\ UNCHANGED <<mode, run, connection, cancelled, closing>>
StopFail ==
    /\ Fire("StopFail")
    /\ End("Unconfirmed")
    /\ UNCHANGED <<mode, run, connection, server, cancelled, closing>>
ServerEnds ==
    /\ \E s \in server : s.run # owner /\ server' = server \ {s}
    /\ UNCHANGED <<mode, state, run, owner, connection, cancelled, closing, report>>
RequestClose ==
    /\ ~closing /\ closing' = TRUE
    /\ UNCHANGED <<mode, state, run, owner, connection, server, cancelled, report>>
Close ==
    /\ closing /\ owner = 0
    /\ Fire("Close")
    /\ UNCHANGED <<mode, run, owner, connection, server, cancelled, closing, report>>

Next ==
    \/ Start \/ Refuse \/ Cancel \/ Connected \/ ConnectFail \/ Done \/ StoreLost
    \/ Interrupt \/ Stopped \/ StopFail \/ ServerEnds \/ RequestClose \/ Close
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Interrupt) /\ WF_vars(Stopped \/ StopFail) /\ WF_vars(Close)

BusyHasOneRun == Busy(state) <=> owner # 0
ACancelledRunNeverSucceeds == \A r \in cancelled : report[r] # "Done"
OneStatementPerConnection ==
    state \in {"Ready", "Working"} =>
        \A s \in server : s.on = connection => s.run = owner
AStatementThatCanStillRunIsReported ==
    \A s \in server : s.run # owner => report[s.run] \in {"Lost", "Unconfirmed"}
AnOwnSessionNeverConnectsAgain == mode = "Own" => connection = 1
ClosedStaysClosed == [][state = "Closed" => state' = "Closed"]_vars
AReportIsFinal == [][\A r \in Runs : report[r] # "None" => report'[r] = report[r]]_vars
ACancelledRunEnds == \A r \in Runs : (r \in cancelled) ~> (report[r] # "None")
CloseEnds == closing ~> (state = "Closed")
====
