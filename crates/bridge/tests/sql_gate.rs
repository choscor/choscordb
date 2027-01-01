use choscordb_bridge::{ffi, job_gate, sql_execution_gate, sql_execution_range};

fn gate(safety: &str, sql: &str) -> ffi::SqlGateDto {
    let range = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::All, "postgres", "");
    assert!(range.valid);
    sql_execution_gate(
        safety,
        range.reads_only,
        range.confirmation_required,
        &range.unknown_word,
        "Shop",
    )
}

#[test]
fn safety_levels_decide_how_statements_run() {
    assert_eq!(gate("", "SELECT 1").decision, "run");
    assert_eq!(gate("", "DELETE FROM t").decision, "confirm");
    assert_eq!(gate("silent", "DELETE FROM t").decision, "run");
    let all = gate("confirm_all", "SELECT 1");
    assert_eq!(all.decision, "confirm");
    assert_eq!(
        all.message,
        "This connection asks for confirmation before each statement."
    );
    assert_eq!(gate("read_only", "SELECT 1").decision, "run");
    let rejected = gate("read_only", "INSERT INTO t VALUES (1)");
    assert_eq!(rejected.decision, "reject");
    assert!(rejected.message.contains("read-only"));
    let unknown = sql_execution_gate("loose", true, false, "", "Shop");
    assert_eq!(unknown.decision, "reject");
    assert_eq!(unknown.message, "Unknown safety level");
}

#[test]
fn a_misspelled_statement_asks_to_check_the_spelling() {
    assert_eq!(
        gate("", "selct 1").message,
        "ChoscorDB does not know a statement that starts with SELCT. Check the spelling. If you run it, it can change or delete data."
    );
    assert_eq!(
        gate("", "DROP TABLE t").message,
        "This statement can change or delete data in Shop. ChoscorDB cannot undo it."
    );
    assert_eq!(gate("silent", "selct 1").decision, "run");
}

#[test]
fn each_job_asks_and_refuses_in_its_own_words() {
    let restore = job_gate("", ffi::GatedJobDto::Restore);
    assert_eq!(restore.decision, "confirm");
    assert_eq!(restore.title, "Restore database?");
    assert_eq!(
        restore.message,
        "The restore can replace or delete the data that this database has now."
    );
    assert_eq!(restore.accept, "Restore");
    let adds = job_gate("", ffi::GatedJobDto::RestoreNew);
    assert_eq!(adds.title, restore.title);
    assert_eq!(
        adds.message,
        "The restore creates objects and rows in this database. It does not change the objects that exist."
    );
    let refused = job_gate("read_only", ffi::GatedJobDto::Restore);
    assert_eq!(refused.decision, "reject");
    assert_eq!(
        refused.message,
        "This connection is read-only. A restore can change data."
    );
    assert_eq!(job_gate("", ffi::GatedJobDto::Backup).decision, "run");
    assert_eq!(
        job_gate("read_only", ffi::GatedJobDto::Backup).decision,
        "run"
    );
    let backup = job_gate("confirm_all", ffi::GatedJobDto::Backup);
    assert_eq!(
        (backup.decision.as_str(), backup.title.as_str()),
        ("confirm", "Back up database?")
    );
    let file = job_gate("", ffi::GatedJobDto::SqlFile);
    assert_eq!(
        (file.title.as_str(), file.accept.as_str()),
        ("Run SQL file?", "Run SQL file")
    );
}
