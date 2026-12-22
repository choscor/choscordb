---- MODULE SqlFile ----
EXTENDS Naturals, FiniteSets, TLC

CONSTANT Statements

Modes == {"StopOnError", "ContinueOnError", "Transaction"}
States == {"Ready", "Beginning", "Running", "Committing", "RollingBack",
           "Finished", "Failed", "Lost", "Unknown"}
Events == {"Start", "Done", "Refused", "Stopped", "Lost"}
Ends == {"Finished", "Failed", "Lost", "Unknown"}

Illegal == "Illegal"
Step(m, s, e) ==
    CASE s = "Ready" /\ e = "Start" -> IF m = "Transaction" THEN "Beginning" ELSE "Running"
      [] s = "Running" /\ e = "Done" -> IF m = "Transaction" THEN "Committing" ELSE "Finished"
      [] s = "Running" /\ e = "Refused" ->
            (CASE m = "Transaction" -> "RollingBack"
               [] m = "ContinueOnError" -> "Running"
               [] OTHER -> "Failed")
      [] s = "Running" /\ e = "Stopped" -> IF m = "Transaction" THEN "RollingBack" ELSE "Failed"
      [] s = "Running" /\ e = "Lost" -> "Lost"
      [] m = "Transaction" /\ s = "Beginning" /\ e = "Done" -> "Running"
      [] m = "Transaction" /\ s = "Beginning" /\ e = "Refused" -> "Failed"
      [] m = "Transaction" /\ s = "Beginning" /\ e = "Stopped" -> "RollingBack"
      [] m = "Transaction" /\ s \in {"Beginning", "RollingBack"} /\ e = "Lost" -> "Lost"
      [] m = "Transaction" /\ s = "Committing" /\ e = "Done" -> "Finished"
      [] m = "Transaction" /\ s = "Committing" /\ e = "Refused" -> "RollingBack"
      [] m = "Transaction" /\ s = "Committing" /\ e = "Lost" -> "Unknown"
      [] m = "Transaction" /\ s = "RollingBack" /\ e \in {"Done", "Refused"} -> "Failed"
      [] OTHER -> Illegal
Allowed(m, s, e) == Step(m, s, e) # Illegal
Transitions ==
    {<<m, s, e, Step(m, s, e)>> :
        <<m, s, e>> \in {t \in Modes \X States \X Events : Allowed(t[1], t[2], t[3])}}

VARIABLES mode, state, next, saved, pending, refused, open, session, cancelled, closing, closed
vars == <<mode, state, next, saved, pending, refused, open, session, cancelled, closing, closed>>

All == 1..Statements

TypeOK ==
    /\ mode \in Modes /\ state \in States
    /\ next \in 1..(Statements + 1)
    /\ saved \in SUBSET All /\ pending \in SUBSET All /\ refused \in SUBSET All
    /\ open \in BOOLEAN /\ session \in {"Open", "Broken"}
    /\ cancelled \in BOOLEAN /\ closing \in BOOLEAN /\ closed \in BOOLEAN
Init ==
    /\ mode \in Modes /\ state = "Ready" /\ next = 1
    /\ saved = {} /\ pending = {} /\ refused = {}
    /\ open = FALSE /\ session = "Open"
    /\ cancelled = FALSE /\ closing = FALSE /\ closed = FALSE

Fire(e) == Allowed(mode, state, e) /\ state' = Step(mode, state, e)
Busy == state \notin Ends \cup {"Ready"}
Stop == cancelled \/ closing
Environment == <<cancelled, closing, closed>>

Start ==
    /\ state = "Ready" /\ Fire("Start")
    /\ UNCHANGED <<mode, next, saved, pending, refused, open, session, Environment>>
Cancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ UNCHANGED <<mode, state, next, saved, pending, refused, open, session, closing, closed>>
CloseConnection ==
    /\ ~closing /\ closing' = TRUE
    /\ UNCHANGED <<mode, state, next, saved, pending, refused, open, session, cancelled, closed>>
BreakSession ==
    /\ session = "Open" /\ session' = "Broken"
    /\ open' = FALSE /\ pending' = {}
    /\ UNCHANGED <<mode, state, next, saved, refused, Environment>>

