---- MODULE Migration ----
EXTENDS Naturals, FiniteSets, TLC

Tables == {1, 2}
Safeties == {"OneTransaction", "DropCreated"}
States == {"Ready", "Reading", "Creating", "Copying", "Checking", "Linking", "Committing",
           "Undoing", "Finished", "Unchanged", "Partial", "Unknown"}
Events == {"Start", "Done", "Refused", "Stopped", "Lost"}
Ends == {"Finished", "Unchanged", "Partial", "Unknown"}
Writes == {"Creating", "Copying", "Checking", "Linking", "Committing"}

Illegal == "Illegal"
AfterSuccess ==
    [Reading |-> "Creating", Creating |-> "Copying", Copying |-> "Checking",
     Checking |-> "Linking", Linking |-> "Committing", Committing |-> "Finished",
     Undoing |-> "Unchanged"]
AfterLoss(m, s) ==
    IF m = "DropCreated" THEN "Partial" ELSE IF s = "Committing" THEN "Unknown" ELSE "Unchanged"
Step(m, s, e) ==
    CASE s = "Ready" /\ e = "Start" -> "Reading"
      [] s \in DOMAIN AfterSuccess /\ e = "Done" -> AfterSuccess[s]
      [] s = "Reading" /\ e \in {"Refused", "Stopped", "Lost"} -> "Unchanged"
      [] s \in Writes \cup {"Undoing"} /\ e = "Lost" -> AfterLoss(m, s)
      [] s = "Undoing" /\ e \in {"Refused", "Stopped"} ->
            IF m = "OneTransaction" THEN "Unchanged" ELSE "Partial"
      [] s \in Writes /\ e \in {"Refused", "Stopped"} -> "Undoing"
      [] OTHER -> Illegal
Allowed(m, s, e) == Step(m, s, e) # Illegal
Transitions ==
    {<<m, s, e, Step(m, s, e)>> :
        <<m, s, e>> \in {t \in Safeties \X States \X Events : Allowed(t[1], t[2], t[3])}}

VARIABLES safety, state, others, mine, known, rows, sent, linked, saved, cancelled
vars == <<safety, state, others, mine, known, rows, sent, linked, saved, cancelled>>

Amounts == {"None", "Part", "All"}
TypeOK ==
    /\ safety \in Safeties /\ state \in States
    /\ others \subseteq Tables /\ mine \subseteq Tables /\ known \subseteq Tables
    /\ rows \in [Tables -> Amounts] /\ sent \in [Tables -> Amounts]
    /\ linked \in BOOLEAN /\ saved \in BOOLEAN /\ cancelled \in BOOLEAN
Init ==
    /\ safety \in Safeties /\ state = "Ready" /\ others \in SUBSET Tables
    /\ mine = {} /\ known = {}
    /\ rows = [t \in Tables |-> "None"] /\ sent = [t \in Tables |-> "None"]
    /\ linked = FALSE /\ saved = FALSE /\ cancelled = FALSE

Fire(e) == Allowed(safety, state, e) /\ state' = Step(safety, state, e)
Transactional == safety = "OneTransaction"
Nothing == [t \in Tables |-> "None"]
Discarded == mine' = {} /\ rows' = Nothing /\ linked' = FALSE

Start ==
    /\ state = "Ready" /\ Fire("Start")
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>
Cancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ UNCHANGED <<safety, state, others, mine, known, rows, sent, linked, saved>>
Read ==
    /\ state = "Reading" /\ \E e \in {"Done", "Refused", "Lost"} : Fire(e)
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>

Create ==
    /\ state = "Creating"
    /\ \E t \in Tables \ known :
        /\ t \notin others /\ mine' = mine \cup {t} /\ known' = known \cup {t}
    /\ UNCHANGED <<safety, state, others, rows, sent, linked, saved, cancelled>>
Created ==
    /\ state = "Creating" /\ known = Tables /\ Fire("Done")
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>
SourceSends ==
    /\ state = "Copying"
    /\ \E t \in Tables :
        /\ sent[t] # "All"
        /\ sent' = [sent EXCEPT ![t] = IF @ = "None" THEN "Part" ELSE "All"]
        /\ rows' = [rows EXCEPT ![t] = sent'[t]]
    /\ UNCHANGED <<safety, state, others, mine, known, linked, saved, cancelled>>
