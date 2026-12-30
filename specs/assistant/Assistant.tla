---- MODULE Assistant ----
EXTENDS Naturals, FiniteSets, TLC

States == {"Deciding", "AskingRead", "AskingChange", "Reading", "Changing",
           "Answered", "Failed", "Refused", "Stopped"}
Events == {"RunRead", "AskRead", "AskChange", "Refuse", "Approve", "Deny",
           "Finish", "Fail", "Withdraw", "Cancel", "Expire"}
Asking == {"AskingRead", "AskingChange"}
Running == {"Reading", "Changing"}
Active == Asking \cup Running
Done == {"Answered", "Failed", "Refused", "Stopped"}

Accesses == {"Off", "ReadOnly", "AskBeforeChanges"}
Safeties == {"Silent", "ConfirmWrites", "ConfirmAll", "ReadOnly"}
Statements == {"Read", "Change"}
Locks == {"Available", "Unavailable"}
RulingNames == {"RunRead", "AskRead", "AskChange", "Refuse"}

Rule(enabled, access, safety, statement, lock) ==
    CASE ~enabled \/ access = "Off" -> "Refuse"
      [] statement = "Read" /\ lock = "Available" ->
            IF safety = "ConfirmAll" THEN "AskRead" ELSE "RunRead"
      [] safety = "ReadOnly" -> "Refuse"
      [] access = "AskBeforeChanges" -> "AskChange"
      [] OTHER -> "Refuse"
Rulings == {<<q[1], q[2], q[3], q[4], q[5], Rule(q[1], q[2], q[3], q[4], q[5])>> :
            q \in BOOLEAN \X Accesses \X Safeties \X Statements \X Locks}

Holds(s, ruling, approved) ==
    CASE s = "AskingRead" -> ruling \in {"RunRead", "AskRead"}
      [] s = "Reading" -> ruling = "RunRead" \/ (ruling = "AskRead" /\ approved)
      [] s = "AskingChange" -> ruling = "AskChange"
      [] s = "Changing" -> ruling = "AskChange" /\ approved
      [] OTHER -> TRUE
Holding == {<<q[1], q[2], q[3], Holds(q[1], q[2], q[3])>> :
            q \in States \X RulingNames \X BOOLEAN}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Deciding" /\ e = "RunRead" -> "Reading"
      [] s = "Deciding" /\ e = "AskRead" -> "AskingRead"
      [] s \in {"Deciding", "Reading"} /\ e = "AskChange" -> "AskingChange"
      [] s \in {"Deciding", "Reading"} /\ e = "Refuse" -> "Refused"
      [] s = "AskingRead" /\ e = "Approve" -> "Reading"
      [] s = "AskingChange" /\ e = "Approve" -> "Changing"
      [] s \in Asking /\ e \in {"Deny", "Withdraw", "Expire"} -> "Refused"
      [] s \in Running /\ e = "Finish" -> "Answered"
      [] s \in Running /\ e = "Fail" -> "Failed"
      [] s \in Running /\ e \in {"Withdraw", "Expire"} -> "Stopped"
      [] s \in Active /\ e = "Cancel" -> "Stopped"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<p[1], p[2], Step(p[1], p[2])>> :
                p \in {q \in States \X Events : Allowed(q[1], q[2])}}

CONSTANTS Requests, Grants
AllGrants == BOOLEAN \X Accesses \X Safeties
KeyGrants == {<<FALSE, "AskBeforeChanges", "ConfirmWrites">>,
              <<TRUE, "AskBeforeChanges", "ConfirmAll">>,
              <<TRUE, "AskBeforeChanges", "ReadOnly">>}
NoRequest == 0
Questions == Requests \X Asking
NoQuestion == <<NoRequest, "None">>

VARIABLES enabled, access, safety, statement, lock, state, approved, session,
          turn, shown, clicks, wanted
grant == <<enabled, access, safety>>
vars == <<enabled, access, safety, statement, lock, state, approved, session,
          turn, shown, clicks, wanted>>

Now(r) == Rule(enabled, access, safety, statement[r], lock[r])
Permitted(r) == Holds(state[r], Now(r), approved[r])
Open == IF turn = NoRequest THEN NoQuestion ELSE <<turn, state[turn]>>

TypeOK ==
    /\ enabled \in BOOLEAN /\ access \in Accesses /\ safety \in Safeties
    /\ statement \in [Requests -> Statements]
    /\ lock \in [Requests -> Locks]
    /\ state \in [Requests -> States]
    /\ approved \in [Requests -> BOOLEAN]
    /\ session \in [Requests -> {"None", "Locked", "Writable"}]
    /\ turn \in Requests \cup {NoRequest}
    /\ shown \in Questions \cup {NoQuestion}
    /\ clicks \subseteq Questions
    /\ wanted \subseteq Questions

Init ==
    /\ \E g \in Grants : enabled = g[1] /\ access = g[2] /\ safety = g[3]
    /\ statement \in [Requests -> Statements]
    /\ lock = [r \in Requests |-> "Available"]
    /\ state = [r \in Requests |-> "Deciding"]
    /\ approved = [r \in Requests |-> FALSE]
    /\ session = [r \in Requests |-> "None"]
    /\ turn = NoRequest /\ shown = NoQuestion /\ clicks = {} /\ wanted = {}

