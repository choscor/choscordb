---- MODULE Pin ----
EXTENDS Naturals, TLC

States == {"Idle", "Connecting", "Locating", "Shown", "Failed"}
Events == {"Open", "NavigatorReady", "Found", "ObjectMissing", "LookupFailed",
           "ConnectionLost", "Close"}
Working == {"Connecting", "Locating"}
Failures == {"ObjectMissing", "LookupFailed", "ConnectionLost"}
Results == {"NavigatorReady", "Found"} \cup Failures

Illegal == "Illegal"
Step(s, e) ==
    CASE e = "Open" /\ s \notin Working -> "Connecting"
      [] e = "NavigatorReady" /\ s = "Connecting" -> "Locating"
      [] e = "Found" /\ s = "Locating" -> "Shown"
      [] e \in {"ObjectMissing", "LookupFailed"} /\ s = "Locating" -> "Failed"
      [] e = "ConnectionLost" /\ s \in Working -> "Failed"
      [] e = "Close" -> "Idle"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

Busy(s) == s \in Working
Tone(s) == IF s = "Failed" THEN "Error" ELSE "Neutral"
Presentation == {<<s, Tone(s), Busy(s), "None", "Unchanged", FALSE>> : s \in States}

VARIABLES state, failing
vars == <<state, failing>>
TypeOK == state \in States /\ failing \in BOOLEAN
Init == state = "Idle" /\ failing = FALSE
Fire(e) ==
    /\ Allowed(state, e)
    /\ state' = Step(state, e)
    /\ failing' = IF e \in Failures THEN TRUE
                  ELSE IF e \in {"Open", "Close"} THEN FALSE ELSE failing
Next == \E e \in Events : Fire(e)
Settle == Busy(state) /\ \E e \in Results : Fire(e)
Spec == Init /\ [][Next]_vars /\ WF_vars(Settle)

BusyNeutral == Busy(state) => Tone(state) = "Neutral"
FailureNeverSucceeds == failing => state = "Failed"
ShownNeedsLookup == [][state' = "Shown" => state = "Locating"]_vars
ConnectingEnds == state = "Connecting" ~> state # "Connecting"
LocatingEnds == state = "Locating" ~> state # "Locating"
====
