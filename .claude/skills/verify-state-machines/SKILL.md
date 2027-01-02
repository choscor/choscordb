---
name: verify-state-machines
description: Model-check the ChoscorDB state machines with TLA+ and prove that the Rust code conforms. Use when a change touches a `*_machine.rs` file, `specs/`, the connection actor (`crates/core/src/actor.rs`), the catalog route (`crates/core/src/catalog.rs`) or the connection trace tests. Also use it when you must show that a query always ends, or that a timeout or cancel never shows as success. Also use it when you must show that navigator reads stay on the query session during an open transaction.
---

# Verify the state machines

ChoscorDB keeps the state machines of its screens in Rust (`crates/core/src/*_machine.rs`).
Each machine has a TLA+ spec in `specs/<family>/` and a `transitions.json` table.
This skill tells you if your change touches verified code and how to run the full check.
It also tells you how to read a failure and how to change the verification.

## The promises

The strongest target is the connection actor and the query machine.
The actor runs a `tokio::select!` loop where a cancel, a timeout, a completion, a disconnect and catalog session failures can occur in any order.
Unit tests reach only the orders that they script. TLC checks every order of the model with two query labels in each configuration.

| Promise (TLA+ name) | Harm if it breaks |
| --- | --- |
| A query that starts always ends (`RunsTerminate`, `CancellingEnds`, `ConnectingEnds`) | The results pane shows a spinner that never stops. |
| A cancelled or timed-out query never shows as completed (`FailureNeverCompletes`) | The user trusts a partial or absent result. |
| A cancel or a timeout passes through `Cancelling` (`CancelThroughCancelling`) | The UI skips the state that blocks a second run. |
| Each failure is reported once (`FailuresAreReported`) | A failure is silent. |
| Each emitted query state is a legal step of `Query.tla` (`QueryStatesFollowQueryMachine`) | The UI gets a state that its presentation does not expect. |
| During an open transaction, navigator reads use the query session (`CatalogFollowsTransaction`) | A read on the catalog session waits on the locks of the user's own transaction, or shows a schema without the user's uncommitted DDL. |
| A new run starts only after the actor ends the open result on the same session (`OneRunPerSession`) | The replaced query never ends. Its spinner and its history entry stay open. |
| A database switch occurs only outside an open transaction (`SwitchOutsideTransaction`) | The switch closes the old session and silently rolls back the user's work. |
| A change of a table goes only to the database that holds the table (`AnEditReachesTheDatabaseOfItsTable`) | After a database switch, a change that the user made in one database is written into another database. |
| The workspace closes only after each connection ended and the history is stored (`TheFlushFollowsTheLastConnection`, `ACleanCloseKeepsTheHistory`) | The last history entries are lost, or a transaction stays open on the server. |
| A database switch ends each open result first (`SwitchEndsOpenRuns`) | A result of the old database arrives after the switch, or never ends. |
| An assistant's change runs only after the person approves that same statement, and never after access ends (`ChangeNeedsApproval`, `ApprovalIsForThisStatement`) | An AI assistant changes data that the person did not agree to. |
| Run all runs each statement or says how many did not run (`EachStatementRunsOrIsReported`) | The user believes that a statement ran, but it did not. |
| A second run cannot replace a script that still runs (`ARunningScriptIsNotReplaced`) | The rest of the script is lost. |
| A data search is complete only if it searched each table (`CompleteMeansEachTableWasSearched`, `EachTableIsSearchedOrReportedAtTheEnd`) | The user trusts that a value is absent, but a table was not searched. |
| A data search that the user stops always ends (`AStopEndsASearchEvenWhenTheDatabaseHangs`) | The search keeps its load on the database. |
| A data search says "cancelled" only if the user cancelled it (`CancelledMeansThatTheUserCancelled`) | A database switch or a closed connection looks like the user's own action. |

The other families (`key_restore`, `panel`, `grid_edit`, `backup`, `migration`, `export`, `updater`, `profile_form`, `profile_test`, `pin`, `plan`, `recovery`, `history`, `component`, `shutdown`, `password_save`) have the same check.
Their properties are in `specs/<family>/<Spec>.cfg`. Examples are `AFinishedCopyIsWhole` and `LeftTablesAreReported` (migration), `OnlyAReadRuns` and `AStoppedRunIsNeverShown` (plan), `NoTransactionDuringApply` and `FailedMeansNotSaved` (grid edit), `TrustNeedsApproval` (profile test) and `FailureNeverSucceeds` (export, updater).

