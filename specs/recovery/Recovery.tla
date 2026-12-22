---- MODULE Recovery ----
EXTENDS Naturals, Sequences, TLC

Phases == {"Unstarted", "Restoring", "RestoreFailed", "Clean", "Dirty", "Saving",
           "SavingOutdated", "SaveFailed"}
Unrestored == {"Unstarted", "Restoring", "RestoreFailed"}
Events == {"Start", "Restored", "Change", "SaveDue", "FileFinished", "Saved",
           "Failed", "Retry", "StartEmpty", "RequestClose", "CancelClose",
           "CloseWithoutRecovery"}
Text(b) == IF b THEN "true" ELSE "false"
Name(p, c, b) == "RecoveryState { phase: " \o p \o ", closing: " \o Text(c) \o ", file_busy: "
                 \o Text(b) \o " }"
States == {Name(p, c, b) : p \in Phases, c \in BOOLEAN, b \in BOOLEAN}

Illegal == <<"Illegal", FALSE, "None">>
Save(c, b) == IF b THEN <<"Dirty", c, "None">> ELSE <<"Saving", c, "SendSave">>
SaveSoon(c, b) == IF c THEN Save(c, b) ELSE <<"Dirty", c, "ScheduleSave">>
Move(p, c, b, e) ==
    CASE (p = "Unstarted" /\ e = "Start") \/ (p = "RestoreFailed" /\ e = "Retry") ->
            <<"Restoring", c, "RequestRestore">>
      [] p = "Restoring" /\ e = "Restored" -> IF c THEN Save(c, b) ELSE <<"Clean", c, "None">>
      [] p = "Restoring" /\ e = "Failed" -> <<"RestoreFailed", c, "None">>
      [] p \in {"Unstarted", "RestoreFailed"} /\ e = "StartEmpty" -> SaveSoon(c, b)
      [] p \in {"Clean", "Dirty"} /\ e = "Change" -> <<"Dirty", c, "ScheduleSave">>
      [] p \in {"Saving", "SavingOutdated"} /\ e = "Change" -> <<"SavingOutdated", c, "None">>
      [] p = "SaveFailed" /\ e = "Change" ->
            IF c THEN <<p, c, "None">> ELSE <<"Dirty", c, "ScheduleSave">>
      [] p = "Dirty" /\ e = "SaveDue" -> Save(c, b)
      [] p = "Dirty" /\ e = "FileFinished" -> SaveSoon(c, b)
      [] p = "Clean" /\ e = "FileFinished" -> <<p, c, IF c /\ ~b THEN "Close" ELSE "None">>
      [] p \notin {"Dirty"} /\ e = "SaveDue" -> <<p, c, "None">>
      [] p \notin {"Dirty", "Clean"} /\ e = "FileFinished" -> <<p, c, "None">>
      [] p = "Saving" /\ e = "Saved" -> <<"Clean", c, IF c /\ ~b THEN "Close" ELSE "None">>
      [] p = "SavingOutdated" /\ e = "Saved" -> Save(c, b)
      [] p \in {"Saving", "SavingOutdated"} /\ e = "Failed" -> <<"SaveFailed", c, "None">>
      [] p \in {"Clean", "Dirty", "SaveFailed"} /\ e = "Retry" -> Save(c, b)
      [] e = "RequestClose" ->
            IF c \/ p \in {"Restoring", "Saving", "SavingOutdated"} THEN <<p, TRUE, "None">>
            ELSE IF p \in {"Unstarted", "RestoreFailed"} THEN <<p, TRUE, "ReportUnrestored">>
            ELSE Save(TRUE, b)
      [] e = "CancelClose" ->
            CASE p \in {"Dirty", "SaveFailed"} -> <<"Dirty", FALSE, "ScheduleSave">>
              [] p = "RestoreFailed" -> <<p, FALSE, "ReportUnrestored">>
              [] OTHER -> <<p, FALSE, "None">>
      [] e = "CloseWithoutRecovery" -> <<p, TRUE, "Close">>
      [] OTHER -> Illegal
