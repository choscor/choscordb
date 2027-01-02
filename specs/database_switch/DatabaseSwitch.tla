---- MODULE DatabaseSwitch ----
EXTENDS Naturals, Sequences, TLC

CONSTANTS Databases, MaxSwitches, MaxQueued

States == {"Settled", "Switching"}
Events == {"Requested", "Reported"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Settled" /\ e = "Requested" -> "Switching"
      [] s = "Switching" /\ e = "Reported" -> "Settled"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

None == "none"
Commands == [kind : {"Switch", "Edit"}, database : Databases]

VARIABLES state, shown, served, tab, queue, reports, switches, saved
vars == <<state, shown, served, tab, queue, reports, switches, saved>>

TypeOK ==
    /\ state \in States
    /\ shown \in Databases /\ served \in Databases /\ tab \in Databases
    /\ queue \in Seq(Commands) /\ Len(queue) <= MaxQueued
    /\ reports \in Seq(Databases)
    /\ switches \in 0..MaxSwitches
    /\ saved \in [meant : Databases \cup {None}, reached : Databases \cup {None}]
Init ==
    /\ state = "Settled"
    /\ shown \in Databases /\ served = shown /\ tab = shown
    /\ queue = <<>> /\ reports = <<>> /\ switches = 0
    /\ saved = [meant |-> None, reached |-> None]

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)
AcceptsChanges == state = "Settled"

OpenTable ==
    /\ tab' = shown
    /\ UNCHANGED <<state, shown, served, queue, reports, switches, saved>>
RequestSwitch(d) ==
    /\ Len(queue) < MaxQueued /\ switches < MaxSwitches /\ Fire("Requested")
    /\ queue' = Append(queue, [kind |-> "Switch", database |-> d])
    /\ switches' = switches + 1
    /\ UNCHANGED <<shown, served, tab, reports, saved>>
ApplyEdit ==
    /\ Len(queue) < MaxQueued /\ AcceptsChanges /\ tab = shown
    /\ queue' = Append(queue, [kind |-> "Edit", database |-> tab])
    /\ UNCHANGED <<state, shown, served, tab, reports, switches, saved>>

Switch ==
    /\ queue # <<>> /\ Head(queue).kind = "Switch"
    /\ served' \in {served, Head(queue).database}
    /\ reports' = Append(reports, served')
    /\ queue' = Tail(queue)
    /\ UNCHANGED <<state, shown, tab, switches, saved>>
SaveEdit ==
    /\ queue # <<>> /\ Head(queue).kind = "Edit"
    /\ saved' = [meant |-> Head(queue).database, reached |-> served]
    /\ queue' = Tail(queue)
    /\ UNCHANGED <<state, shown, served, tab, reports, switches>>
ShowSwitch ==
    /\ reports # <<>> /\ Fire("Reported")
    /\ shown' = Head(reports) /\ reports' = Tail(reports)
    /\ UNCHANGED <<served, tab, queue, switches, saved>>

Next ==
    \/ OpenTable \/ ApplyEdit \/ \E d \in Databases : RequestSwitch(d)
    \/ Switch \/ SaveEdit \/ ShowSwitch
Spec == Init /\ [][Next]_vars /\ WF_vars(Switch \/ SaveEdit) /\ WF_vars(ShowSwitch)

AnEditReachesTheDatabaseOfItsTable == saved.reached = saved.meant
EachSwitchEnds == state = "Switching" ~> state = "Settled"
====
