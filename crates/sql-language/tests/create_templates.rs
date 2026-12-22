use choscordb_driver_api::ErrorKind;
use choscordb_sql_language::{
    CreateTemplate, create_template, create_template_parent, create_template_unavailable,
};

#[test]
fn schema_parents_qualify_new_objects() {
    assert_eq!(
        create_template(CreateTemplate::View, "postgres", "schema", "\"sales\"").unwrap(),
        "CREATE VIEW \"sales\".new_view AS\nSELECT 1 AS value;"
    );
    assert_eq!(
        create_template(CreateTemplate::Table, "mysql", "schema", "`shop`").unwrap(),
        "CREATE TABLE `shop`.new_table (\n  id BIGINT AUTO_INCREMENT PRIMARY KEY\n);"
    );
    assert_eq!(
        create_template(CreateTemplate::Table, "sqlite", "connection", "").unwrap(),
        "CREATE TABLE new_table (\n  id INTEGER PRIMARY KEY\n);"
    );
}

#[test]
fn routines_and_schemas_follow_each_dialect() {
    assert_eq!(
        create_template(CreateTemplate::Procedure, "mariadb", "schema", "`shop`").unwrap(),
        "CREATE PROCEDURE `shop`.new_procedure()\nSELECT 1;"
    );
    assert!(
        create_template(CreateTemplate::Function, "postgres", "database", "")
            .unwrap()
            .starts_with("CREATE FUNCTION new_function()\nRETURNS integer\nLANGUAGE sql")
    );
    assert_eq!(
        create_template(CreateTemplate::Schema, "mysql", "connection", "").unwrap(),
        "CREATE DATABASE new_database;"
    );
    assert_eq!(
        create_template(CreateTemplate::Schema, "postgres", "schema", "\"sales\"").unwrap(),
        "CREATE SCHEMA new_schema;"
    );
}

#[test]
fn unsupported_objects_and_parents_return_reasons() {
    assert_eq!(
        create_template_unavailable(CreateTemplate::Function, "sqlite"),
        Some("SQLite does not support this object type.")
    );
    assert_eq!(
        create_template_unavailable(CreateTemplate::View, "sqlite"),
        None
    );
    let parent = create_template(CreateTemplate::View, "postgres", "table", "\"t\"").unwrap_err();
    assert_eq!(parent.kind, ErrorKind::InvalidInput);
    assert_eq!(
        parent.message,
        "Select a connection, database or schema to create an object."
    );
    let sqlite = create_template(CreateTemplate::Function, "sqlite", "connection", "").unwrap_err();
    assert_eq!(sqlite.kind, ErrorKind::Unsupported);
    assert_eq!(sqlite.message, "SQLite does not support this object type.");
    assert_eq!(
        create_template(CreateTemplate::Table, "unknown", "connection", "")
            .unwrap_err()
            .kind,
        ErrorKind::Unsupported
    );
    assert_eq!(create_template_parent("schema"), Some(true));
    assert_eq!(create_template_parent("column"), None);
    assert_eq!(
        CreateTemplate::from_code("procedure"),
        Some(CreateTemplate::Procedure)
    );
}

#[test]
fn oracle_templates_use_oracle_syntax_and_slash_terminated_program_units() {
    let oracle = |template| create_template(template, "oracle", "schema", "\"HR\"");
    assert_eq!(
        oracle(CreateTemplate::Table).unwrap(),
        "CREATE TABLE \"HR\".new_table (\n  id NUMBER GENERATED ALWAYS AS IDENTITY PRIMARY KEY\n);"
    );
    assert_eq!(
        oracle(CreateTemplate::View).unwrap(),
        "CREATE OR REPLACE VIEW \"HR\".new_view AS\nSELECT 1 AS id FROM dual;"
    );
    let function = oracle(CreateTemplate::Function).unwrap();
    assert_eq!(
        function,
        "CREATE OR REPLACE FUNCTION \"HR\".new_function\nRETURN NUMBER\nIS\nBEGIN\n  RETURN 1;\nEND;\n/"
    );
    let procedure = oracle(CreateTemplate::Procedure).unwrap();
    assert!(procedure.starts_with("CREATE OR REPLACE PROCEDURE \"HR\".new_procedure\n"));
    for unit in [&function, &procedure] {
        assert_eq!(
            choscordb_sql_language::statement_ranges(
                unit,
                choscordb_sql_language::SqlDialect::Oracle
            ),
            vec![0..unit.len()]
        );
    }
    let schema = oracle(CreateTemplate::Schema).unwrap_err();
    assert_eq!(schema.kind, ErrorKind::Unsupported);
    assert_eq!(
        create_template_unavailable(CreateTemplate::Schema, "oracle"),
        Some("Oracle makes a schema for each user. Create a user to get a new schema.")
    );
}

#[test]
fn duckdb_templates_use_macros_and_have_no_procedures() {
    assert_eq!(
        create_template(CreateTemplate::Function, "duckdb", "schema", "\"main\"").unwrap(),
        "CREATE FUNCTION \"main\".new_function(value) AS value + 1;"
    );
    assert_eq!(
        create_template(CreateTemplate::Table, "duckdb", "connection", "").unwrap(),
        "CREATE TABLE new_table (\n  id BIGINT PRIMARY KEY\n);"
    );
    assert_eq!(
        create_template_unavailable(CreateTemplate::Procedure, "duckdb"),
        Some("DuckDB does not support procedures.")
    );
}

#[test]
fn clickhouse_templates_name_the_engine_and_have_no_procedures() {
    let template = |template| create_template(template, "clickhouse", "schema", "\"shop\"");
    assert_eq!(
        template(CreateTemplate::Table).unwrap(),
        "CREATE TABLE \"shop\".new_table (\n  id UInt64,\n  created_at DateTime DEFAULT now()\n)\nENGINE = MergeTree\nORDER BY id;"
    );
    assert_eq!(
        template(CreateTemplate::View).unwrap(),
        "CREATE VIEW \"shop\".new_view AS\nSELECT 1 AS value;"
    );
    assert_eq!(
        template(CreateTemplate::Function).unwrap(),
        "CREATE FUNCTION new_function AS (value) -> value + 1;"
    );
    assert_eq!(
        template(CreateTemplate::Schema).unwrap(),
        "CREATE DATABASE new_database;"
    );
    assert_eq!(
        template(CreateTemplate::Procedure).unwrap_err().message,
        "ClickHouse does not support procedures."
    );
}