SessionFor(s) ==
    CASE s = "Reading" -> "Locked"
      [] s = "Changing" -> "Writable"
      [] OTHER -> "None"
Fire(r, e) ==
    /\ Allowed(state[r], e)
    /\ state' = [state EXCEPT ![r] = Step(state[r], e)]
    /\ session' = [session EXCEPT ![r] = SessionFor(Step(state[r], e))]
    /\ approved' = [approved EXCEPT ![r] = IF e = "AskChange" THEN FALSE
                                           ELSE approved[r] \/ e = "Approve"]
    /\ turn' = IF turn = r /\ Step(state[r], e) \notin Asking THEN NoRequest ELSE turn

Decide(r) ==
    /\ state[r] = "Deciding"
    /\ Fire(r, Now(r))
    /\ UNCHANGED <<grant, statement, lock, shown, clicks, wanted>>
LockMissing(r) ==
    /\ state[r] = "Reading" /\ lock[r] = "Available"
    /\ lock' = [lock EXCEPT ![r] = "Unavailable"]
    /\ Fire(r, Rule(enabled, access, safety, statement[r], "Unavailable"))
    /\ UNCHANGED <<grant, statement, shown, clicks, wanted>>
TakeTurn(r) ==
    /\ turn = NoRequest /\ state[r] \in Asking
    /\ turn' = r
    /\ UNCHANGED <<grant, statement, lock, state, approved, session, shown, clicks, wanted>>
Show ==
    /\ shown # Open /\ shown' = Open
    /\ UNCHANGED <<grant, statement, lock, state, approved, session, turn, clicks, wanted>>
Click ==
    /\ shown # NoQuestion /\ shown \notin clicks
    /\ clicks' = clicks \cup {shown} /\ wanted' = wanted \cup {shown}
    /\ UNCHANGED <<grant, statement, lock, state, approved, session, turn, shown>>
Hear(q) ==
    /\ q \in clicks /\ clicks' = clicks \ {q}
    /\ IF Open = q
       THEN Fire(q[1], IF Permitted(q[1]) THEN "Approve" ELSE "Withdraw")
       ELSE UNCHANGED <<state, approved, session, turn>>
    /\ UNCHANGED <<grant, statement, lock, shown, wanted>>
Withdraw(r) ==
    /\ state[r] \in Active /\ ~Permitted(r)
    /\ Fire(r, "Withdraw")
    /\ UNCHANGED <<grant, statement, lock, shown, clicks, wanted>>
Finish(r) ==
    /\ state[r] \in Running /\ Permitted(r)
    /\ Fire(r, "Finish")
    /\ UNCHANGED <<grant, statement, lock, shown, clicks, wanted>>
End(r) ==
    /\ state[r] \in Active
    /\ \E e \in {"Deny", "Fail", "Cancel", "Expire"} : Fire(r, e)
    /\ UNCHANGED <<grant, statement, lock, shown, clicks, wanted>>
ChangeGrant ==
    /\ \E g \in Grants : enabled' = g[1] /\ access' = g[2] /\ safety' = g[3]
    /\ UNCHANGED <<statement, lock, state, approved, session, turn, shown, clicks, wanted>>

Next ==
    \/ ChangeGrant \/ Show \/ Click
    \/ \E q \in Questions : Hear(q)
    \/ \E r \in Requests :
        \/ Decide(r) \/ LockMissing(r) \/ TakeTurn(r)
        \/ Withdraw(r) \/ Finish(r) \/ End(r)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A r \in Requests : WF_vars(Decide(r)) /\ WF_vars(End(r))

Begins(r, s) == state[r] # s /\ state'[r] = s
ChangeNeedsApproval ==
    [][\A r \in Requests : Begins(r, "Changing") =>
        /\ <<r, "AskingChange">> \in wanted /\ approved'[r]
        /\ enabled /\ access = "AskBeforeChanges" /\ safety # "ReadOnly"]_vars
ReadNeedsAccess ==
    [][\A r \in Requests : Begins(r, "Reading") =>
        /\ enabled /\ access # "Off" /\ statement[r] = "Read"
        /\ safety = "ConfirmAll" => (<<r, "AskingRead">> \in wanted /\ approved'[r])]_vars
AnswerNeedsAccess ==
    [][\A r \in Requests : Begins(r, "Answered") => enabled /\ access # "Off"]_vars
WritableOnlyAfterApproval ==
    \A r \in Requests : session[r] = "Writable" => state[r] = "Changing" /\ approved[r]
ReadsAreLocked ==
    \A r \in Requests : state[r] = "Reading" => session[r] = "Locked"
ApprovalIsForThisStatement ==
    \A r \in Requests : approved[r] => \E s \in Asking : <<r, s>> \in wanted
NoEarlyApproval ==
    \A r \in Requests : state[r] = "AskingChange" => ~approved[r]
OneQuestionAtATime == turn # NoRequest => state[turn] \in Asking
EveryRequestEnds ==
    \A r \in Requests : state[r] \notin Done ~> state[r] \in Done
====
