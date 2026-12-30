---- MODULE RowPanel ----
EXTENDS Naturals, TLC

CONSTANTS Rows, Values

NoRow == 0
States == {"Closed", "Empty", "Showing", "Editing"}
Events == {"OpenWithRow", "OpenWithoutRow", "Close", "RowChosen", "RowLost", "EditStarted", "EditEnded"}

Illegal == <<"Illegal", "Illegal">>
Move(s, e) ==
    CASE s = "Closed" /\ e = "OpenWithRow" -> <<"Showing", "ShowRow">>
      [] s = "Closed" /\ e = "OpenWithoutRow" -> <<"Empty", "ShowEmpty">>
      [] s = "Closed" /\ e \in {"Close", "RowChosen", "RowLost"} -> <<"Closed", "None">>
      [] s \in {"Empty", "Showing"} /\ e = "Close" -> <<"Closed", "Hide">>
      [] s \in {"Empty", "Showing"} /\ e = "RowChosen" -> <<"Showing", "ShowRow">>
      [] s = "Empty" /\ e = "RowLost" -> <<"Empty", "None">>
      [] s = "Showing" /\ e = "RowLost" -> <<"Empty", "ShowEmpty">>
      [] s = "Showing" /\ e = "EditStarted" -> <<"Editing", "None">>
      [] s = "Editing" /\ e = "EditEnded" -> <<"Showing", "None">>
      [] s = "Editing" /\ e = "Close" -> <<"Closed", "SaveDraftThenHide">>
      [] s = "Editing" /\ e = "RowChosen" -> <<"Showing", "SaveDraftThenShowRow">>
      [] s = "Editing" /\ e = "RowLost" -> <<"Empty", "DropDraftThenShowEmpty">>
      [] OTHER -> Illegal

Legal == {x \in States \X Events : Move(x[1], x[2]) # Illegal}
Transitions == {<<x[1], x[2], Move(x[1], x[2])[1]>> : x \in Legal}
Effects == {<<x[1], x[2], Move(x[1], x[2])[2]>> : x \in Legal}

VARIABLES state, cells, current, shown, painted, editRow, draft, written
vars == <<state, cells, current, shown, painted, editRow, draft, written>>

NoEdit == [row |-> NoRow, value |-> 0]
Saves(effect) == effect \in {"SaveDraftThenShowRow", "SaveDraftThenHide"}

TypeOK ==
    /\ state \in States
    /\ cells \in [Rows -> Values]
    /\ current \in Rows \cup {NoRow}
    /\ shown \in Rows \cup {NoRow}
    /\ painted \in Values \cup {0}
    /\ editRow \in Rows \cup {NoRow}
    /\ draft \in Values \cup {0}

Init ==
    /\ state = "Closed"
    /\ cells \in [Rows -> Values]
    /\ current \in Rows \cup {NoRow}
    /\ shown = NoRow /\ painted = 0
    /\ editRow = NoRow /\ draft = 0
    /\ written = NoEdit

Fire(event, nextCurrent, base) ==
    LET move == Move(state, event)
        effect == move[2]
        target == shown
        saved == IF Saves(effect) THEN [base EXCEPT ![target] = draft] ELSE base
        nextShown == CASE effect \in {"ShowRow", "SaveDraftThenShowRow"} -> nextCurrent
                       [] effect = "None" -> shown
                       [] OTHER -> NoRow
    IN
    /\ move # Illegal
    /\ state' = move[1]
    /\ current' = nextCurrent
    /\ cells' = saved
    /\ shown' = nextShown
    /\ painted' = IF nextShown = NoRow THEN 0 ELSE saved[nextShown]
    /\ written' = IF Saves(effect) THEN [row |-> target, value |-> draft] ELSE NoEdit
    /\ editRow' = NoRow
    /\ draft' = 0

Open == Fire(IF current = NoRow THEN "OpenWithoutRow" ELSE "OpenWithRow", current, cells)
Close == Fire("Close", current, cells)
Choose(row) == row # current /\ Fire("RowChosen", row, cells)
NewPage == \E page \in [Rows -> Values] : Fire("RowLost", NoRow, page)

StartEdit(value) ==
    /\ Move(state, "EditStarted") # Illegal
    /\ state' = Move(state, "EditStarted")[1]
    /\ editRow' = shown
    /\ draft' = value
    /\ written' = NoEdit
    /\ UNCHANGED <<cells, current, shown, painted>>
Type(value) ==
    /\ state = "Editing"
    /\ draft' = value
    /\ written' = NoEdit
    /\ UNCHANGED <<state, cells, current, shown, painted, editRow>>
EndEdit(accepted) ==
    /\ Move(state, "EditEnded") # Illegal
    /\ state' = Move(state, "EditEnded")[1]
    /\ cells' = IF accepted THEN [cells EXCEPT ![shown] = draft] ELSE cells
    /\ painted' = cells'[shown]
    /\ written' = IF accepted THEN [row |-> shown, value |-> draft] ELSE NoEdit
    /\ editRow' = NoRow
    /\ draft' = 0
    /\ UNCHANGED <<current, shown>>

GridChange(row, value) ==
    /\ cells' = [cells EXCEPT ![row] = value]
    /\ painted' = IF shown = row THEN value ELSE painted
    /\ written' = NoEdit
    /\ UNCHANGED <<state, current, shown, editRow, draft>>

Next ==
    \/ Open \/ Close \/ NewPage
    \/ \E row \in Rows : Choose(row)
    \/ \E value \in Values : StartEdit(value) \/ Type(value)
    \/ \E accepted \in BOOLEAN : EndEdit(accepted)
    \/ \E row \in Rows, value \in Values : GridChange(row, value)
Spec == Init /\ [][Next]_vars

ThePanelShowsTheGridRow == state \in {"Showing", "Editing"} => shown = current /\ shown # NoRow
AnEmptyPanelMeansNoRow == state = "Empty" => current = NoRow /\ shown = NoRow
ThePanelShowsTheGridValue == shown # NoRow => painted = cells[shown]
ADraftHasOneRow == (state = "Editing") = (editRow # NoRow)
ADraftStaysOnItsRow == editRow # NoRow => editRow = shown
ASaveGoesToTheEditedRow ==
    [][written' # NoEdit => written'.row = editRow /\ cells'[editRow] = draft]_vars
ASaveChangesOneRow ==
    [][written' # NoEdit => \A row \in Rows : row # editRow => cells'[row] = cells[row]]_vars
ARowChangeKeepsTheDraft ==
    [][state = "Editing" /\ current' # current /\ current' # NoRow => written' = [row |-> editRow, value |-> draft]]_vars
ACloseKeepsTheDraft ==
    [][state = "Editing" /\ state' = "Closed" => written' = [row |-> editRow, value |-> draft]]_vars
ANewPageGetsNoDraft == [][state = "Editing" /\ current' = NoRow => written' = NoEdit]_vars
====
