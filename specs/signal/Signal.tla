---- MODULE Signal ----
EXTENDS Naturals, Sequences, TLC

CONSTANTS MaxEvents, Capacity, Budget, Senders

States == {"Idle", "Raised", "Delivered", "Closed"}
Events == {"Raise", "Wake", "Acknowledge", "Close"}

Illegal == "Illegal"
Step(p, a) ==
    CASE a = "Raise" /\ p = "Idle" -> "Raised"
      [] a = "Wake" /\ p = "Raised" -> "Delivered"
      [] a = "Acknowledge" /\ p \in {"Raised", "Delivered"} -> "Idle"
      [] a = "Close" /\ p # "Closed" -> "Closed"
      [] OTHER -> Illegal
Allowed(p, a) == Step(p, a) # Illegal
After(p, a) == IF Allowed(p, a) THEN Step(p, a) ELSE p
Transitions == {<<p, a, Step(p, a)>> : <<p, a>> \in {q \in States \X Events : Allowed(q[1], q[2])}}

VARIABLES phase, posted, waiter, sent, queue, raising, raw, ready, converted, reader, full, shown
vars == <<phase, posted, waiter, sent, queue, raising, raw, ready, converted, reader, full, shown>>

Outstanding == Len(raw) + Len(ready)
HasCapacity == Outstanding < Budget

TypeOK ==
    /\ phase \in States
    /\ posted \in 0..(MaxEvents + Budget + 2)
    /\ waiter \in {"Waiting", "Ended"}
    /\ sent \in 0..MaxEvents
    /\ raising \in 0..Senders
    /\ converted \in BOOLEAN
    /\ reader \in {"Idle", "Reading", "Taken"}
    /\ full \in BOOLEAN
Init ==
    /\ phase = "Idle" /\ posted = 0 /\ waiter = "Waiting"
    /\ sent = 0 /\ queue = <<>> /\ raising = 0
    /\ raw = <<>> /\ ready = <<>> /\ converted = FALSE
    /\ reader = "Idle" /\ full = FALSE /\ shown = <<>>

Send ==
    /\ sent < MaxEvents /\ Len(queue) < Capacity /\ raising < Senders
    /\ sent' = sent + 1
    /\ queue' = Append(queue, sent + 1)
    /\ raising' = raising + 1
    /\ UNCHANGED <<phase, posted, waiter, raw, ready, converted, reader, full, shown>>
SenderRaises ==
    /\ raising > 0
    /\ raising' = raising - 1
    /\ phase' = After(phase, "Raise")
    /\ UNCHANGED <<posted, waiter, sent, queue, raw, ready, converted, reader, full, shown>>

Wake ==
    /\ waiter = "Waiting" /\ Allowed(phase, "Wake")
    /\ phase' = Step(phase, "Wake")
    /\ posted' = posted + 1
    /\ UNCHANGED <<waiter, sent, queue, raising, raw, ready, converted, reader, full, shown>>
WaiterEnds ==
    /\ waiter = "Waiting" /\ phase = "Closed"
    /\ waiter' = "Ended"
    /\ UNCHANGED <<phase, posted, sent, queue, raising, raw, ready, converted, reader, full, shown>>

StartReading ==
    /\ reader = "Idle" /\ posted > 0
    /\ posted' = posted - 1
    /\ phase' = After(phase, "Acknowledge")
    /\ reader' = "Reading"
    /\ UNCHANGED <<waiter, sent, queue, raising, raw, ready, converted, full, shown>>
Read ==
    /\ reader = "Reading" /\ HasCapacity /\ queue # <<>>
    /\ raw' = Append(raw, Head(queue))
    /\ queue' = Tail(queue)
    /\ UNCHANGED <<phase, posted, waiter, sent, raising, ready, converted, reader, full, shown>>
Take ==
    /\ reader = "Reading" /\ (~HasCapacity \/ queue = <<>>)
    /\ full' = (~HasCapacity /\ ready # <<>>)
    /\ shown' = shown \o ready
    /\ ready' = <<>>
    /\ reader' = "Taken"
    /\ UNCHANGED <<phase, posted, waiter, sent, queue, raising, raw, converted>>
FinishReading ==
    /\ reader = "Taken"
    /\ phase' = IF full THEN After(phase, "Raise") ELSE phase
    /\ full' = FALSE
    /\ reader' = "Idle"
    /\ UNCHANGED <<posted, waiter, sent, queue, raising, raw, ready, converted, shown>>

Convert ==
    /\ raw # <<>> /\ ~converted
    /\ ready' = Append(ready, Head(raw))
    /\ raw' = Tail(raw)
    /\ converted' = TRUE
    /\ UNCHANGED <<phase, posted, waiter, sent, queue, raising, reader, full, shown>>
ConverterRaises ==
    /\ converted
    /\ converted' = FALSE
    /\ phase' = After(phase, "Raise")
    /\ UNCHANGED <<posted, waiter, sent, queue, raising, raw, ready, reader, full, shown>>

Close ==
    /\ reader = "Idle" /\ Allowed(phase, "Close")
    /\ phase' = Step(phase, "Close")
    /\ UNCHANGED <<posted, waiter, sent, queue, raising, raw, ready, converted, reader, full, shown>>

Sending == Send \/ SenderRaises
Waiting == Wake \/ WaiterEnds
Reading == StartReading \/ Read \/ Take \/ FinishReading
Converting == Convert \/ ConverterRaises
Next == Sending \/ Waiting \/ Reading \/ Converting \/ Close
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Sending) /\ WF_vars(Waiting) /\ WF_vars(Reading) /\ WF_vars(Converting)

Open == phase # "Closed"
EventsStayInOrder == shown = [i \in 1..Len(shown) |-> i]
TheReaderKeepsItsBudget == Outstanding <= Budget
WakesDoNotCollect == posted <= 2
EachEventIsShown == \A n \in 1..MaxEvents : (sent >= n /\ Open) ~> (Len(shown) >= n \/ ~Open)
CloseEndsTheWaiter == (phase = "Closed") ~> (waiter = "Ended")
AClosedSignalStaysClosed == [][phase = "Closed" => phase' = "Closed"]_vars
====
