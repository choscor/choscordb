---- MODULE KeyRestore ----
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS Keys, MaxChanges

States == {"Foreign", "Ours"}
Events == {"Send", "Refuse", "Delete"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Foreign" /\ e = "Send" -> "Ours"
      [] s = "Ours" /\ e \in {"Refuse", "Delete"} -> "Foreign"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

VARIABLES phase, ledger, theirs, stored, left, flight, refused, changes
vars == <<phase, ledger, theirs, stored, left, flight, refused, changes>>

Phases == {"Checking", "Writing", "Undoing", "Finished", "Unchanged", "Partial"}
Ends == {"Finished", "Unchanged", "Partial"}
Ours == {k \in Keys : ledger[k] = "Ours"}

TypeOK ==
    /\ phase \in Phases /\ ledger \in [Keys -> States]
    /\ theirs \subseteq Keys /\ stored \subseteq Keys /\ left \subseteq Keys
    /\ flight \subseteq Keys /\ refused \subseteq Keys /\ changes \in 0..MaxChanges
Init ==
    /\ phase = "Checking" /\ ledger = [k \in Keys |-> "Foreign"]
    /\ theirs \in SUBSET Keys /\ stored = {} /\ left = Keys
    /\ flight = {} /\ refused = {} /\ changes = 0

Record(keys, e) ==
    /\ \A k \in keys : Allowed(ledger[k], e)
    /\ ledger' = [k \in Keys |-> IF k \in keys THEN Step(ledger[k], e) ELSE ledger[k]]

OthersCreate ==
    /\ changes < MaxChanges /\ changes' = changes + 1
    /\ \E k \in Keys \ (theirs \cup stored) : theirs' = theirs \cup {k}
    /\ UNCHANGED <<phase, ledger, stored, left, flight, refused>>

SendBatch ==
    /\ phase = "Checking" /\ left # {}
    /\ \E batch \in SUBSET left :
        /\ batch # {} /\ batch \cap theirs = {}
        /\ Record(batch, "Send") /\ flight' = batch /\ left' = left \ batch
    /\ phase' = "Writing" /\ refused' = {}
    /\ UNCHANGED <<theirs, stored, changes>>
FindTaken ==
    /\ phase = "Checking" /\ left \cap theirs # {} /\ phase' = "Undoing"
    /\ UNCHANGED <<ledger, theirs, stored, left, flight, refused, changes>>
Stop ==
    /\ phase = "Checking" /\ phase' = "Undoing"
    /\ UNCHANGED <<ledger, theirs, stored, left, flight, refused, changes>>
ServerAnswers ==
    /\ phase = "Writing"
    /\ \E k \in flight :
        /\ flight' = flight \ {k}
        /\ \/ k \notin theirs /\ stored' = stored \cup {k} /\ refused' = refused
           \/ stored' = stored /\ refused' = refused \cup {k}
    /\ UNCHANGED <<phase, ledger, theirs, left, changes>>
ReadAnswers ==
    /\ phase = "Writing" /\ flight = {}
    /\ Record(refused, "Refuse")
    /\ phase' = IF refused = {} THEN "Checking" ELSE "Undoing"
    /\ UNCHANGED <<theirs, stored, left, flight, refused, changes>>
Finish ==
    /\ phase = "Checking" /\ left = {} /\ phase' = "Finished"
    /\ UNCHANGED <<ledger, theirs, stored, left, flight, refused, changes>>
DeleteBatch ==
    /\ phase = "Undoing" /\ Ours # {}
    /\ \E batch \in SUBSET Ours :
        /\ batch # {} /\ Record(batch, "Delete")
        /\ stored' = stored \ batch /\ theirs' = theirs \ batch
    /\ UNCHANGED <<phase, left, flight, refused, changes>>
EndUndo ==
    /\ phase = "Undoing" /\ Ours = {} /\ phase' = "Unchanged"
    /\ UNCHANGED <<ledger, theirs, stored, left, flight, refused, changes>>
Lose ==
    /\ phase \in {"Checking", "Writing", "Undoing"} /\ phase' = "Partial"
    /\ \E written \in SUBSET (flight \ theirs) : stored' = stored \cup written
    /\ UNCHANGED <<ledger, theirs, left, flight, refused, changes>>

Work ==
    \/ SendBatch \/ FindTaken \/ ServerAnswers \/ ReadAnswers \/ Finish \/ DeleteBatch \/ EndUndo
Next == OthersCreate \/ Stop \/ Lose \/ Work
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

EachNewKeyIsInTheLedger == stored \subseteq Ours
UnchangedLeavesNoNewKey == phase = "Unchanged" => stored = {}
AFinishedRestoreHasEachKey == phase = "Finished" => stored = Keys
AKeyHasOneOwner == stored \cap theirs = {}
KeysOfOthersStay == [][theirs \subseteq theirs']_vars
EveryRestoreEnds == <>(phase \in Ends)
====
