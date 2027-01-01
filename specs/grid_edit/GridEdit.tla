---- MODULE GridEdit ----
EXTENDS Naturals, Sequences, TLC

Phases == {"Clean", "Pending", "Planning", "Reviewing", "Applying", "Failed", "Unknown"}
Transactions == {"Inactive", "Active", "Ending"}
Name(e, t) == "GridEditState { edits: " \o e \o ", transaction: " \o t \o " }"
States == {Name(e, t) : e \in Phases, t \in Transactions}
Events == {"Edit", "Plan", "Planned", "PlanFailed", "Decline", "Apply", "Applied", "ApplyFailed", "ApplyUnknown",
           "Discard", "Undo", "Begin", "Commit", "Rollback", "Ended", "EndFailed", "Disconnect"}
EditResults == {"Planned", "PlanFailed", "Applied", "ApplyFailed", "ApplyUnknown"}
TransactionResults == {"Ended", "EndFailed"}

Illegal == <<"Illegal", "Illegal">>
Move(e, t, ev) ==
    CASE ev = "Edit" /\ e \in {"Clean", "Pending", "Reviewing", "Failed", "Unknown"} -> <<"Pending", t>>
      [] ev = "Plan" /\ e = "Pending" -> <<"Planning", t>>
      [] ev = "Planned" /\ e = "Planning" -> <<"Reviewing", t>>
      [] ev = "PlanFailed" /\ e = "Planning" -> <<"Failed", t>>
      [] ev = "Decline" /\ e = "Reviewing" -> <<"Pending", t>>
      [] ev = "Apply" /\ e = "Reviewing" /\ t = "Inactive" -> <<"Applying", t>>
      [] ev = "Applied" /\ e = "Applying" -> <<"Clean", t>>
      [] ev = "ApplyFailed" /\ e = "Applying" -> <<"Failed", t>>
      [] ev = "ApplyUnknown" /\ e = "Applying" -> <<"Unknown", t>>
      [] ev = "Discard" /\ e \in {"Pending", "Reviewing", "Failed", "Unknown"} -> <<"Clean", t>>
      [] ev = "Undo" /\ e \in {"Clean", "Pending", "Failed"} /\ t = "Inactive" -> <<"Reviewing", t>>
      [] ev = "Begin" /\ t = "Inactive" /\ e # "Applying" -> <<e, "Active">>
      [] ev \in {"Commit", "Rollback"} /\ t = "Active" /\ e # "Applying" -> <<e, "Ending">>
      [] ev = "Ended" /\ t = "Ending" -> <<e, "Inactive">>
      [] ev = "EndFailed" /\ t = "Ending" -> <<e, "Active">>
      [] ev = "Disconnect" -> <<CASE e = "Planning" -> "Failed"
                                      [] e = "Reviewing" -> "Pending"
                                      [] e = "Applying" -> "Unknown"
                                      [] OTHER -> e, "Inactive">>
      [] OTHER -> Illegal

VARIABLES edits, transaction, failing, saved, current, submitted, undoing, undoable, lastSave
undo == <<undoing, undoable, lastSave>>
vars == <<edits, transaction, failing, saved, current, submitted, undo>>