## How the check works

The check has four links. Each link stops a different kind of drift.

1. `crates/core/tests/state_machines/*.rs` compares Rust `step`, `present` and `read_session` with each row of `transitions.json`.
2. `python3 scripts/ci/tla.py check` makes TLC compare `transitions.json` with the spec. It then checks every invariant and liveness property in each `.cfg`.
3. `crates/core/tests/connection_traces.rs` runs the real connection actor with a fake driver and writes `target/tla-traces/*.ndjson`.
4. `python3 scripts/ci/tla.py traces` makes TLC accept each trace as a behavior of `Connection.tla`.

Links 1 and 2 bind the pure Rust functions to the spec. Links 3 and 4 bind the concurrent actor to the spec.
`quality.py` runs links 2 and 4 as the `tla-check` and `tla-traces` stages.

## Does your change touch verified code?

The sync commit is the last commit where a person confirmed that the specs describe the covered code.

Sync commit: `5f1548bb73af6a329fed2ec58531c1042c079a6c`

Run this command. If it prints a file, your change touches verified code. Then run the check.

```sh
git diff --name-only 5f1548bb73af6a329fed2ec58531c1042c079a6c -- specs crates/core/src/connection_machine.rs crates/core/src/query_machine.rs crates/core/src/panel_machine.rs crates/core/src/grid_edit_machine.rs crates/core/src/reviewed_edits.rs crates/core/src/shutdown_machine.rs crates/core/src/shutdown.rs crates/core/src/password_save_machine.rs crates/core/src/password_save.rs crates/bridge/src/closing.rs crates/core/src/export_machine.rs crates/core/src/updater_machine.rs crates/core/src/profile_form_machine.rs crates/core/src/profile_test_machine.rs crates/core/src/pin_machine.rs crates/core/src/plan_machine.rs crates/core/src/plan_measure.rs crates/core/src/actor/plan.rs crates/core/src/signal_machine.rs crates/core/src/sql_file_machine.rs crates/core/src/actor/sql_file.rs crates/core/src/backup_machine.rs crates/core/src/actor/backup.rs crates/core/src/migration_machine.rs crates/core/src/actor/migration_session.rs crates/core/src/actor/migration_source.rs crates/core/src/actor/migration_target.rs crates/core/src/actor/new_objects.rs crates/core/src/actor/script_backup.rs crates/core/src/actor/script_restore.rs crates/core/src/backup_archive.rs crates/core/src/operation.rs crates/core/src/event_channel.rs crates/bridge/src/event_forwarder.rs crates/core/src/recovery_machine.rs crates/core/src/row_panel_machine.rs crates/core/src/related_rows_machine.rs crates/core/src/run_all_machine.rs crates/core/src/edit_outcome.rs crates/core/src/grid_history.rs crates/update/src/component.rs crates/update/src/component_machine.rs crates/core/src/actor.rs crates/core/src/actor/edit.rs crates/core/src/catalog.rs crates/core/src/database_switch_machine.rs crates/core/tests/state_machines crates/core/tests/connection_traces.rs scripts/ci/tla.py crates/nosql/src/store_session_machine.rs crates/nosql/src/session.rs crates/nosql/src/session crates/nosql/src/cursor.rs crates/nosql/src/cursor crates/core/src/actor/store_backup.rs crates/core/src/actor/store_copy.rs crates/driver-redis/src/key_restore_machine.rs crates/driver-redis/src/transfer.rs crates/nosql/src/transfer.rs
```

### Coverage record

