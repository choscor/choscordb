use choscordb_bridge::*;

fn cell(kind: ffi::CellKindDto, text: &str, integer: i64) -> ffi::CopyCellDto {
    ffi::CopyCellDto {
        selected: true,
        original: ffi::CellDto {
            kind,
            text: text.into(),
            integer,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn request(format: &str, sources: [&str; 2], driver: &str) -> ffi::CopyRequestDto {
    ffi::CopyRequestDto {
        rows: vec![ffi::CopyRowDto {
            cells: vec![
                cell(ffi::CellKindDto::Integer, "", 5),
                cell(ffi::CellKindDto::Text, "it's", 0),
            ],
        }],
        resolutions: vec![],
        byte_budget: 4096,
        valid_unicode: true,
        format: format.into(),
        columns: vec!["id".into(), "name".into()],
        source_tables: sources.iter().map(|source| (*source).into()).collect(),
        driver: driver.into(),
    }
}

#[test]
fn tsv_stays_the_default_copy_format() {
    let result = render_copy_policy(request("tsv", ["", ""], "sqlite"));
    assert_eq!(result.error, "");
    assert_eq!(result.text, "5\tit's");
}

#[test]
fn markdown_and_csv_with_header_use_column_names() {
    let result = render_copy_policy(request("markdown", ["", ""], ""));
    assert_eq!(result.text, "| id | name |\n| --- | --- |\n| 5 | it's |\n");
    let result = render_copy_policy(request("csv_header", ["", ""], "sqlite"));
    assert_eq!(result.text, "\"id\",\"name\"\r\n\"5\",\"it's\"\r\n");
}

#[test]
fn sql_insert_uses_the_one_source_table_and_driver_dialect() {
    let result = render_copy_policy(request(
        "sql_insert",
        ["\"public\".\"users\"", "\"public\".\"users\""],
        "postgres",
    ));
    assert_eq!(result.error, "");
    assert_eq!(
        result.text,
        "INSERT INTO \"public\".\"users\" (\"id\", \"name\") VALUES (5, E'it''s');\n"
    );
}

#[test]
fn sql_insert_from_two_tables_is_a_typed_error() {
    let result = render_copy_policy(request(
        "sql_insert",
        ["\"public\".\"users\"", "\"public\".\"orders\""],
        "postgres",
    ));
    assert_eq!(result.text, "");
    assert_eq!(result.error, CLIPBOARD_SQL_TABLE_REQUIRED);
}

#[test]
fn a_copy_failure_carries_the_message_from_rust() {
    let mut source = request("tsv", ["", ""], "sqlite");
    source.rows[0].cells[0].original.kind = ffi::CellKindDto::Deferred;
    assert_eq!(
        render_copy_policy(source).error,
        "Large values cannot be copied from the grid. Export the result to copy the complete value."
    );
}

#[test]
fn a_deferred_load_failure_names_its_action() {
    const OVER: u64 = 8 * 1024 * 1024 + 1;
    let copy = deferred_assembler_new("blob", false, OVER, 0, false);
    assert_eq!(
        deferred_assembler_initial_error(&copy),
        "Complete values exceed the 8 MiB copy loading limit."
    );
    let json = deferred_assembler_new("blob", false, OVER, 0, true);
    assert_eq!(
        deferred_assembler_initial_error(&json),
        "The complete JSON view exceeds the 8 MiB loading limit."
    );
    let mut stale = deferred_assembler_new("text", false, 2, 0, false);
    assert_eq!(deferred_assembler_initial_error(&stale), "");
    let reply = deferred_assembler_push(&mut stale, "text", 1, 2, b"k", true);
    assert!(!reply.complete);
    assert_eq!(reply.error, "Invalid or stale complete value chunk.");
}

#[test]
fn copy_formats_are_listed_by_rust() {
    let codes = copy_format_options()
        .into_iter()
        .map(|option| option.code)
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        [
            "tsv",
            "csv",
            "csv_header",
            "markdown",
            "html",
            "sql_insert",
            "json"
        ]
    );
}
