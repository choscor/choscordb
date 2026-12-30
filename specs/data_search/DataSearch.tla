---- MODULE DataSearch ----
EXTENDS Naturals, FiniteSets, TLC

CONSTANT Tables

Coverages == {"Full", "Partial"}
States == {"Ready", "Listing", "Choosing", "Searching", "Reopening",
           "Complete", "Incomplete", "Cancelled", "Failed"}
Events == {"Start", "Listed", "Next", "Searched", "Unfinished", "Lost",
           "Reopened", "Exhausted", "Capped", "Cancel", "Broken"}
Ends == {"Complete", "Incomplete", "Cancelled", "Failed"}
Active == States \ Ends

Illegal == <<"Illegal", "Illegal">>
Step(c, s, e) ==
    CASE s = "Ready" /\ e = "Start" -> <<"Listing", c>>
      [] s = "Listing" /\ e = "Listed" -> <<"Choosing", c>>
      [] s = "Choosing" /\ e = "Next" -> <<"Searching", c>>
      [] s = "Choosing" /\ e = "Exhausted" ->
            <<IF c = "Full" THEN "Complete" ELSE "Incomplete", c>>
      [] s = "Choosing" /\ e = "Capped" -> <<"Incomplete", "Partial">>
      [] s = "Searching" /\ e = "Searched" -> <<"Choosing", c>>
      [] s = "Searching" /\ e = "Unfinished" -> <<"Choosing", "Partial">>
      [] s = "Searching" /\ e = "Lost" -> <<"Reopening", "Partial">>
      [] s = "Reopening" /\ e = "Reopened" -> <<"Choosing", c>>
      [] s \in Active /\ e = "Cancel" -> <<"Cancelled", c>>
      [] s \in Active /\ e = "Broken" -> <<"Failed", c>>
      [] OTHER -> Illegal
Allowed(c, s, e) == Step(c, s, e) # Illegal
Transitions ==
    {<<c, s, e, Step(c, s, e)[1], Step(c, s, e)[2]>> :
        <<c, s, e>> \in {t \in Coverages \X States \X Events : Allowed(t[1], t[2], t[3])}}

VARIABLES phase, coverage, listed, current, searched, reported, cancelled, closing, ends, hangs
vars == <<phase, coverage, listed, current, searched, reported, cancelled, closing, ends, hangs>>

All == 1..Tables
Current == IF current = 0 THEN {} ELSE {current}
Visited == searched \cup reported \cup Current
Waiting == listed \ Visited

TypeOK ==
    /\ phase \in States /\ coverage \in Coverages
    /\ listed \in SUBSET All /\ current \in 0..Tables
    /\ searched \in SUBSET All /\ reported \in SUBSET All
    /\ cancelled \in BOOLEAN /\ closing \in BOOLEAN /\ ends \in 0..2
    /\ hangs \in BOOLEAN
Init ==
    /\ phase = "Ready" /\ coverage = "Full"
    /\ listed = {} /\ current = 0 /\ searched = {} /\ reported = {}
    /\ cancelled = FALSE /\ closing = FALSE /\ ends = 0 /\ hangs = FALSE

Fire(e) ==
    /\ Allowed(coverage, phase, e)
    /\ phase' = Step(coverage, phase, e)[1]
    /\ coverage' = Step(coverage, phase, e)[2]
    /\ ends' = IF phase' \in Ends THEN ends + 1 ELSE ends
Environment == <<cancelled, closing, hangs>>

Start ==
    /\ phase = "Ready" /\ Fire("Start")
    /\ UNCHANGED <<listed, current, searched, reported, Environment>>
PressCancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ UNCHANGED <<phase, coverage, listed, current, searched, reported, closing, ends, hangs>>
CloseConnection ==
    /\ ~closing /\ closing' = TRUE
    /\ UNCHANGED <<phase, coverage, listed, current, searched, reported, cancelled, ends, hangs>>