| Family | Spec and table | Rust code that the spec describes | Conformance test |
| --- | --- | --- | --- |
| connection | `specs/connection/Connection.tla`, `Connection.cfg`, `ConnectionObjectRead.tla` and `.cfg`, `ConnectionTrace.tla` and `.cfg`, `transitions.json` (`transitions`, `read_sessions`) | `connection_machine.rs`: `step`, `read_session`. `actor.rs`: `run` (the select loop: `idle_cancel`, `idle_timeout`, `object_cancelled`, `object_timed_out`, the shutdown drain, the transaction refresh after a statement, the `Execute` arm and the `SwitchDatabase` arm), `failure`, `fail_queued_queries`, `end_queued_history`, `close_active`, `send`, `EventSink::query_state`, `open_session`. `catalog.rs`: `CatalogRoute::reads`, `CatalogRoute::follow`, `run` | `state_machines/connection.rs`, `connection_traces.rs` |
| query | `specs/query/Query.tla`, `transitions.json` | `query_machine.rs`: `step`, `present`, `failure_path`, `direct_failure`, `result_state`, `starts_tracking` | `state_machines/query.rs` |
| panel | `specs/panel/Panel.tla`, `transitions.json` (`transitions`, `settlements`) | `panel_machine.rs`: `step`, `present`, `settle`, `observe` | `state_machines/panel.rs` |
| grid_edit | `specs/grid_edit/GridEdit.tla`, `transitions.json` | `grid_edit_machine.rs`: `step`, `present`. `reviewed_edits.rs`: `approved`. `edit_outcome.rs`: `classify`, `apply`. `actor/edit.rs`: `run`. The spec holds that only the last saved change has an undo. `desktop/app/query_workspace_edit.cpp` keeps that undo. The spec does not model `undo_rule`, which has a test for each input | `state_machines/grid_edit.rs`, `tests/desktop/grid_undo_workspace_test.cpp`, `crates/core/tests/engine.rs`, `crates/core/tests/postgres_disconnect.rs` |
| export | `specs/export/Export.tla`, `transitions.json` | `export_machine.rs`: `step`, `present`, `present_import`, `present_sql_file`, `present_backup`, `present_migration` | `state_machines/operations.rs` |
| updater | `specs/updater/Updater.tla`, `transitions.json` | `updater_machine.rs`: `step`, `present` | `state_machines/operations.rs` |
| profile_form | `specs/profile_form/ProfileForm.tla`, `transitions.json` | `profile_form_machine.rs`: `step`. `profile_dialog_form.cpp` sends each event | `state_machines/operations.rs`, `tests/desktop/connection_dialog_states_test.cpp` |
| profile_test | `specs/profile_test/ProfileTest.tla`, `transitions.json` | `profile_test_machine.rs`: `step`, `present` | `state_machines/operations.rs` |
| recovery | `specs/recovery/Recovery.tla`, `transitions.json` (`transitions`, `effects`) | `recovery_machine.rs`: `step`, `restored`, `editable`, `can_close`. The caller is `desktop/app/workspace_recovery.cpp` | `state_machines/recovery.rs`, `tests/desktop/recovery_test.cpp` |
| row_panel | `specs/row_panel/RowPanel.tla`, `transitions.json` (`transitions`, `effects`) | `row_panel_machine.rs`: `step`. The caller is `desktop/widgets/row_panel/row_panel.cpp`. The spec assumes that the type parser accepts a saved draft | `state_machines/row_panel.rs`, `tests/desktop/row_panel_workspace_test.cpp` |
| related_rows | `specs/related_rows/RelatedRows.tla`, `transitions.json` (`transitions`, `effects`) | `related_rows_machine.rs`: `step`, `RelatedRowsPanel::choose`, `RelatedRowsPanel::reply`. The caller is `desktop/app/related_rows_controller.cpp`. The spec assumes that each request gets one reply | `state_machines/related_rows.rs`, `tests/desktop/related_rows_workspace_test.cpp` |
| run_all | `specs/run_all/RunAll.tla`, `transitions.json` | `run_all_machine.rs`: `step`, `RunAll::start`, `RunAll::report`. The caller is `desktop/app/query_workspace_statements.cpp`. The spec assumes that the engine ends each statement or connection | `state_machines/run_all.rs`, `crates/core/tests/remaining_rows.rs`, `tests/desktop/navigator_run_modes_workspace_test.cpp` |
| history | `specs/history/History.tla`, `transitions.json` | `grid_history.rs`: `record`, `undo`, `redo`, `clear`. The caller is `desktop/models/result_table_model_history.cpp`. The spec has the byte limit but not the limit of 200 steps, which has a unit test | `state_machines/history.rs`, `tests/desktop/grid_history_test.cpp` |
| component | `specs/component/Component.tla`, `transitions.json` | `crates/update/src/component_machine.rs`: `step`. `component.rs`: `start`, `supervise`, `cancel`, `install` | Unit tests in `component_machine.rs` and `component.rs` |
| sql_file | `specs/sql_file/SqlFile.tla`, `transitions.json` | `sql_file_machine.rs`: `step`. `actor/sql_file.rs`: `run_file`, `run_statement`. `operation.rs`: `Stops`. The spec does not model a `COMMIT` that the file contains | `state_machines/sql_file.rs`, `crates/core/tests/background_job_faults.rs` |
| backup | `specs/backup/Backup.tla`, `transitions.json` (`transitions`, `ends`) | `backup_machine.rs`: `step`, `ended`. `actor/backup.rs`: `perform`, `write`, `publish`, `event_of`. `backup.rs`: `job`, `check_written_backup`. `script_restore.rs`: `run`, which gives `Lost` when objects can stay. The spec does not model a cut file that has an end marker | `state_machines/backup.rs`, `crates/core/tests/backup.rs`, `crates/core/tests/script_backup.rs`, and the backup tests in `mysql_features.rs`, `postgres_features.rs` and `duckdb.rs` |
| migration | `specs/migration/Migration.tla`, `transitions.json` | `migration_machine.rs`: `step`. `actor/new_objects.rs`: `perform`, `undo`. `actor/migration_target.rs` and `actor/script_restore.rs`: `work`. `actor/migration_source.rs` and `actor/store_copy.rs`: `run`. `actor/store_backup.rs`: `write_file`, `run_copy`. The spec does not model how a value changes from one type to another. The column type copies test that | `state_machines/migration.rs`, `crates/core/tests/migration.rs`, `crates/core/tests/column_types/copies.rs`, `crates/core/tests/column_types/store_backups.rs` |
| signal | `specs/signal/Signal.tla`, `transitions.json` | `signal_machine.rs`: `step`. `event_channel.rs`: `EventSignal`, `EventSender`. `crates/bridge/src/event_forwarder.rs`: `send`, `take`. `crates/bridge/src/lib.rs`: `drain_events`. `desktop/bridge/engine_adapter_events.cpp`: `waitForEvents` | Unit tests in `signal_machine.rs` and `event_channel.rs`, `crates/bridge/tests` |
| pin | `specs/pin/Pin.tla`, `transitions.json` | `pin_machine.rs`: `step`, `present` | `state_machines/operations.rs` |
| store_session | `specs/store_session/StoreSession.tla`, `transitions.json` | `crates/nosql/src/store_session_machine.rs`: `step`. `crates/nosql/src/session.rs`: `fire`, `work`, `stop`, `supervised`, `close` | Unit tests in `store_session_machine.rs`. `crates/nosql/src/session/tests.rs` runs the real session with a fake server |
| store_paging | `specs/store_paging/StorePaging.tla`, `transitions.json` | `crates/nosql/src/cursor.rs`: `read` | `crates/nosql/src/cursor/tests.rs` walks each page order with a fake server and compares each step with the table |
| key_restore | `specs/key_restore/KeyRestore.tla`, `transitions.json` | `crates/driver-redis/src/key_restore_machine.rs`: `step`, `KeyLedger::record`. `crates/driver-redis/src/transfer.rs`: `restore`, `remove`. The spec does not model a new key that expires and that another client makes again before the undo | `key_restore_machine.rs` compares each step with the table. `crates/driver-redis/tests/key_restore.rs` breaks each command of a restore and its undo |
| assistant | `specs/assistant/Assistant.tla` and `.cfg` (one call), `AssistantPair.tla` and `.cfg` (two calls), `transitions.json` | `assistant_machine.rs`: `step` and the access rules. `assistant.rs`: `Run`. `assistant/questions.rs`: `Questions`. `assistant/policy.rs` | `state_machines/assistant.rs`, `crates/core/tests/assistant.rs` |
| plan | `specs/plan/Plan.tla`, `transitions.json` (`transitions`, `gates`) | `plan_machine.rs`: `step`, `present`, `gate`. `plan_measure.rs`: `measure_plan`, `stop_plan`. `actor/plan.rs`: `answer`, `measured`. The caller is `desktop/app/query_workspace_explain.cpp`. The spec does not model how `reads_only` classifies a statement, or a function with side effects that a `SELECT` calls | `state_machines/plan.rs`, `crates/core/tests/plan_timings.rs` |
| shutdown | `specs/shutdown/Shutdown.tla`, `Shutdown.cfg`, `transitions.json`, `faults.json` | `shutdown_machine.rs`: `step`, `refusal`. `shutdown.rs`: `Shutdown`. `crates/bridge/src/closing.rs`: `begin_shutdown`, `observe`. The caller is `desktop/bridge/engine_adapter.cpp` | `state_machines/operations.rs`, unit tests in `shutdown.rs`, `tests/desktop/history_test.cpp` |
| password_save | `specs/password_save/PasswordSave.tla`, `PasswordSave.cfg`, `transitions.json`, `faults.json` | `password_save_machine.rs`: `step`. `password_save.rs`: `PasswordSave::store`, `Engine::follow_password_save`. The spec does not model an undo of the delete | `state_machines/operations.rs`, `crates/core/tests/credentials.rs` |
| database_switch | `specs/database_switch/DatabaseSwitch.tla`, `DatabaseSwitch.cfg`, `transitions.json`, `faults.json` | `database_switch_machine.rs`: `step`, `accepts_changes`. `profiles.rs`: the switch request and the changes that it refuses. `recovery.rs`: the rule that gives the database of a table tab. The callers are `desktop/app/main_window_databases.cpp` and `desktop/app/object_explorer.cpp` | `state_machines/operations.rs`, `crates/core/tests/switch_session.rs`, `tests/desktop/sql_text_commands_test.cpp` |
| data_search | `specs/data_search/DataSearch.tla`, `DataSearch.cfg`, `transitions.json`, `faults.json` | `data_search_machine.rs`: `step`. `data_search/ledger.rs`: `Ledger`. `data_search/run.rs`: the search job. `jobs.rs`: `observe`, `Lane::Search`. The spec has a database that can stop to answer at any time | `state_machines/data_search.rs`, `crates/core/tests/data_search_faults.rs` |

