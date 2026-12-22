---- MODULE Component ----
EXTENDS Naturals, TLC

CONSTANT MaxRuns

States == {"Idle", "Downloading", "Installing", "Failed"}
Events == {"Start", "Fetched", "Installed", "Cancelled", "Fail"}
Busy(s) == s \in {"Downloading", "Installing"}

Illegal == "Illegal"
Step(s, e) ==
    CASE e = "Start" /\ ~Busy(s) -> "Downloading"
      [] e = "Fetched" /\ s = "Downloading" -> "Installing"
      [] e = "Installed" /\ s = "Installing" -> "Idle"
      [] e = "Cancelled" /\ Busy(s) -> "Idle"
      [] e = "Fail" /\ Busy(s) -> "Failed"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

VARIABLES state, run, worker, cancelled, good, file
vars == <<state, run, worker, cancelled, good, file>>

NoWorker == [run |-> 0, at |-> "None"]
Workers == {"Fetching", "Unpacking"}

TypeOK ==
    /\ state \in States
    /\ run \in 0..MaxRuns
    /\ worker \in {NoWorker} \cup [run : 1..MaxRuns, at : Workers]
    /\ cancelled \in SUBSET (1..MaxRuns)
    /\ good \in BOOLEAN
    /\ file \in {"None", "Verified", "Wrong"}
Init ==
    /\ state = "Idle" /\ run = 0 /\ worker = NoWorker
    /\ cancelled = {} /\ good = FALSE /\ file = "None"

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)
Working(at) == worker # NoWorker /\ worker.at = at

Start ==
    /\ run < MaxRuns
    /\ Fire("Start")
    /\ run' = run + 1
    /\ worker' = [run |-> run + 1, at |-> "Fetching"]
    /\ good' \in BOOLEAN
    /\ UNCHANGED <<cancelled, file>>
Cancel ==
    /\ run > 0
    /\ cancelled' = cancelled \cup {run}
    /\ UNCHANGED <<state, run, worker, good, file>>
Fetched ==
    /\ Working("Fetching")
    /\ worker.run \notin cancelled
    /\ Fire("Fetched")
    /\ worker' = [worker EXCEPT !.at = "Unpacking"]
    /\ UNCHANGED <<run, cancelled, good, file>>
Installed ==
    /\ Working("Unpacking")
    /\ good
    /\ Fire("Installed")
    /\ worker' = NoWorker
    /\ file' = IF good THEN "Verified" ELSE "Wrong"
    /\ UNCHANGED <<run, cancelled, good>>
Stopped ==
    /\ worker # NoWorker
    /\ worker.run \in cancelled
    /\ Fire("Cancelled")
    /\ worker' = NoWorker
    /\ UNCHANGED <<run, cancelled, good, file>>
Broken ==
    /\ worker # NoWorker
    /\ Fire("Fail")
    /\ worker' = NoWorker
    /\ UNCHANGED <<run, cancelled, good, file>>

Worker == Fetched \/ Installed \/ Stopped \/ Broken
Next == Start \/ Cancel \/ Worker
Spec == Init /\ [][Next]_vars /\ WF_vars(Worker)

BusyHasAWorker == Busy(state) <=> worker # NoWorker
TheWorkerBelongsToTheLatestRun == worker # NoWorker => worker.run = run
OnlyAVerifiedFileIsInstalled == file # "Wrong"
ACancelStopsOnlyItsOwnRun == [][Start => run' \notin cancelled']_vars
EveryRunEnds == Busy(state) ~> ~Busy(state)
====
