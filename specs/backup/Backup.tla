---- MODULE Backup ----
EXTENDS Naturals, FiniteSets, TLC

Safety == [RestoreUndone |-> "Undone", RestoreOneTransaction |-> "OneTransaction",
           RestoreInPlace |-> "InPlace", RestoreRemoved |-> "Removed",
           CopyThenRestoreUndone |-> "Undone", CopyThenRestoreRemoved |-> "Removed",
           CopyThenRestoreOneTransaction |-> "OneTransaction", CopyThenRestoreInPlace |-> "InPlace"]
Restores == DOMAIN Safety
Copies == {"CopyThenRestoreUndone", "CopyThenRestoreOneTransaction", "CopyThenRestoreInPlace",
           "CopyThenRestoreRemoved"}
Jobs == {"Backup"} \cup Restores
Writers == {"Backup"} \cup Copies
States == {"Ready", "Writing", "Publishing", "Restoring", "Finished", "Unchanged", "AllOrNone", "Partial"}
Events == {"Start", "Done", "Refused", "Stopped", "Lost"}
Failures == {"Refused", "Stopped", "Lost"}
Ends == {"Finished", "Unchanged", "AllOrNone", "Partial"}

Illegal == "Illegal"
AfterFailure(safety, e) ==
    CASE safety = "InPlace" -> "Partial"
      [] safety = "OneTransaction" -> "AllOrNone"
      [] safety = "Undone" -> IF e = "Lost" THEN "AllOrNone" ELSE "Unchanged"
      [] safety = "Removed" -> IF e = "Lost" THEN "Partial" ELSE "Unchanged"
Step(j, s, e) ==
    CASE s = "Ready" /\ e = "Start" -> IF j \in Writers THEN "Writing" ELSE "Restoring"
      [] j \in Writers /\ s = "Writing" /\ e = "Done" -> "Publishing"
      [] j \in Writers /\ s = "Publishing" /\ e = "Done" -> IF j = "Backup" THEN "Finished" ELSE "Restoring"
      [] j \in Writers /\ s \in {"Writing", "Publishing"} /\ e \in Failures -> "Unchanged"
      [] j \in Restores /\ s = "Restoring" /\ e = "Done" -> "Finished"
      [] j \in Restores /\ s = "Restoring" /\ e \in Failures -> AfterFailure(Safety[j], e)
      [] OTHER -> Illegal
Allowed(j, s, e) == Step(j, s, e) # Illegal
Transitions ==
    {<<j, s, e, Step(j, s, e)>> :
        <<j, s, e>> \in {t \in Jobs \X States \X Events : Allowed(t[1], t[2], t[3])}}

VARIABLES job, state, chosen, temporary, database, changing, cancelled
vars == <<job, state, chosen, temporary, database, changing, cancelled>>

TypeOK ==
    /\ job \in Jobs /\ state \in States
    /\ chosen \in {"None", "Older", "Whole", "Cut"}
    /\ temporary \in {"None", "Whole", "Cut"}
    /\ database \in {"Before", "Part", "After"}
    /\ changing \in {"None", "Part", "All"}
    /\ cancelled \in BOOLEAN
Init ==
    /\ job \in Jobs /\ state = "Ready"
    /\ chosen \in (IF job = "Backup" THEN {"None", "Older"} ELSE {"None"})
    /\ temporary = "None" /\ database = "Before" /\ changing = "None"
    /\ cancelled = FALSE

Fire(e) == Allowed(job, state, e) /\ state' = Step(job, state, e)
Stops(e) == e = "Refused" \/ (e = "Stopped" /\ cancelled) \/ e = "Lost"
Direct == Safety[job] \in {"InPlace", "Removed"}
Removes(e) == Safety[job] = "Removed" /\ e # "Lost"

Start ==
    /\ state = "Ready" /\ Fire("Start")
    /\ UNCHANGED <<job, chosen, temporary, database, changing, cancelled>>
Cancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ UNCHANGED <<job, state, chosen, temporary, database, changing>>

