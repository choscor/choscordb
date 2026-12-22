---- MODULE Panel ----
EXTENDS Naturals, TLC

States == {"Idle", "Loading", "Ready", "Empty", "NoMatch", "Failed", "Disconnected",
           "Incomplete", "Unsupported"}
Events == {"Load", "LoadedRows", "LoadedNone", "LoadedPartial", "LoadUnsupported",
           "LoadFailed", "FilterMatched", "FilterMissed", "Disconnect"}
Results == {"LoadedRows", "LoadedNone", "LoadedPartial", "LoadUnsupported", "LoadFailed"}
Outcome == [LoadedRows |-> "Ready", LoadedNone |-> "Empty", LoadedPartial |-> "Incomplete",
            LoadUnsupported |-> "Unsupported", LoadFailed |-> "Failed"]

Illegal == "Illegal"
Step(s, e) ==
    CASE e = "Load" -> "Loading"
      [] e \in Results /\ s = "Loading" -> Outcome[e]
      [] e = "FilterMatched" /\ s = "NoMatch" -> "Ready"
      [] e = "FilterMatched" /\ s # "NoMatch" -> s
      [] e = "FilterMissed" /\ s = "Ready" -> "NoMatch"
      [] e = "FilterMissed" /\ s # "Ready" -> s
      [] e = "Disconnect" /\ s = "Failed" -> "Failed"
      [] e = "Disconnect" /\ s # "Failed" -> "Disconnected"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

Busy(s) == s = "Loading"
Tone(s) == CASE s = "Failed" -> "Error"
             [] s \in {"Ready", "Empty"} -> "Success"
             [] OTHER -> "Neutral"
Body(s) == CASE s \in {"Ready", "Incomplete"} -> "Content"
             [] s \in {"Empty", "Unsupported", "Disconnected"} -> "Empty"
             [] s = "NoMatch" -> "NoMatch"
             [] s = "Failed" -> "FailedPlaceholder"
             [] OTHER -> "None"
Toast(s) == FALSE
Presentation == {<<s, Tone(s), Busy(s), Body(s), "Unchanged", Toast(s)>> : s \in States}

\* A screen that has no event stream reports facts. `settle` in panel_machine.rs picks one state.
Facts == [failed : BOOLEAN, work : BOOLEAN, loaded : BOOLEAN, rows : BOOLEAN,
          filtered : BOOLEAN, disconnected : BOOLEAN]
Settle(f) == CASE f.failed -> "Failed"
               [] ~f.failed /\ f.work -> "Loading"
               [] ~f.failed /\ ~f.work /\ f.disconnected -> "Disconnected"
               [] ~f.failed /\ ~f.work /\ ~f.disconnected /\ ~f.loaded -> "Idle"
               [] ~f.failed /\ ~f.work /\ ~f.disconnected /\ f.loaded /\ f.rows -> "Ready"
               [] ~f.failed /\ ~f.work /\ ~f.disconnected /\ f.loaded /\ ~f.rows /\ f.filtered
                    -> "NoMatch"
               [] OTHER -> "Empty"
Settlements == {<<f.failed, f.work, f.loaded, f.rows, f.filtered, f.disconnected, Settle(f)>> :
                f \in Facts}

VARIABLES state, failed
vars == <<state, failed>>

TypeOK == state \in States /\ failed \in BOOLEAN
Init == state = "Idle" /\ failed = FALSE
Fire(e) ==
    /\ Allowed(state, e)
    /\ state' = Step(state, e)
    /\ failed' = IF e = "LoadFailed" THEN TRUE ELSE IF e = "Load" THEN FALSE ELSE failed
Next == \E e \in Events : Fire(e)
Finish == \E e \in Results : Fire(e)
Spec == Init /\ [][Next]_vars /\ WF_vars(Finish)

EmptyNeverFailed == ~(Body(state) = "Empty" /\ Tone(state) = "Error")
BusyNeutral == Busy(state) => Tone(state) = "Neutral"
FailureNeverShowsEmpty == failed => state = "Failed" /\ Body(state) = "FailedPlaceholder"
OutcomeHasOneLocation == ~Toast(state)
NoMatchIsNotEmpty == state = "NoMatch" => Body(state) # "Empty"
FactsShowEachFailure == \A f \in Facts : f.failed <=> Settle(f) = "Failed"
FactsAreBusyOnlyForWork == \A f \in Facts : Busy(Settle(f)) => f.work
FactsShowEmptyOnlyAfterALoad ==
    \A f \in Facts : Settle(f) \in {"Empty", "NoMatch"} =>
        f.loaded /\ ~f.rows /\ ~f.failed /\ ~f.work /\ ~f.disconnected
FactsNameTheFilter == \A f \in Facts : Settle(f) = "NoMatch" => f.filtered
LoadingEnds == state = "Loading" ~> state # "Loading"
====