DatabaseHangs ==
    /\ ~hangs /\ hangs' = TRUE
    /\ UNCHANGED <<phase, coverage, listed, current, searched, reported, cancelled, closing, ends>>

List ==
    /\ phase = "Listing" /\ Fire("Listed")
    /\ listed' \in SUBSET All
    /\ UNCHANGED <<current, searched, reported, Environment>>
Take ==
    /\ phase = "Choosing" /\ Waiting # {} /\ Fire("Next")
    /\ current' \in Waiting
    /\ UNCHANGED <<listed, searched, reported, Environment>>
FinishTable ==
    /\ phase = "Searching" /\ Fire("Searched")
    /\ searched' = searched \cup Current /\ current' = 0
    /\ UNCHANGED <<listed, reported, Environment>>
StopTable ==
    /\ phase = "Searching"
    /\ Fire("Unfinished") \/ Fire("Lost")
    /\ reported' = reported \cup Current /\ current' = 0
    /\ UNCHANGED <<listed, searched, Environment>>
Reopen ==
    /\ phase = "Reopening" /\ Fire("Reopened")
    /\ UNCHANGED <<listed, current, searched, reported, Environment>>
Finish ==
    /\ phase = "Choosing" /\ Waiting = {} /\ Fire("Exhausted")
    /\ UNCHANGED <<listed, current, searched, reported, Environment>>
ReachMatchLimit ==
    /\ phase = "Choosing" /\ Waiting # {} /\ Fire("Capped")
    /\ reported' = reported \cup Waiting
    /\ UNCHANGED <<listed, current, searched, Environment>>

End(e) ==
    /\ Fire(e)
    /\ IF phase' \in Ends
        THEN reported' = reported \cup Waiting \cup Current
        ELSE reported' = reported
    /\ current' = 0
    /\ UNCHANGED <<listed, searched, Environment>>
NoticeCancel ==
    /\ phase \in {"Listing", "Choosing", "Searching", "Reopening"} /\ cancelled
    /\ End("Cancel")
NoticeClose ==
    /\ phase \in {"Listing", "Choosing", "Searching", "Reopening"} /\ closing
    /\ End("Broken")
ListingFails == phase = "Listing" /\ End("Broken")
ReopeningFails == phase = "Reopening" /\ End("Broken")
EndByEngine == closing /\ End("Broken")

Answer ==
    /\ ~hangs
    /\ List \/ FinishTable \/ StopTable \/ Reopen \/ ListingFails \/ ReopeningFails
Choose == Take \/ Finish \/ ReachMatchLimit
Stop ==
    \/ NoticeCancel
    \/ NoticeClose \/ EndByEngine
Next == Start \/ PressCancel \/ CloseConnection \/ DatabaseHangs \/ Answer \/ Choose \/ Stop
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Answer) /\ WF_vars(Choose) /\ WF_vars(Stop)

CompleteMeansEachTableWasSearched ==
    phase = "Complete" => /\ searched = listed /\ reported = {}
IncompleteMeansATableIsMissing ==
    phase = "Incomplete" => listed \ searched # {}
EachTableIsSearchedOrReportedAtTheEnd ==
    phase \in Ends => searched \cup reported = listed /\ searched \cap reported = {}
CoverageIsFullOnlyWithoutAGap ==
    phase \in Active /\ reported # {} => coverage = "Partial"
ASearchEndsOneTime == ends <= 1
NothingChangesAfterAnEnd ==
    [][(phase \in Ends) => (phase' = phase /\ searched' = searched /\ reported' = reported /\ ends' = ends)]_vars
ACancelNeverEndsAsCompleteByItself ==
    [][(NoticeCancel \/ NoticeClose \/ EndByEngine) => phase' \in {"Cancelled", "Failed"}]_vars
ASearchEndsWhenTheDatabaseAnswers == [](~hangs) => <>(phase \in Ends)
AStopEndsASearchEvenWhenTheDatabaseHangs == (cancelled \/ closing) ~> phase \in Ends
====