WritePart ==
    /\ state = "Writing" /\ temporary = "None" /\ temporary' = "Cut"
    /\ UNCHANGED <<job, state, chosen, database, changing, cancelled>>
WriteRest ==
    /\ state = "Writing" /\ temporary = "Cut" /\ temporary' = "Whole"
    /\ UNCHANGED <<job, state, chosen, database, changing, cancelled>>
EndWriting ==
    /\ state = "Writing" /\ temporary # "None" /\ Fire("Done")
    /\ UNCHANGED <<job, chosen, temporary, database, changing, cancelled>>
FailWriting ==
    /\ state = "Writing" /\ \E e \in Failures : Stops(e) /\ Fire(e)
    /\ temporary' = "None"
    /\ UNCHANGED <<job, chosen, database, changing, cancelled>>
Publish ==
    /\ state = "Publishing" /\ temporary = "Whole" /\ Fire("Done")
    /\ chosen' = temporary /\ temporary' = "None"
    /\ UNCHANGED <<job, database, changing, cancelled>>
FailPublishing ==
    /\ state = "Publishing" /\ \E e \in Failures : Stops(e) /\ Fire(e)
    /\ temporary' = "None"
    /\ UNCHANGED <<job, chosen, database, changing, cancelled>>

ApplyPart ==
    /\ state = "Restoring" /\ changing = "None" /\ changing' = "Part"
    /\ database' = IF Direct THEN "Part" ELSE database
    /\ UNCHANGED <<job, state, chosen, temporary, cancelled>>
ApplyRest ==
    /\ state = "Restoring" /\ changing = "Part" /\ changing' = "All"
    /\ database' = IF Direct THEN "After" ELSE database
    /\ UNCHANGED <<job, state, chosen, temporary, cancelled>>
EndRestore ==
    /\ state = "Restoring" /\ changing = "All" /\ Fire("Done")
    /\ database' = "After"
    /\ UNCHANGED <<job, chosen, temporary, changing, cancelled>>
FailRestore ==
    /\ state = "Restoring"
    /\ \E e \in Failures :
        /\ Stops(e) /\ Fire(e)
        /\ database' \in
            IF Removes(e) THEN {"Before"}
            ELSE IF ~Direct /\ changing = "All" /\ (Safety[job] = "OneTransaction" \/ e = "Lost")
            THEN {"Before", "After"} ELSE {database}
    /\ chosen' = IF state' = "Unchanged" THEN "None" ELSE chosen
    /\ UNCHANGED <<job, temporary, changing, cancelled>>

Work ==
    \/ WritePart \/ WriteRest \/ EndWriting \/ FailWriting \/ Publish \/ FailPublishing
    \/ ApplyPart \/ ApplyRest \/ EndRestore \/ FailRestore
Next == Start \/ Cancel \/ Work
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Work)

TheChosenFileIsNeverCut == chosen # "Cut"
AFinishedBackupIsWhole == job = "Backup" /\ state = "Finished" => chosen = "Whole"
AFailedBackupKeepsTheOldFile == job = "Backup" /\ state = "Unchanged" => chosen \in {"None", "Older"}
AFinishedRestoreHasTheWholeBackup == job \in Restores /\ state = "Finished" => database = "After"
UnchangedIsTrue == state = "Unchanged" => database = "Before"
AllOrNoneIsTrue == state = "AllOrNone" => database \in {"Before", "After"}
APartialDatabaseIsReported == state \in Ends /\ database = "Part" => state = "Partial"
TheCopyExistsBeforeAChange == job \in Copies /\ (state \in {"Restoring", "AllOrNone", "Partial"} \/ database # "Before") => chosen = "Whole"
AnUnusedCopyDoesNotStay == job \in Copies /\ state = "Unchanged" => chosen = "None"
NoTemporaryFileStays == state \in Ends => temporary = "None"
NothingChangesAfterAnEnd ==
    [][(state \in Ends) => (state' = state /\ chosen' = chosen /\ database' = database)]_vars
EveryJobEnds == <>(state \in Ends)
====