The harness is `scripts/ci/tla.py`, `scripts/ci/test_tla.py` and `crates/core/tests/state_machines/table.rs`.

These model steps map to code:

- `Statement` is a statement command (`Execute` without an object, `NextResult`, `Fetch`, `Release`). The trace recorder writes it in `Recorder::execute` and `Recorder::fetch`.
- `TransactionChange` is `route.follow(state)` after a statement in `actor.rs` `run`. It needs a `Statement` first.
- `TransactionReport` is the `Event::TransactionState` that the `Execute` error path sends. After a cancel that the database hears, it comes during `Cancelling`.
- `Drain` is `failure(..., ErrorKind::Disconnected)` after the loop ends, and `fail_queued_queries`.
- `Interrupt` and `Settle` are `failure_path` for `ErrorKind::Cancelled` and `ErrorKind::Timeout`. When the database does not stop the query in time, `Drain` ends it with `ErrorKind::Disconnected`.
- `CatalogOpen`, `CatalogOpenFail`, `CatalogRetry`, `CatalogLost` and `Read` are the catalog session task in `catalog.rs`.
- `Replace` is `close_active` when the cursor closes without an error. `Fail` covers the close error. The callers are the `Execute`, `SwitchDatabase`, `Release`, `Explain`, `ApplyDdl` and file and table operation arms of `run`.
- `Start` waits for the other SQL label on the session. This is `close_active` before `QueryState::Running` in the `Execute` arm.
- `sql` and `sql2` are two runs on one session. `Recorder::execute` gives the labels in turn. `lastSql` keeps the order of the command queue.
- `Switch` is the success path of the `SwitchDatabase` arm: `close_active` on both slots, `route.follow`, `route.start` and `Event::DatabaseSwitched`.
- `SwitchRefused` is `Event::DatabaseSwitchFailed`: an open transaction, a failed transaction check, a failed profile snapshot or a failed `open_session`.