Legal == {x \in Phases \X BOOLEAN \X BOOLEAN \X Events : Move(x[1], x[2], x[3], x[4]) # Illegal}
Next3(x) == Move(x[1], x[2], x[3], x[4])
Transitions == {<<Name(x[1], x[2], x[3]), x[4], Name(Next3(x)[1], Next3(x)[2], x[3])>> : x \in Legal}
Effects == {<<Name(x[1], x[2], x[3]), x[4], Next3(x)[3]>> : x \in Legal}

VARIABLES phase, closing, busy, timer, unsaved, newer, reported, closed, discarded
vars == <<phase, closing, busy, timer, unsaved, newer, reported, closed, discarded>>

TypeOK == /\ phase \in Phases
          /\ closing \in BOOLEAN /\ busy \in BOOLEAN /\ timer \in BOOLEAN
          /\ unsaved \in BOOLEAN /\ newer \in BOOLEAN /\ reported \in BOOLEAN
          /\ closed \in BOOLEAN /\ discarded \in BOOLEAN
Init == /\ phase = "Unstarted"
        /\ closing = FALSE /\ busy = FALSE /\ timer = FALSE
        /\ unsaved = FALSE /\ newer = FALSE /\ reported = FALSE
        /\ closed = FALSE /\ discarded = FALSE

Fire(e, b) ==
    LET next == Move(phase, closing, b, e) IN
    /\ ~closed
    /\ next # Illegal
    /\ phase' = next[1]
    /\ closing' = next[2]
    /\ busy' = b
    /\ timer' = CASE next[3] = "ScheduleSave" -> TRUE
                  [] next[3] \in {"SendSave", "Close"} \/ e = "SaveDue" -> FALSE
                  [] OTHER -> timer
    /\ unsaved' = CASE e \in {"Change", "StartEmpty"} -> TRUE
                    [] e = "Saved" -> newer
                    [] OTHER -> unsaved
    /\ newer' = CASE next[3] = "SendSave" -> FALSE
                  [] e = "Change" -> TRUE
                  [] OTHER -> newer
    /\ reported' = CASE e = "Failed" \/ next[3] = "ReportUnrestored" -> TRUE
                     [] e \in {"Restored", "Saved", "StartEmpty", "Retry", "CancelClose"} -> FALSE
                     [] OTHER -> reported
    /\ closed' = (next[3] = "Close")
    /\ discarded' = (discarded \/ e = "CloseWithoutRecovery")

InFlight == phase \in {"Restoring", "Saving", "SavingOutdated"}
Editable == phase \notin Unrestored /\ ~closing
StartRestore == Fire("Start", busy)
StorageAnswers == \E e \in {"Restored", "Saved", "Failed"} : Fire(e, busy)
TimerFires == timer /\ Fire("SaveDue", busy)
UserEdits == Editable /\ Fire("Change", busy)
LateChange == closing /\ phase \notin Unrestored /\ Fire("Change", busy)
FileStarts == /\ Editable /\ ~busy /\ ~closed
              /\ busy' = TRUE
              /\ UNCHANGED <<phase, closing, timer, unsaved, newer, reported, closed, discarded>>
FileEnds == busy /\ Fire("FileFinished", FALSE)
RecoveryActions == /\ reported
                   /\ \/ Fire("Retry", busy)
                      \/ closing /\ (Fire("CancelClose", busy) \/ Fire("CloseWithoutRecovery", busy))
                      \/ ~closing /\ phase \in Unrestored /\ Fire("StartEmpty", busy)
OtherCloseCancels == closing /\ Fire("CancelClose", busy)
UserCloses == Fire("RequestClose", busy)

Next == \/ StartRestore \/ StorageAnswers \/ TimerFires \/ UserEdits \/ LateChange
        \/ FileStarts \/ FileEnds \/ RecoveryActions \/ OtherCloseCancels \/ UserCloses
Spec == /\ Init /\ [][Next]_vars
        /\ WF_vars(StartRestore) /\ WF_vars(StorageAnswers) /\ WF_vars(TimerFires)
        /\ SF_vars(FileEnds)

CleanMeansStored == phase = "Clean" => ~unsaved
CloseKeepsWork == closed /\ ~discarded => ~unsaved /\ ~busy
LeavesUnrestored == phase \in Unrestored /\ phase' \notin Unrestored
MayLeaveUnrestored == phase = "Restoring" \/ (phase = "RestoreFailed" /\ reported)
SavedTabsAreReadFirst == [][LeavesUnrestored => MayLeaveUnrestored]_vars
UnsavedWorkHasAnOwner ==
    unsaved /\ ~closed => \/ timer \/ busy \/ InFlight
                          \/ phase \in {"SaveFailed", "RestoreFailed"} /\ reported
FailureIsReported ==
    phase \in {"RestoreFailed", "SaveFailed"} /\ ~closed => reported
UserActs == UserEdits \/ LateChange \/ FileStarts \/ UserCloses \/ RecoveryActions
UserPauses == <>[][~UserActs]_vars
EditsAreStored == UserPauses => (unsaved ~> (~unsaved \/ phase = "SaveFailed" \/ closed))
SavesEnd == phase = "Saving" ~> (phase # "Saving" \/ closed)
CloseEnds == UserPauses => (closing ~> (closed \/ ~closing \/ reported))
AnEditAfterAFailureIsSaved == [][phase = "SaveFailed" /\ UserEdits => timer']_vars
RestoreEnds == phase = "Restoring" ~> (phase # "Restoring" \/ closed)
====
