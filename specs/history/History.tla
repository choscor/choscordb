---- MODULE History ----
EXTENDS Naturals, Sequences, TLC

CONSTANTS MaxVersion

Limit == 3
Sizes == 1..(Limit + 1)
Records == [n \in Sizes |-> "Record" \o ToString(n)]
Events == {Records[n] : n \in Sizes} \cup {"Undo", "Redo", "Clear"}
SizeOf(e) == CHOOSE n \in Sizes : Records[n] = e

RECURSIVE Sum(_)
Sum(s) == IF s = <<>> THEN 0 ELSE Head(s) + Sum(Tail(s))
Last(s) == s[Len(s)]
Front(s) == SubSeq(s, 1, Len(s) - 1)
RECURSIVE Trim(_, _)
Trim(s, size) == IF Sum(s) + size > Limit THEN Trim(Tail(s), size) ELSE s

Lists == UNION {[1..n -> 1..Limit] : n \in 0..Limit}
Pairs == {p \in Lists \X Lists : Sum(p[1]) + Sum(p[2]) <= Limit}

Illegal == <<"Illegal">>
Step(d, u, e) ==
    CASE e \in {"Undo"} -> IF d = <<>> THEN Illegal ELSE <<Front(d), Append(u, Last(d))>>
      [] e \in {"Redo"} -> IF u = <<>> THEN Illegal ELSE <<Append(d, Last(u)), Front(u)>>
      [] e \in {"Clear"} -> <<<<>>, <<>>>>
      [] OTHER -> IF SizeOf(e) > Limit THEN <<<<>>, <<>>>>
                  ELSE <<Append(Trim(d, SizeOf(e)), SizeOf(e)), <<>>>>

RECURSIVE Listed(_)
Listed(s) == IF s = <<>> THEN "" ELSE ToString(Head(s)) \o
             (IF Len(s) > 1 THEN ", " \o Listed(Tail(s)) ELSE "")
Name(p) == "Steps { done: [" \o Listed(p[1]) \o "], undone: [" \o Listed(p[2]) \o "] }"
States == {Name(p) : p \in Pairs}
Legal == {x \in Pairs \X Events : Step(x[1][1], x[1][2], x[2]) # Illegal}
Transitions == {<<Name(x[1]), x[2], Name(Step(x[1][1], x[1][2], x[2]))>> : x \in Legal}

VARIABLES doc, latest, done, undone, ids, stored, past, future
vars == <<doc, latest, done, undone, ids, stored, past, future>>

Without(f, gone) == [i \in DOMAIN f \ gone |-> f[i]]
Range(s) == {s[i] : i \in 1..Len(s)}
Kept(s, n) == SubSeq(s, Len(s) - n + 1, Len(s))

TypeOK ==
    /\ doc \in 0..MaxVersion /\ latest \in 0..MaxVersion
    /\ <<done, undone>> \in Pairs
    /\ Len(ids[1]) = Len(done) /\ Len(ids[2]) = Len(undone)
Init ==
    /\ doc = 0 /\ latest = 0
    /\ done = <<>> /\ undone = <<>> /\ ids = <<<<>>, <<>>>>
    /\ stored = <<>> /\ past = <<>> /\ future = <<>>

Move(e) == LET next == Step(done, undone, e) IN
    /\ next # Illegal
    /\ done' = next[1]
    /\ undone' = next[2]

Record(size) ==
    LET kept == IF size > Limit THEN <<>> ELSE Kept(ids[1], Len(Trim(done, size)))
        dropped == (Range(ids[1]) \ Range(kept)) \cup Range(ids[2])
        id == latest + 1
        recorded == size <= Limit
    IN
    /\ latest < MaxVersion
    /\ Move(Records[size])
    /\ latest' = id
    /\ doc' = id
    /\ ids' = <<IF recorded THEN Append(kept, id) ELSE kept, <<>>>>
    /\ stored' = IF recorded
                 THEN [i \in (DOMAIN stored \ dropped) \cup {id} |->
                          IF i = id THEN doc ELSE stored[i]]
                 ELSE Without(stored, dropped)
    /\ past' = Append(past, doc)
    /\ future' = <<>>

Undo ==
    /\ Move("Undo")
    /\ LET id == Last(ids[1]) IN
        /\ ids' = <<Front(ids[1]), Append(ids[2], id)>>
        /\ doc' = stored[id]
        /\ stored' = [stored EXCEPT ![id] = doc]
    /\ past' = Front(past)
    /\ future' = Append(future, doc)
    /\ UNCHANGED latest

Redo ==
    /\ Move("Redo")
    /\ LET id == Last(ids[2]) IN
        /\ ids' = <<Append(ids[1], id), Front(ids[2])>>
        /\ doc' = stored[id]
        /\ stored' = [stored EXCEPT ![id] = doc]
    /\ past' = Append(past, doc)
    /\ future' = Front(future)
    /\ UNCHANGED latest

NewPage ==
    /\ latest < MaxVersion
    /\ Move("Clear")
    /\ latest' = latest + 1
    /\ doc' = latest + 1
    /\ ids' = <<<<>>, <<>>>>
    /\ stored' = <<>>
    /\ past' = <<>>
    /\ future' = <<>>

Next == (\E size \in Sizes : Record(size)) \/ Undo \/ Redo \/ NewPage
Spec == Init /\ [][Next]_vars

StoredStepsAreTheHistory == DOMAIN stored = Range(ids[1]) \cup Range(ids[2])
WithinTheLimit == Sum(done) + Sum(undone) <= Limit
UndoNeverCrossesANewPage == Len(done) <= Len(past) /\ Len(undone) = Len(future)
UndoGivesThePreviousContent == [][Undo => doc' = Last(past)]_vars
RedoGivesTheUndoneContent == [][Redo => doc' = Last(future)]_vars
ANewEditCanBeUndone == [][\A size \in 1..Limit : Record(size) => done' # <<>>]_vars
====
