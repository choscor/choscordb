---- MODULE StorePaging ----
EXTENDS Naturals, Sequences, TLC

CONSTANTS MaxId, MaxRows, MaxChanges

States == {"Open", "End"}
Events == {"Cut", "More", "Last", "Fail", "Read"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Open" /\ e \in {"Cut", "More", "Fail"} -> "Open"
      [] s = "Open" /\ e = "Last" -> "End"
      [] s = "End" /\ e = "Read" -> "End"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

VARIABLES state, stored, stable, position, shown, changes
vars == <<state, stored, stable, position, shown, changes>>

Ids == 1..MaxId
Least(ids) == CHOOSE id \in ids : \A other \in ids : id <= other
RECURSIVE Ordered(_)
Ordered(ids) == IF ids = {} THEN <<>> ELSE <<Least(ids)>> \o Ordered(ids \ {Least(ids)})
Count(rows, limit) == IF Len(rows) < limit THEN Len(rows) ELSE limit

TypeOK ==
    /\ state \in States
    /\ stored \subseteq Ids /\ stable \subseteq Ids
    /\ position \in 0..MaxId
    /\ shown \in Seq(Ids)
    /\ changes \in 0..MaxChanges
Init ==
    /\ state = "Open" /\ stored \in SUBSET Ids /\ stable = stored
    /\ position = 0 /\ shown = <<>> /\ changes = 0

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)
Following == Ordered({id \in stored : id > position})

Page ==
    /\ state = "Open"
    /\ \E limit \in 1..MaxRows :
        LET sent == Count(Following, limit)
            more == Len(Following) > sent
        IN IF sent = 0
           THEN Fire("Last") /\ UNCHANGED <<position, shown>>
           ELSE \E kept \in 1..sent :
               /\ Fire(IF kept < sent THEN "Cut" ELSE IF more THEN "More" ELSE "Last")
               /\ position' = Following[kept]
               /\ shown' = shown \o SubSeq(Following, 1, kept)
    /\ UNCHANGED <<stored, stable, changes>>
Fail ==
    /\ Fire("Fail")
    /\ UNCHANGED <<stored, stable, position, shown, changes>>
ReadAfterEnd ==
    /\ Fire("Read")
    /\ UNCHANGED <<stored, stable, position, shown, changes>>
Insert ==
    /\ changes < MaxChanges
    /\ \E id \in Ids \ stored : stored' = stored \cup {id}
    /\ changes' = changes + 1
    /\ UNCHANGED <<state, stable, position, shown>>
Delete ==
    /\ changes < MaxChanges
    /\ \E id \in stored : stored' = stored \ {id} /\ stable' = stable \ {id}
    /\ changes' = changes + 1
    /\ UNCHANGED <<state, position, shown>>

Next == Page \/ Fail \/ ReadAfterEnd \/ Insert \/ Delete
Spec == Init /\ [][Next]_vars /\ WF_vars(Page)

RowsStayInOrderAndShowOnce ==
    \A a, b \in 1..Len(shown) : a < b => shown[a] < shown[b]
NoRowIsMissing ==
    state = "End" => \A id \in stable : \E at \in 1..Len(shown) : shown[at] = id
TheListEnds == <>(state = "End")
====