Copied ==
    /\ state = "Copying" /\ \A t \in Tables : sent[t] = "All"
    /\ Fire("Done")
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>
OthersRemoveRows ==
    /\ ~Transactional /\ state \in {"Copying", "Checking"}
    /\ \E t \in mine : rows[t] = "All" /\ rows' = [rows EXCEPT ![t] = "Part"]
    /\ UNCHANGED <<safety, state, others, mine, known, sent, linked, saved, cancelled>>
Check ==
    /\ state = "Checking"
    /\ IF rows = sent THEN Fire("Done") ELSE Fire("Refused")
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>
Link ==
    /\ state = "Linking" /\ linked' = TRUE /\ Fire("Done")
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, saved, cancelled>>
Commit ==
    /\ state = "Committing" /\ Fire("Done") /\ saved' = TRUE
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, cancelled>>

Refuse ==
    /\ state \in Writes /\ (Fire("Refused") \/ (cancelled /\ Fire("Stopped")))
    /\ UNCHANGED <<safety, others, mine, known, rows, sent, linked, saved, cancelled>>
LoseTransaction ==
    /\ Transactional /\ state \in Writes \cup {"Undoing"} /\ Fire("Lost")
    /\ \/ Discarded /\ saved' = FALSE
       \/ /\ state = "Committing" /\ saved' = TRUE
          /\ UNCHANGED <<mine, rows, linked>>
    /\ UNCHANGED <<safety, others, known, sent, cancelled>>
LoseSession ==
    /\ ~Transactional /\ state \in Writes \cup {"Undoing"} /\ Fire("Lost")
    /\ \/ mine' = mine
       \/ state = "Creating" /\ \E t \in Tables \ (known \cup others) : mine' = mine \cup {t}
    /\ UNCHANGED <<safety, others, known, rows, sent, linked, saved, cancelled>>
Undo ==
    /\ state = "Undoing" /\ Fire("Done")
    /\ IF Transactional THEN Discarded
       ELSE /\ mine' = mine \ known /\ linked' = FALSE
            /\ rows' = [t \in Tables |-> IF t \in known THEN "None" ELSE rows[t]]
    /\ others' = others \ known
    /\ UNCHANGED <<safety, known, sent, saved, cancelled>>
FailUndo ==
    /\ state = "Undoing" /\ (Fire("Refused") \/ Fire("Stopped"))
    /\ IF Transactional THEN Discarded ELSE UNCHANGED <<mine, rows, linked>>
    /\ UNCHANGED <<safety, others, known, sent, saved, cancelled>>

Work ==
    \/ Read \/ Create \/ Created \/ SourceSends \/ Copied \/ Check
    \/ Link \/ Commit \/ Refuse \/ Undo \/ FailUndo
Accident == OthersRemoveRows \/ LoseTransaction \/ LoseSession
Next == Start \/ Cancel \/ Work \/ Accident
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Work)

OnlyNewTablesAreOurs == mine \cap others = {}
AFinishedCopyIsWhole ==
    state = "Finished" => mine = Tables /\ sent = [t \in Tables |-> "All"] /\ linked /\ saved
ACheckedCopyMatchesTheSource ==
    state \in {"Linking", "Committing", "Finished"} => \A t \in Tables : rows[t] = sent[t]
AnUnchangedTargetHasNoNewTable == state = "Unchanged" => mine = {}
AnOpenTransactionIsNotSaved ==
    Transactional /\ saved => state \in {"Finished", "Unknown"}
LeftTablesAreReported == state \in Ends \ {"Finished"} /\ mine # {} => state \in {"Partial", "Unknown"}
AnUnknownEndIsAllOrNone ==
    state = "Unknown" => (mine = {} \/ (mine = Tables /\ rows = [t \in Tables |-> "All"] /\ linked))
OtherTablesStay == [][others' = others]_vars
NothingChangesAfterAnEnd ==
    [][(state \in Ends) => (state' = state /\ mine' = mine /\ rows' = rows)]_vars
EveryMigrationEnds == <>(state \in Ends)
====