Begin ==
    /\ state = "Beginning" /\ session = "Open"
    /\ \/ Fire("Done") /\ open' = TRUE
       \/ Fire("Refused") /\ open' = open
       \/ Stop /\ Fire("Stopped") /\ open' \in BOOLEAN
    /\ UNCHANGED <<mode, next, saved, pending, refused, session, Environment>>
RunStatement ==
    /\ state = "Running" /\ session = "Open" /\ next <= Statements
    /\ next' = next + 1
    /\ IF open
       THEN pending' = pending \cup {next} /\ saved' = saved
       ELSE saved' = saved \cup {next} /\ pending' = pending
    /\ UNCHANGED <<mode, state, refused, open, session, Environment>>
RefuseStatement ==
    /\ state = "Running" /\ session = "Open" /\ next <= Statements
    /\ next' = next + 1 /\ refused' = refused \cup {next}
    /\ Fire("Refused")
    /\ UNCHANGED <<mode, saved, pending, open, session, Environment>>
StopRunning ==
    /\ state = "Running" /\ session = "Open" /\ Stop
    /\ Fire("Stopped")
    /\ UNCHANGED <<mode, next, saved, pending, refused, open, session, Environment>>
EndOfFile ==
    /\ state = "Running" /\ next > Statements
    /\ Fire("Done")
    /\ UNCHANGED <<mode, next, saved, pending, refused, open, session, Environment>>
Commit ==
    /\ state = "Committing" /\ session = "Open"
    /\ \/ Fire("Done") /\ saved' = saved \cup pending /\ pending' = {} /\ open' = FALSE
       \/ Fire("Refused") /\ UNCHANGED <<saved, pending, open>>
    /\ UNCHANGED <<mode, next, refused, session, Environment>>
CommitLosesItsAnswer ==
    /\ state = "Committing" /\ session = "Open"
    /\ Fire("Lost")
    /\ saved' \in {saved, saved \cup pending} /\ pending' = {} /\ open' = FALSE
    /\ session' = "Broken"
    /\ UNCHANGED <<mode, next, refused, Environment>>
Rollback ==
    /\ state = "RollingBack" /\ session = "Open"
    /\ \/ Fire("Done") /\ pending' = {} /\ open' = FALSE
       \/ Fire("Refused") /\ UNCHANGED <<pending, open>>
    /\ UNCHANGED <<mode, next, saved, refused, session, Environment>>
NoticeLoss ==
    /\ Busy /\ session = "Broken" /\ ~(state = "Running" /\ next > Statements)
    /\ Fire("Lost")
    /\ UNCHANGED <<mode, next, saved, pending, refused, open, session, Environment>>
GiveUp ==
    /\ Busy /\ closing /\ session = "Open"
    /\ Fire("Lost")
    /\ session' = "Broken" /\ pending' = {} /\ open' = FALSE
    /\ UNCHANGED <<mode, next, saved, refused, Environment>>
CloseSession ==
    /\ state \in {"Lost", "Unknown"} /\ ~closed
    /\ closed' = TRUE
    /\ UNCHANGED <<mode, state, next, saved, pending, refused, open, session, cancelled, closing>>

Work ==
    \/ Begin \/ RunStatement \/ RefuseStatement \/ StopRunning \/ EndOfFile
    \/ Commit \/ CommitLosesItsAnswer \/ Rollback \/ NoticeLoss \/ GiveUp \/ CloseSession
Next == Start \/ Cancel \/ CloseConnection \/ BreakSession \/ Work
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Work)

FinishedMeansEachStatementHasItsResult ==
    state = "Finished" => /\ saved \cup refused = All
                          /\ (mode # "ContinueOnError" => refused = {})
AFailedTransactionSavesNothing ==
    mode = "Transaction" /\ state \in {"Failed", "Lost"} => saved = {}
ALostCommitIsReportedAsUnknown ==
    mode = "Transaction" /\ saved # {} => state \in {"Finished", "Unknown"}
OnlyALostCommitIsUnknown == state = "Unknown" => mode = "Transaction" /\ next > Statements
AnOpenTransactionBelongsToTheRun ==
    open => mode = "Transaction" /\ state \in {"Beginning", "Running", "Committing", "RollingBack", "Failed"}
NoStatementRunsAfterAnEnd == [][(state \in Ends) => (state' = state /\ next' = next /\ saved' = saved)]_vars
EveryRunEnds == <>(state \in Ends)
ALostSessionCloses == (state \in {"Lost", "Unknown"}) ~> closed
====