## Run the check

Install TLC one time with `python3 scripts/ci/tla.py install`.
Exit code 2 of `tla.py` means that Java or the jar is missing. Exit code 1 means a violation, a different table or a rejected trace.
Run the full check from the repository root. It takes about one minute after a build.

```sh
rm -rf target/tla-traces && cargo test -p choscordb-core --locked --test state_machines --test connection_traces && python3 scripts/ci/tla.py check && python3 scripts/ci/tla.py traces
```

Remove `target/tla-traces` first. Otherwise a trace from a deleted test stays and TLC checks it.
Do not put the command in a pipeline. A pipeline can hide the exit code.

## Read a failure

Read each TLC result with the pstack `/pstack:statechart` skill.
It shows an invariant violation as its shortest path in plain words.
When the check passes, it can draw how the machine moves between states.

Find the link that failed. Then use this table.

| What failed | What it means | What to do |
| --- | --- | --- |
| `state_machines` test, for example `step_matches_the_spec_transition_table` | Rust `step`, `present` or `read_session` differs from `transitions.json`. | If you did not intend the change, it is a bug in Rust. Fix the Rust code. If you intended it, follow "Change a machine". |
| `tla.py check` prints `... differs from the spec` | `transitions.json` and the spec `Step`, `Presentation` or `ReadSession` disagree. | Make the spec and the table agree. Then run the check again. |
| `tla.py check` prints `Invariant X is violated` or `Temporal properties were violated` | The design breaks a promise. TLC prints the shortest path. | Treat it as a real bug until you prove otherwise. Tell the path in the words of the code. Do not weaken the property. Only the user can decide that a promise changed. |
| A `connection_traces` test fails | The actor emitted other events than the test expects. | Read the test assertion. This is usually a real actor change. |
| `tla.py traces` prints `the trace is not a behavior of Connection.tla` | The real actor emitted an order of events that the model does not allow. | If the actor order is wrong, it is a bug. If the actor got new correct behavior, the model is incomplete. Add the step to `Connection.tla` with a pointer to the code. Then run `tla.py check` to make sure that every property still holds. |
| TLC reports a parse or semantic error | The spec is invalid. | This is a modeling error. Fix the spec. |

