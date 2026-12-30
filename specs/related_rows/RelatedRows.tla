---- MODULE RelatedRows ----
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS Tables, MaxToken

NoTable == 0
States == {"Hidden", "Loading", "Shown", "Failed"}
Events == {"NewTable", "SameTable", "NoTable", "Loaded", "LoadFailed", "StaleReply"}

Illegal == <<"Illegal", "Illegal">>
Move(s, e) ==
    CASE e = "NewTable" -> <<"Loading", "Request">>
      [] s = "Hidden" /\ e = "NoTable" -> <<"Hidden", "None">>
      [] s # "Hidden" /\ e = "NoTable" -> <<"Hidden", "Hide">>
      [] s = "Shown" /\ e = "SameTable" -> <<"Shown", "ShowRow">>
      [] s \in {"Loading", "Failed"} /\ e = "SameTable" -> <<s, "None">>
      [] s = "Loading" /\ e = "Loaded" -> <<"Shown", "ShowTables">>
      [] s = "Loading" /\ e = "LoadFailed" -> <<"Failed", "ShowFailure">>
      [] e = "StaleReply" -> <<s, "None">>
      [] OTHER -> Illegal

Legal == {x \in States \X Events : Move(x[1], x[2]) # Illegal}
Transitions == {<<x[1], x[2], Move(x[1], x[2])[1]>> : x \in Legal}
Effects == {<<x[1], x[2], Move(x[1], x[2])[2]>> : x \in Legal}

VARIABLES state, current, result, source, token, pending, shown
vars == <<state, current, result, source, token, pending, shown>>

Results == {1, 2}
NoSource == [table |-> NoTable, result |-> 1]

TypeOK ==
    /\ state \in States
    /\ current \in Tables \cup {NoTable}
    /\ result \in Results
    /\ source \in [table : Tables \cup {NoTable}, result : Results]
    /\ token \in 0..MaxToken
    /\ pending \subseteq [token : 1..MaxToken, table : Tables]
    /\ shown \in Tables \cup {NoTable}

Init ==
    /\ state = "Hidden" /\ current = NoTable /\ result = 1
    /\ source = NoSource /\ token = 0 /\ pending = {} /\ shown = NoTable

ChooseEvent(table, page) ==
    CASE table = NoTable -> "NoTable"
      [] table # NoTable /\ table = source.table /\ (state # "Failed" \/ page = source.result) -> "SameTable"
      [] OTHER -> "NewTable"

Choose(table, page) ==
    LET event == ChooseEvent(table, page)
        move == Move(state, event)
        renewed == event # "SameTable"
    IN
    /\ move # Illegal
    /\ renewed => token < MaxToken
    /\ state' = move[1]
    /\ current' = table
    /\ result' = page
    /\ source' = [table |-> table, result |-> page]
    /\ token' = IF renewed THEN token + 1 ELSE token
    /\ pending' = IF move[2] = "Request" THEN pending \cup {[token |-> token + 1, table |-> table]} ELSE pending
    /\ shown' = IF move[2] \in {"Request", "Hide"} THEN NoTable ELSE shown

ReplyEvent(reply, loaded) ==
    CASE reply.token # token \/ state # "Loading" -> "StaleReply"
      [] loaded -> "Loaded"
      [] OTHER -> "LoadFailed"

Reply(reply, loaded) ==
    LET move == Move(state, ReplyEvent(reply, loaded)) IN
    /\ reply \in pending
    /\ move # Illegal
    /\ state' = move[1]
    /\ pending' = pending \ {reply}
    /\ shown' = IF move[2] = "ShowTables" THEN reply.table ELSE shown
    /\ UNCHANGED <<current, result, source, token>>

AnyReply == \E reply \in pending, loaded \in BOOLEAN : Reply(reply, loaded)
Next ==
    \/ \E table \in Tables \cup {NoTable}, page \in Results : Choose(table, page)
    \/ AnyReply
Spec == Init /\ [][Next]_vars /\ WF_vars(AnyReply)

TheListBelongsToTheRow == shown # NoTable => shown = current
TheListIsThereWhenShown == (state = "Shown") = (shown # NoTable)
NoTableMeansNoList == (state = "Hidden") = (current = NoTable)
LoadingHasARequest ==
    state = "Loading" => \E reply \in pending : reply.token = token /\ reply.table = current
EveryChoiceIsPossible ==
    \A table \in Tables \cup {NoTable}, page \in Results : Move(state, ChooseEvent(table, page)) # Illegal
LoadingEnds == state = "Loading" ~> state # "Loading"
AFailureIsTriedAgain ==
    [][state = "Failed" /\ current' = current /\ result' # result => state' = "Loading"]_vars
====
