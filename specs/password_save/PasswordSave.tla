---- MODULE PasswordSave ----
EXTENDS Naturals, TLC

CONSTANT MaxEdits

States == {"Waiting", "Storing", "Stored", "Refused", "Dropped"}
Events == {"Connected", "ConnectionEnded", "Store", "Refuse"}

Illegal == "Illegal"
Step(s, e) ==
    CASE s = "Waiting" /\ e = "Connected" -> "Storing"
      [] s = "Waiting" /\ e = "ConnectionEnded" -> "Dropped"
      [] s = "Storing" /\ e = "Store" -> "Stored"
      [] s = "Storing" /\ e = "Refuse" -> "Refused"
      [] OTHER -> Illegal
Allowed(s, e) == Step(s, e) # Illegal
Transitions == {<<s, e, Step(s, e)>> : <<s, e>> \in {p \in States \X Events : Allowed(p[1], p[2])}}

Logins == {"asked", "other"}
Passwords == {"old", "typed", "newer"}
Profiles == [exists : BOOLEAN, edits : 0..MaxEdits, login : Logins, password : Passwords]

VARIABLES state, profile, accepted, storeWorks, reported
vars == <<state, profile, accepted, storeWorks, reported>>

TypeOK ==
    /\ state \in States /\ profile \in Profiles
    /\ accepted \in BOOLEAN /\ storeWorks \in BOOLEAN /\ reported \in BOOLEAN
Init ==
    /\ state = "Waiting"
    /\ profile = [exists |-> TRUE, edits |-> 0, login |-> "asked", password |-> "old"]
    /\ accepted \in BOOLEAN /\ storeWorks \in BOOLEAN /\ reported = FALSE

Fire(e) == Allowed(state, e) /\ state' = Step(state, e)

Connect ==
    /\ accepted /\ Fire("Connected")
    /\ UNCHANGED <<profile, accepted, storeWorks, reported>>
ConnectionEnds ==
    /\ Fire("ConnectionEnded")
    /\ UNCHANGED <<profile, accepted, storeWorks, reported>>
SameLogin == profile.exists /\ profile.login = "asked" /\ profile.password = "old"
Store ==
    /\ SameLogin /\ storeWorks /\ Fire("Store")
    /\ profile' = [profile EXCEPT !.password = "typed"]
    /\ UNCHANGED <<accepted, storeWorks, reported>>
Refuse ==
    /\ ~(SameLogin /\ storeWorks) /\ Fire("Refuse") /\ reported' = TRUE
    /\ UNCHANGED <<profile, accepted, storeWorks>>

CanEdit == profile.exists /\ profile.edits < MaxEdits
Rename ==
    /\ CanEdit /\ profile' = [profile EXCEPT !.edits = @ + 1]
    /\ UNCHANGED <<state, accepted, storeWorks, reported>>
ChangeLogin ==
    /\ CanEdit /\ profile' = [profile EXCEPT !.edits = @ + 1, !.login = "other"]
    /\ UNCHANGED <<state, accepted, storeWorks, reported>>
ChangePassword ==
    /\ CanEdit /\ profile' = [profile EXCEPT !.edits = @ + 1, !.password = "newer"]
    /\ UNCHANGED <<state, accepted, storeWorks, reported>>
Delete ==
    /\ profile.exists /\ profile' = [profile EXCEPT !.exists = FALSE]
    /\ UNCHANGED <<state, accepted, storeWorks, reported>>

Next ==
    \/ Connect \/ ConnectionEnds \/ Store \/ Refuse
    \/ Rename \/ ChangeLogin \/ ChangePassword \/ Delete
Spec == Init /\ [][Next]_vars /\ WF_vars(Connect \/ ConnectionEnds) /\ WF_vars(Store \/ Refuse)

OnlyAWorkingPasswordIsStored == profile.password = "typed" => accepted
ARefusalIsReported == state = "Refused" => reported
ADeletedConnectionStaysDeleted == [][~profile.exists => ~profile'.exists]_vars
AnEditIsKept == [][profile'.edits >= profile.edits]_vars
ANewerPasswordIsKept == [][profile.password = "newer" => profile'.password = "newer"]_vars
ThePasswordGoesToTheServerThatAcceptedIt ==
    [][profile'.password = "typed" /\ profile.password # "typed" => profile'.login = "asked"]_vars
EachSaveEnds == <>(state \in {"Stored", "Refused", "Dropped"})
====