A modeling error is a spec that does not say what the code does.
Each action in the spec must point to code that you can open. One action is one indivisible step in the code.
If you cannot point to the code for an action, the model is wrong, not the code.

## Change a machine

Change the Rust code, the table and the spec in one commit.

1. Change the Rust `step`, `present` or actor code.
2. Run `cargo test -p choscordb-core --locked --test state_machines`. Read which rows differ.
3. Change `specs/<family>/transitions.json` to the new rows. Keep the rows sorted as they are.
   Then add one fault for each new property to `specs/<family>/faults.json` and run `python3 scripts/ci/tla.py faults <family>`.
4. Change the `Step` operator (or `Presentation`, or `ReadSession`) in the spec to agree with the table.
5. If the change adds a state or an event, add it to `States` or `Events` in the spec. Also add it to the table and to `ALL` in Rust.
6. If the actor emits a new event, map it in `Recorder::record` in `connection_traces.rs`. Add an action to `Connection.tla`, and add a trace test.
7. Run the full check.
8. If a property fails, stop. Report the path to the user. Do not change the property to make it pass.
9. Run `cargo test --workspace --locked` and `cargo clippy --workspace --all-targets --locked`.

To add a property, add it to the spec and add an `INVARIANT` or `PROPERTY` line to the `.cfg`.
Then show it fail on a broken variant of the code. A property that you never saw fail proves nothing.

## Move the sync commit

Move the sync commit only after you read the covered code at the new commit.
Also confirm that the specs and the coverage record describe it.
A green check alone is not sufficient: code can get behavior that no trace exercises.
Write the new full commit hash in the two places above, in the same commit as the confirmation or in the next commit.

## Bounds and limits