StepPair(e, t, ev) == Move(e, t, ev)
Transitions == {<<Name(e, t), ev, Name(StepPair(e, t, ev)[1], StepPair(e, t, ev)[2])>> :
                <<e, t, ev>> \in {x \in Phases \X Transactions \X Events : StepPair(x[1], x[2], x[3]) # Illegal}}

Busy(e, t) == e \in {"Planning", "Applying"} \/ t = "Ending"
Tone(e, t) == CASE Busy(e, t) -> "Neutral"
                [] e \in {"Failed", "Unknown"} -> "Error"
                [] OTHER -> "Neutral"
Body(e, t) == "None"
Presentation == {<<Name(e, t), Tone(e, t), Busy(e, t), Body(e, t), "Unchanged", FALSE>> :
                 e \in Phases, t \in Transactions}

TypeOK == edits \in Phases /\ transaction \in Transactions /\ failing \in BOOLEAN /\ saved \in BOOLEAN
          /\ current \in BOOLEAN /\ submitted \in {"Nothing", "Reviewed", "Changed"}
          /\ undoing \in BOOLEAN /\ undoable \in BOOLEAN /\ lastSave \in {"None", "Open", "Saved", "NotSaved", "Unknown"}
Init == edits = "Clean" /\ transaction = "Inactive" /\ failing = FALSE /\ saved = FALSE
        /\ current = FALSE /\ submitted = "Nothing"
        /\ undoing = FALSE /\ undoable = FALSE /\ lastSave = "None"
ServerAnswerIsTrue(ev) == (ev = "Applied" => saved) /\ (ev = "ApplyFailed" => ~saved)
EngineTakes == IF current THEN "Reviewed" ELSE "Nothing"
Fire(ev) ==
    /\ Move(edits, transaction, ev) # Illegal
    /\ ServerAnswerIsTrue(ev)
    /\ ev = "Undo" => undoable
    /\ saved' = (saved /\ ev \notin {"Edit", "Undo", "Apply"})
    /\ edits' = Move(edits, transaction, ev)[1]
    /\ transaction' = Move(edits, transaction, ev)[2]
    /\ failing' = IF ev \in {"PlanFailed", "ApplyFailed", "ApplyUnknown"} \/ (ev = "Disconnect" /\ edits \in {"Planning", "Applying"})
                  THEN TRUE ELSE IF ev \in {"Edit", "Undo", "Discard"} THEN FALSE ELSE failing
    /\ current' = CASE ev \in {"Planned", "Undo"} -> TRUE
                     [] ev \in {"Edit", "Discard", "Disconnect"} -> FALSE
                     [] OTHER -> current
    /\ submitted' = IF ev = "Apply" THEN EngineTakes ELSE submitted
    /\ undoing' = (ev = "Undo" \/ (undoing /\ ev \notin EditResults \cup {"Edit", "Decline", "Discard", "Disconnect"}))
    /\ undoable' \in IF ev = "Applied" THEN BOOLEAN ELSE {undoable /\ ev \notin {"Apply", "Disconnect"}}
    /\ lastSave' = CASE ev = "Apply" -> "Open"
                      [] ev = "Applied" -> "Saved"
                      [] ev = "ApplyFailed" -> "NotSaved"
                      [] ev = "ApplyUnknown" \/ (ev = "Disconnect" /\ edits = "Applying") -> "Unknown"
                      [] OTHER -> lastSave
GridChanges == /\ current /\ ~undoing /\ edits # "Applying"
               /\ current' = FALSE
               /\ UNCHANGED <<edits, transaction, failing, saved, submitted, undo>>
ServerSaves == /\ edits \in {"Applying", "Unknown"} /\ ~saved /\ submitted # "Nothing"
               /\ saved' = TRUE
               /\ UNCHANGED <<edits, transaction, failing, current, submitted, undo>>
Next == ServerSaves \/ GridChanges \/ \E ev \in Events : Fire(ev)
SettleEdits == \E ev \in EditResults : Fire(ev)
SettleTransaction == \E ev \in TransactionResults : Fire(ev)
Spec == Init /\ [][Next]_vars /\ WF_vars(SettleEdits) /\ WF_vars(SettleTransaction)

BusyNeutral == Busy(edits, transaction) => Tone(edits, transaction) = "Neutral"
EmptyNeverFailed == ~(Body(edits, transaction) = "Empty" /\ Tone(edits, transaction) = "Error")
FailureIsNeverApplied == failing => edits # "Clean"
ApplyNeedsNoTransaction == [][edits' = "Applying" /\ edits # "Applying" => transaction = "Inactive"]_vars
FailedMeansNotSaved == edits = "Failed" => ~saved
CleanAfterApplyMeansSaved ==
    [][edits = "Applying" /\ edits' = "Clean" => saved]_vars
NoTransactionDuringApply == edits = "Applying" => transaction = "Inactive"
ApplyNeedsReview == [][edits' = "Applying" /\ edits # "Applying" => edits = "Reviewing"]_vars
OnlyReviewedChangesAreSubmitted == submitted # "Changed"
SavedWereReviewed == [][saved' /\ ~saved => submitted = "Reviewed"]_vars
OnlyTheLastSavedChangesCanBeUndone == undoable => lastSave = "Saved"
AnUndoIsSubmittedAsReviewed == undoing /\ edits = "Applying" => submitted = "Reviewed"
AnUndoNeedsNoTransaction == [][undoing' /\ ~undoing => transaction = "Inactive"]_vars
PlanningEnds == edits = "Planning" ~> edits # "Planning"
ApplyingEnds == edits = "Applying" ~> edits # "Applying"
EndingEnds == transaction = "Ending" ~> transaction # "Ending"
====
