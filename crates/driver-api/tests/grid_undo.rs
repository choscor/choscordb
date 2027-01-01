use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditDriver, GridEditError, GridEditRequest,
    GridEditRow, Value, grid_undo_request, plan_grid_edits,
};

fn column(name: &str, database_type: &str, key: bool) -> GridEditColumn {
    GridEditColumn {
        name: name.into(),
        result_name: name.into(),
        database_type: database_type.into(),
        key,
        generated: false,
        enum_source_column: String::new(),
        enum_choices: vec![],
    }
}

fn row(id: i64, old: &str, new: &str) -> GridEditRow {
    GridEditRow {
        current: vec![Value::Integer(id), Value::Text(new.into())],
        original: vec![Value::Integer(id), Value::Text(old.into())],
        touched: vec![false, true],
        expressions: vec![],
        inserted: false,
        deleted: false,
    }
}

fn request(rows: Vec<GridEditRow>) -> GridEditRequest {
    GridEditRequest {
        driver: GridEditDriver::Sqlite,
        qualified_name: "\"main\".\"items\"".into(),
        parameter_style: "?".into(),
        reason: String::new(),
        object_read_only: true,
        columns: vec![
            column("id", "integer", true),
            column("title", "text", false),
        ],
        rows,
    }
}

fn undo(request: &GridEditRequest) -> Result<Vec<(String, Vec<Value>)>, GridEditError> {
    let plan = plan_grid_edits(&grid_undo_request(request)?)?;
    Ok(plan
        .statements
        .into_iter()
        .map(|planned| (planned.statement.sql, planned.statement.params))
        .collect())
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

#[test]
fn an_update_goes_back_only_from_the_applied_values() {
    let input = request(vec![row(1, "old", "new"), row(2, "same", "same")]);
    let mut input = input;
    input.rows[1].touched = vec![false, false];
    assert_eq!(
        undo(&input).unwrap(),
        [(
            "UPDATE \"main\".\"items\" SET \"title\" = ? WHERE \"id\" IS ? AND \"title\" IS ?"
                .to_owned(),
            vec![text("old"), Value::Integer(1), text("new")]
        )]
    );
}

#[test]
fn deleted_and_added_rows_come_back_in_reverse_order() {
    let mut deleted = row(1, "gone", "gone");
    deleted.touched = vec![false, false];
    deleted.deleted = true;
    let mut added = row(9, "", "added");
    added.original = vec![];
    added.touched = vec![true, true];
    added.inserted = true;
    let statements = undo(&request(vec![deleted, added])).unwrap();
    assert_eq!(
        statements,
        [
            (
                "DELETE FROM \"main\".\"items\" WHERE \"id\" IS ? AND \"title\" IS ?".to_owned(),
                vec![Value::Integer(9), text("added")]
            ),
            (
                "INSERT INTO \"main\".\"items\" (\"id\", \"title\") VALUES (?, ?)".to_owned(),
                vec![Value::Integer(1), text("gone")]
            ),
        ]
    );
}

#[test]
fn a_change_without_exact_old_and_new_values_is_not_reversible() {
    let mut added = row(0, "", "added");
    added.original = vec![];
    added.inserted = true;
    assert_eq!(
        undo(&request(vec![added])).unwrap_err(),
        GridEditError::AddedValueUnknown
    );
    let mut deleted = row(1, "gone", "gone");
    deleted.deleted = true;
    let mut partial = request(vec![deleted]);
    partial.object_read_only = false;
    assert_eq!(undo(&partial).unwrap_err(), GridEditError::NotReversible);
    partial.object_read_only = true;
    partial.columns[0].generated = true;
    assert_eq!(undo(&partial).unwrap_err(), GridEditError::NotReversible);
}

#[test]
fn an_added_row_with_a_value_from_the_database_says_how_to_remove_it() {
    for touched in [vec![true, false], vec![false, true]] {
        let mut added = row(9, "", "");
        added.original = vec![];
        added.touched = touched;
        added.inserted = true;
        let error = undo(&request(vec![added])).unwrap_err();
        assert_eq!(error, GridEditError::AddedValueUnknown);
        assert!(error.message().contains("delete it and apply"));
    }
}

#[test]
fn a_value_that_the_database_chose_does_not_guard_the_undo() {
    let mut edited = row(1, "old", "");
    edited.expressions = vec![None, Some(GridCellExpression::CurrentTimestamp)];
    let statements = undo(&request(vec![edited])).unwrap();
    assert_eq!(
        statements,
        [(
            "UPDATE \"main\".\"items\" SET \"title\" = ? WHERE \"id\" IS ?".to_owned(),
            vec![text("old"), Value::Integer(1)]
        )]
    );
}
