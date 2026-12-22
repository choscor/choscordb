---- MODULE ProfileForm ----
EXTENDS TLC

States == {"Ready", "Loading", "Changing", "ChangingToConnect", "LoadingToConnect",
           "Testing", "Connecting"}
Events == {"Load", "Change", "ChangeToConnect", "Test", "Connect", "Stored", "Listed",
           "Finished", "Failed", "Close"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Ready" /\ e = "Load" -> "Loading"
      [] s = "Ready" /\ e = "Change" -> "Changing"
      [] s = "Ready" /\ e = "ChangeToConnect" -> "ChangingToConnect"
      [] s = "Ready" /\ e = "Test" -> "Testing"
      [] s = "Ready" /\ e = "Connect" -> "Connecting"
      [] s = "Changing" /\ e = "Stored" -> "Loading"
      [] s = "ChangingToConnect" /\ e = "Stored" -> "LoadingToConnect"
      [] s = "Loading" /\ e = "Listed" -> "Ready"
      [] s = "LoadingToConnect" /\ e = "Listed" -> "Connecting"
      [] s \in {"Testing", "Connecting"} /\ e = "Finished" -> "Ready"
      [] s # "Ready" /\ e = "Failed" -> "Ready"
      [] s \in {"Changing", "ChangingToConnect"} /\ e = "Close" -> "Changing"
      [] s \in {"Loading", "LoadingToConnect"} /\ e = "Close" -> "Loading"
      [] s \in {"Ready", "Testing", "Connecting"} /\ e = "Close" -> "Ready"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

Profiles == {"New", "Shop", "Archive"}
Request(s) ==
    CASE s \in {"Loading", "LoadingToConnect"} -> "List"
      [] s \in {"Changing", "ChangingToConnect"} -> "Store"
      [] s = "Testing" -> "Test"
      [] s = "Connecting" -> "Connect"
      [] OTHER -> "None"

VARIABLES state, open, wanted, form, secret, waiting, attempt
vars == <<state, open, wanted, form, secret, waiting, attempt>>

TypeOK ==
    /\ state \in States /\ open \in BOOLEAN
    /\ wanted \in Profiles /\ form \in Profiles /\ secret \in Profiles \cup {"None"}
    /\ waiting \in {"None", "List", "Store", "Test", "Connect"}
    /\ attempt \in BOOLEAN
Init ==
    /\ state = "Ready" /\ open = FALSE /\ wanted = "New" /\ form = "New" /\ secret = "None"
    /\ waiting = "None" /\ attempt = FALSE

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)
ShowWanted ==
    /\ form' = wanted
    /\ secret' = IF wanted = form THEN secret ELSE "None"

Open(p) ==
    /\ ~open /\ open' = TRUE /\ wanted' = p
    /\ IF state = "Ready"
       THEN Fire("Load") /\ waiting' = "List"
       ELSE UNCHANGED <<state, waiting>>
    /\ UNCHANGED <<form, secret, attempt>>
TypeSecret ==
    /\ open /\ state = "Ready" /\ secret' = form
    /\ UNCHANGED <<state, open, wanted, form, waiting, attempt>>
Use(e) ==
    /\ open /\ state = "Ready" /\ Fire(e)
    /\ waiting' = Request(state')
    /\ attempt' = (e = "Connect")
    /\ UNCHANGED <<open, wanted, form, secret>>
Store ==
    /\ waiting = "Store" /\ Fire("Stored") /\ waiting' = "List"
    /\ UNCHANGED <<open, wanted, form, secret, attempt>>
List ==
    /\ waiting = "List" /\ Fire("Listed") /\ ShowWanted
    /\ waiting' = Request(state')
    /\ attempt' = (state' = "Connecting")
    /\ UNCHANGED <<open, wanted>>
Finish ==
    /\ waiting \in {"Test", "Connect"} /\ Fire("Finished")
    /\ open' = (waiting # "Connect")
    /\ secret' = IF waiting = "Connect" THEN "None" ELSE secret
    /\ waiting' = "None" /\ attempt' = FALSE
    /\ UNCHANGED <<wanted, form>>
Fail ==
    /\ waiting # "None" /\ Fire("Failed") /\ ShowWanted
    /\ waiting' = "None" /\ attempt' = FALSE
    /\ UNCHANGED <<open, wanted>>
Close ==
    /\ open /\ open' = FALSE /\ Fire("Close")
    /\ secret' = "None" /\ attempt' = FALSE
    /\ waiting' = Request(state')
    /\ UNCHANGED <<wanted, form>>

Answer == Store \/ List \/ Finish \/ Fail
Next ==
    \/ \E p \in Profiles : Open(p)
    \/ TypeSecret
    \/ \E e \in {"Change", "ChangeToConnect", "Test", "Connect"} : Use(e)
    \/ Answer \/ Close
Spec == Init /\ [][Next]_vars /\ WF_vars(Answer)

BusyWaitsForItsAnswer == waiting = Request(state)
OnlyAnOpenDialogConnects == attempt => open /\ state = "Connecting"
ReadyShowsTheWantedConnection == open /\ state = "Ready" => form = wanted
ASecretStaysWithItsConnection == secret \in {"None", form}
AClosedDialogKeepsNoSecret == ~open => secret = "None"
AnAttemptUsesTheWantedConnection == attempt => form = wanted
ConnectIsAskedForAgainAfterAClose ==
    [][~open => state' \notin {"ChangingToConnect", "LoadingToConnect", "Connecting"}]_vars
WorkEnds == state # "Ready" ~> state = "Ready"
====
