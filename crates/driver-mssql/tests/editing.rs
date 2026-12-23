#[path = "support/server.rs"]
mod server;

use choscordb_driver_api::*;
use choscordb_driver_mssql::SqlServerDriver;
use server::{BUDGET, connect, drain, rows, text, unique};
use std::collections::BTreeMap;

async fn table(connection: &mut dyn Connection, name: &str) -> ObjectId {
    let schemas = connection.load_metadata(None).await.unwrap();
    let mut parent = None;
    for wanted in ["dbo", "Tables", name] {
        let objects = match parent.take() {
            None => schemas.clone(),
            Some(id) => connection.load_metadata(Some(id)).await.unwrap(),
        };
        parent = objects
            .into_iter()
            .find(|object| object.name == wanted)
            .map(|object| object.id);
        assert!(parent.is_some(), "{wanted}");
    }
    parent.unwrap()
}

fn request(target: &EditTarget, original: Vec<Vec<Value>>) -> GridEditRequest {
    let width = target.columns.len();
    GridEditRequest {
        driver: GridEditDriver::SqlServer,
        qualified_name: target.qualified_name.clone(),
        parameter_style: target.parameter_style.clone(),
        reason: target.reason.clone(),
        object_read_only: false,
        columns: target
            .columns
            .iter()
            .map(|column| GridEditColumn {
                name: column.name.clone(),
                result_name: column.name.clone(),
                database_type: column.database_type.clone(),
                key: column.key,
                generated: column.generated,
                enum_source_column: String::new(),
                enum_choices: Vec::new(),
            })
            .collect(),
        rows: original
            .into_iter()
            .map(|row| GridEditRow {
                current: row.clone(),
                original: row,
                touched: vec![false; width],
                expressions: vec![None; width],
                inserted: false,
                deleted: false,
            })
            .collect(),
    }
}

async fn apply(
    connection: &mut dyn Connection,
    request: &GridEditRequest,
) -> Result<EditBatchSummary> {
    let plan = plan_grid_edits(request).unwrap();
    let batch = EditBatch {
        statements: plan
            .statements
            .into_iter()
            .map(|planned| planned.statement)
            .collect(),
    };
    connection.apply_edit_stream(batch.into()).await
}