- `Connection.tla` takes its query labels from the constant `Slots`. The catalog session state is finite.
  - `Connection.cfg` uses `sql` and `sql2`. TLC explores 23,864 distinct states, depth 17, in about 18 seconds.
  - `ConnectionObjectRead.cfg` uses `sql` and `object`. TLC explores 12,788 distinct states, depth 14, in about 10 seconds.
  - `ConnectionTrace.cfg` uses all three labels. One configuration with all three labels has 240,766 distinct states, and its liveness check takes more than ten minutes.
  - Thus TLC does not check an order where `sql2` and `object` are both open.
- The other specs are small and finite. TLC explores each one fully.
- Links 1 and 2 cover the pure functions for all states and events. They do not cover the code that calls them, for example the bridge (`crates/bridge/src/screen_state.rs`) or the C++ screens.
- Link 4 covers the actor only on the thirteen scenarios in `connection_traces.rs`. A trace shows that one real run is a model behavior. It does not show that every run is.
- After a statement, the model lets the transaction change silently. Thus the traces cannot detect a wrong read route after a statement. Only `read_session_matches_the_spec_routing_table` and the trace test assertions catch that case.
- The route decision in `CatalogRoute::reads` occurs when the engine sends the read. The model decides it when the actor emits the result. A transaction change between those two points is not modeled.
- The model has one label for object reads. A new object read that replaces an open object read is not in a trace.
- `close_active` on a completed result whose cursor close fails sends `Failed` after `Completed`. The model frees the slot at `Completed`, so it does not have this step.
- The model treats an unknown transaction state (`Ok(None)`) as an open transaction, as `CatalogRoute::follow` does. The `SwitchDatabase` arm blocks only `Ok(Some(true))`. Thus the model refuses a switch that the actor does when the driver reports an unknown state. The fake driver always reports a known state.
- After a switch, the old catalog task can still run the reads in its queue on the old session. The model does not have the old catalog task.
- `Recovery.tla` treats a save as one step that is stored or that fails. It does not model a process that stops during the storage write.
- `Recovery.tla` proves that edits are stored after the user pauses. Each new edit starts the save timer again.
- TLC runs with `-deadlock`, so it does not report deadlocks. The liveness properties report a run that cannot end.

## Last proof

At the sync commit, this procedure caught these scratch breaks. Each revert made all links pass again.

1. The `Execute` arm did not call `close_active`. The old cursor was dropped, and the replaced query did not end.
   - Link 3 failed: `a_new_run_ends_the_open_result_before_it_starts`.
   - Link 4 failed: TLC rejected `run_replaced.ndjson`, where `sql2` is `Running` while `sql` is `Running`.
   - The `Start` guard on the other label was removed from the spec. Then link 2 failed: `Invariant OneRunPerSession is violated` after Connected, `sql` Queued and Running, `sql2` Queued and Running.
2. The `SwitchDatabase` arm did not block `Ok(Some(true))`.
   - Link 3 failed: `an_open_transaction_refuses_the_database_switch`.
   - Link 4 failed: TLC rejected `switch_database_in_transaction.ndjson` (Connected in a transaction, then `DatabaseSwitched`).
   - With `~TransactionActive` removed from `Switch`, link 2 failed: `Action property SwitchOutsideTransaction is violated` after Connecting, Probing, Connected in a transaction and a switch.
3. The `SwitchDatabase` arm called `close_active` after it sent `DatabaseSwitched`.
   - Link 3 failed: `a_database_switch_ends_the_open_result_before_it_switches`.
   - Link 4 failed: TLC rejected `switch_database.ndjson` (`DatabaseSwitched` while `sql` is `Running`).
   - With the open result guard removed from `Switch`, link 2 failed: `Action property SwitchEndsOpenRuns is violated` in both configurations.
4. An earlier sync commit recorded this break: the guard in `read_session` was narrowed to `transaction_active && catalog == CatalogSession::Open`.
   - Link 1 failed: `read_session_matches_the_spec_routing_table`.
   - Link 3 failed: `an_open_transaction_routes_navigator_reads_to_the_query_session`.
   - Link 4 failed: TLC rejected `catalog_fallback_open_transaction.ndjson`.
   - With the same change in `transitions.json` and `ReadSession`, link 2 failed: `Invariant CatalogFollowsTransaction is violated`.