async fn data(connection: &mut dyn Connection, object: &ObjectId) -> Vec<Row> {
    let mut cursor = connection
        .open_object(object, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    let rows = drain(&mut *cursor).await.unwrap();
    cursor.close().await.unwrap();
    rows
}

const TYPES: &str = "id int IDENTITY PRIMARY KEY, a tinyint, b smallint, c bigint, d bit, e real, f float, g decimal(18,6), h money, i smallmoney, j date, k time(7), l datetime2(7), m datetime, n smalldatetime, o datetimeoffset(7), p uniqueidentifier, q char(5), r varchar(20), s nvarchar(20), t nvarchar(max), u xml, v text COLLATE Latin1_General_CI_AS, w ntext COLLATE Latin1_General_CI_AS, x AS (b + 1), y rowversion";

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn grid_edits_match_and_change_every_type() {
    let mut connection = connect().await;
    let connection = &mut *connection;
    let name = unique("edits");
    rows(connection, &format!("CREATE TABLE {name} ({TYPES})")).await;
    let object = table(connection, &name).await;
    let target = connection.inspect_edit_target(&object).await.unwrap();
    assert_eq!(target.key_columns, ["id"]);
    let generated: Vec<_> = target
        .columns
        .iter()
        .filter(|column| column.generated)
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(generated, ["id", "x", "y"]);

    let values = [
        Value::Integer(200),
        Value::Integer(-5),
        Value::Integer(9_007_199_254_740_993),
        Value::Bool(true),
        Value::Real(1.25),
        Value::Real(0.1),
        text("12345678901.123456"),
        text("-12.3456"),
        text("1.5"),
        text("2024-02-29"),
        text("10:20:30.1234567"),
        text("2024-02-29 10:20:30.1234567"),
        text("2024-02-29 10:20:30.997"),
        text("2024-02-29 10:20"),
        text("2024-02-29 10:20:30.1234567 +05:30"),
        text("6F9619FF-8B86-D011-B42D-00C04FC964FF"),
        text("abc"),
        text("it's 界"),
        text("naïve 界"),
        text(&"long é ".repeat(900)),
        text("<a>1</a>"),
        text("old text"),
        text("old ntext"),
    ];
    let mut insert = request(&target, vec![vec![Value::Null; target.columns.len()]]);
    insert.rows[0].inserted = true;
    for (index, value) in values.into_iter().enumerate() {
        insert.rows[0].current[index + 1] = value;
        insert.rows[0].touched[index + 1] = true;
    }
    apply(connection, &insert).await.unwrap();

    let stored = data(connection, &object).await;
    assert_eq!(stored[0][8], Value::Decimal("-12.3456".into()));
    assert_eq!(
        stored[0][13],
        Value::Timestamp("2024-02-29 10:20:30.997".into())
    );
    assert_eq!(stored[0][19], text("naïve 界"));
    let mut readable = stored.clone();
    readable[0][20] = text(&"long é ".repeat(900));
    let mut update = request(&target, readable);
    update.rows[0].current[1] = Value::Null;
    update.rows[0].touched[1] = true;
    update.rows[0].current[19] = text("changed");
    update.rows[0].touched[19] = true;
    update.rows[0].expressions[10] = Some(GridCellExpression::CurrentDate);
    update.rows[0].touched[10] = true;
    apply(connection, &update).await.unwrap();
    let changed = data(connection, &object).await;
    assert_eq!(changed[0][1], Value::Null);
    assert_eq!(changed[0][19], text("changed"));
    assert_ne!(changed[0][10], stored[0][10]);

    let conflict = apply(connection, &update).await.unwrap_err();
    assert!(
        conflict.message.contains("Edit conflict"),
        "{}",
        conflict.message
    );

    let mut long = request(&target, changed.clone());
    long.rows[0].original[20] = text(&"long é ".repeat(900));
    long.rows[0].current[18] = text(&"x".repeat(40));
    long.rows[0].touched[18] = true;
    let truncated = apply(connection, &long).await.unwrap_err();
    assert_eq!(
        truncated.vendor_code.as_deref(),
        Some("2628"),
        "{}",
        truncated.message
    );
    assert_eq!(data(connection, &object).await[0][18], changed[0][18]);

    let mut delete = request(&target, changed);
    delete.rows[0].original[20] = text(&"long é ".repeat(900));
    delete.rows[0].deleted = true;
    apply(connection, &delete).await.unwrap();
    assert!(data(connection, &object).await.is_empty());
    rows(connection, &format!("DROP TABLE {name}")).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn a_batch_is_one_transaction() {
    let mut connection = connect().await;
    let connection = &mut *connection;
    let name = unique("batch");
    rows(
        connection,
        &format!("CREATE TABLE {name} (id int PRIMARY KEY); INSERT INTO {name} VALUES (1)"),
    )
    .await;
    let statement = |id: i64| EditStatement {
        sql: format!("INSERT INTO {name} (id) VALUES (@P1)"),
        params: vec![Value::Integer(id)],
        expected_rows: None,
    };
    let batch = EditBatch {
        statements: vec![statement(2), statement(1)],
    };
    let error = connection
        .apply_edit_stream(batch.clone().into())
        .await
        .unwrap_err();
    assert_eq!(error.failed_statement, Some(1));
    let count = format!("SELECT count(*) FROM {name}");
    assert_eq!(
        rows(connection, &count).await,
        vec![vec![Value::Integer(1)]]
    );
    rows(connection, "BEGIN TRANSACTION").await;
    let error = connection
        .apply_edit_stream(batch.into())
        .await
        .unwrap_err();
    assert_eq!(error.message, EDITS_NEED_NO_TRANSACTION);
    connection.rollback().await.unwrap();
    rows(connection, &format!("DROP TABLE {name}")).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn query_results_are_editable_when_the_shape_is_proven() {
    let mut connection = connect().await;
    let connection = &mut *connection;
    let name = unique("shape");
    rows(
        connection,
        &format!(
            "CREATE TABLE {name} (id int PRIMARY KEY, flag bit NOT NULL, up int NULL REFERENCES {name} (id))"
        ),
    )
    .await;
    let columns = || vec!["id".to_owned(), "flag".into(), "up".into()];
    let typed = || vec!["ID".to_owned(), "Flag".into(), "up".into()];
    for (sql, editable) in [
        (format!("SELECT TOP 5 * FROM [dbo].[{name}]"), true),
        (
            format!("SELECT ID, Flag, up FROM {name} WHERE id > 1"),
            true,
        ),
        (format!("SELECT id, flag, up FROM {name} -- note"), false),
        (format!("SELECT DISTINCT id, flag, up FROM {name}"), false),
    ] {
        let names = if sql.contains("ID") {
            typed()
        } else {
            columns()
        };
        let target = connection.inspect_edit_query(&sql, names).await.unwrap();
        assert_eq!(
            target.reason.is_empty(),
            editable,
            "{sql}: {}",
            target.reason
        );
        if editable {
            assert_eq!(target.source_columns, columns());
        }
    }
    let cells = connection
        .inspect_result_cells(None, &format!("SELECT * FROM {name}"), columns())
        .await
        .unwrap();
    assert!(cells[1].boolean);
    assert_eq!(cells[1].nullable, Some(false));
    assert_eq!(cells[2].fk_target_column, "id");
    rows(connection, &format!("DROP TABLE {name}")).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn imports_stop_skip_or_update_on_conflict() {
    let mut connection = connect().await;
    let connection = &mut *connection;
    let name = unique("import");
    rows(
        connection,
        &format!(
            "CREATE TABLE {name} (id int PRIMARY KEY, label nvarchar(20), bin varbinary(8), at datetime2(0)); INSERT INTO {name} VALUES (1, 'old', NULL, NULL)"
        ),
    )
    .await;
    let columns: Vec<_> = [
        ("id", "int", true),
        ("label", "nvarchar(20)", false),
        ("bin", "varbinary(8)", false),
        ("at", "datetime2(0)", false),
    ]
    .into_iter()
    .map(|(name, kind, key)| ImportColumn {
        name: name.into(),
        database_type: kind.into(),
        key,
    })
    .collect();
    let target = format!("\"dbo\".\"{name}\"");
    for (conflict, expected) in [
        (ImportConflict::Stop, None),
        (ImportConflict::Skip, Some((vec![0, 1], "old"))),
        (ImportConflict::Update, Some((vec![1, 1], "new"))),
    ] {
        let sql = row_import_sql(
            GridEditDriver::SqlServer,
            &target,
            &columns,
            &["id".into()],
            conflict,
        )
        .unwrap();
        let statements = ["1", "2"]
            .into_iter()
            .map(|id| {
                let row = vec![
                    Some(id.into()),
                    Some("new".into()),
                    Some("\\x00ff".into()),
                    Some("2024-02-29 01:02:03".into()),
                ];
                row_import_statement(GridEditDriver::SqlServer, &sql, &columns, row).unwrap()
            })
            .collect();
        let result = connection
            .apply_edit_stream(EditBatch { statements }.into())
            .await;
        match expected {
            None => assert_eq!(result.unwrap_err().vendor_code.as_deref(), Some("2627")),
            Some((affected, label)) => {
                assert_eq!(result.unwrap().affected_rows, affected);
                let found = rows(
                    connection,
                    &format!(
                        "SELECT label FROM {name} ORDER BY id; DELETE FROM {name} WHERE id = 2"
                    ),
                )
                .await;
                assert_eq!(found, vec![vec![text(label)], vec![text("new")]]);
            }
        }
    }
    assert_eq!(
        rows(connection, &format!("SELECT bin FROM {name}")).await,
        vec![vec![Value::Binary(vec![0, 255])]]
    );
    rows(connection, &format!("DROP TABLE {name}")).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn structure_changes_run_on_the_server() {
    let mut connection = connect().await;
    let connection = &mut *connection;
    let rules = SqlServerDriver.structure_dialect().unwrap();
    let name = unique("structure");
    let change = |kind: StructureChangeKind, values: &[(&str, &str)]| StructureChange {
        kind,
        values: values
            .iter()
            .map(|(key, value)| ((*key).to_owned(), vec![(*value).to_owned()]))
            .collect::<BTreeMap<_, _>>(),
    };
    use StructureChangeKind as K;
    let mut described = StructureTable {
        qualified_name: format!("\"dbo\".\"{name}\""),
        new_table: true,
        columns: Vec::new(),
        indexes: Vec::new(),
        keys: Vec::new(),
    };
    let create = [
        change(
            K::AddColumn,
            &[("name", "id"), ("type", "INT"), ("not_null", "true")],
        ),
        change(
            K::AddColumn,
            &[
                ("name", "la'bel"),
                ("type", "NVARCHAR(20)"),
                ("default", "N'x'"),
            ],
        ),
        change(K::PrimaryKey, &[("columns", "id")]),
        change(K::AddIndex, &[("name", "ix"), ("columns", "la'bel")]),
    ];
    for statement in plan_structure(&described, rules, &create).unwrap() {
        rows(connection, &statement).await;
    }
    described.new_table = false;
    described.indexes = vec!["ix".into()];
    described.columns = [("id", "int", false), ("la'bel", "nvarchar(20)", true)]
        .into_iter()
        .map(|(name, data_type, nullable)| StructureColumn {
            name: name.into(),
            data_type: data_type.into(),
            nullable,
        })
        .collect();
    let alter = [
        change(K::DropIndex, &[("index", "ix")]),
        change(
            K::ChangeColumn,
            &[
                ("column", "la'bel"),
                ("name", "title"),
                ("type", "NVARCHAR(40)"),
                ("nullability", "not_null"),
                ("default", "N'y'"),
            ],
        ),
        change(
            K::AddColumn,
            &[("name", "extra"), ("type", "INT"), ("default", "1")],
        ),
        change(K::AddColumn, &[("name", "up"), ("type", "INT")]),
        change(
            K::AddForeignKey,
            &[
                ("name", "up_fk"),
                ("columns", "up"),
                ("ref_table", &format!("dbo.{name}")),
                ("ref_columns", "id"),
                ("on_delete", "no_action"),
            ],
        ),
        change(K::DropColumn, &[("column", "extra")]),
    ];
    for statement in plan_structure(&described, rules, &alter).unwrap() {
        rows(connection, &statement).await;
    }
    assert_eq!(
        rows(
            connection,
            &format!(
                "SELECT c.name, TYPE_NAME(c.user_type_id), c.max_length, c.is_nullable, d.definition FROM sys.columns c LEFT JOIN sys.default_constraints d ON d.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID('{name}') ORDER BY c.column_id"
            )
        )
        .await,
        vec![
            vec![text("id"), text("int"), Value::Integer(4), Value::Bool(false), Value::Null],
            vec![
                text("title"),
                text("nvarchar"),
                Value::Integer(80),
                Value::Bool(false),
                text("(N'y')")
            ],
            vec![text("up"), text("int"), Value::Integer(4), Value::Bool(true), Value::Null],
        ]
    );
    rows(connection, &format!("DROP TABLE {name}")).await;
    connection.close().await.unwrap();
}
