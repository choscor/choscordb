#[path = "support/server.rs"]
mod server;

use choscordb_driver_api::*;
use choscordb_driver_oracle::OracleDriver;
use server::{BUDGET, options, rows, unique_table};

fn fixture_schema() -> String {
    match options() {
        ConnectionOptions::Oracle { user, .. } => user.to_uppercase(),
        _ => unreachable!("the fixture is an Oracle connection"),
    }
}

fn fixture(prefix: &str) -> Vec<String> {
    vec![
        format!(
            "CREATE TABLE {prefix}_PARENT (ID NUMBER(10) CONSTRAINT {prefix}_PK PRIMARY KEY, CODE VARCHAR2(20 CHAR) CONSTRAINT {prefix}_UK UNIQUE, AMOUNT NUMBER(10,2) DEFAULT 0 NOT NULL)"
        ),
        format!(
            "CREATE TABLE {prefix}_CHILD (ID NUMBER PRIMARY KEY, PARENT_ID NUMBER(10) CONSTRAINT {prefix}_FK REFERENCES {prefix}_PARENT (ID), NOTE VARCHAR2(30), STAMP TIMESTAMP WITH TIME ZONE)"
        ),
        format!("CREATE INDEX {prefix}_IX ON {prefix}_CHILD (NOTE)"),
        format!(
            "CREATE VIEW {prefix}_V AS SELECT c.id, p.code FROM {prefix}_CHILD c JOIN {prefix}_PARENT p ON p.id = c.parent_id"
        ),
        format!("CREATE MATERIALIZED VIEW {prefix}_MV AS SELECT id, code FROM {prefix}_PARENT"),
        format!("CREATE SEQUENCE {prefix}_SEQ START WITH 5 INCREMENT BY 2"),
        format!("CREATE PROCEDURE {prefix}_PROC AS BEGIN NULL; END;"),
        format!("CREATE FUNCTION {prefix}_FN RETURN NUMBER AS BEGIN RETURN 1; END;"),
        format!("CREATE PACKAGE {prefix}_PKG AS FUNCTION f RETURN NUMBER; END;"),
        format!(
            "CREATE PACKAGE BODY {prefix}_PKG AS FUNCTION f RETURN NUMBER IS BEGIN RETURN 2; END; END;"
        ),
        format!(
            "CREATE TRIGGER {prefix}_TRG BEFORE INSERT ON {prefix}_CHILD FOR EACH ROW WHEN (new.id > 0) BEGIN :new.note := NVL(:new.note, 'auto'); END;"
        ),
        format!("INSERT INTO {prefix}_PARENT VALUES (1, 'one', 10.5)"),
        format!("INSERT INTO {prefix}_CHILD (ID, PARENT_ID) VALUES (7, 1)"),
    ]
}

async fn drop_fixture(prefix: &str) {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    rows(
        &mut *connection,
        &format!(
            "BEGIN FOR o IN (SELECT object_name, object_type FROM user_objects WHERE object_name LIKE '{prefix}\\_%' ESCAPE '\\' AND object_type IN ('MATERIALIZED VIEW','VIEW','TABLE','SEQUENCE','PROCEDURE','FUNCTION','PACKAGE') AND object_name NOT IN (SELECT mview_name FROM user_mviews WHERE object_type = 'TABLE') ORDER BY CASE object_type WHEN 'MATERIALIZED VIEW' THEN 0 WHEN 'VIEW' THEN 1 WHEN 'TABLE' THEN 3 ELSE 2 END, object_name DESC) LOOP EXECUTE IMMEDIATE 'DROP ' || o.object_type || ' \"' || o.object_name || '\"' || CASE o.object_type WHEN 'TABLE' THEN ' CASCADE CONSTRAINTS PURGE' END; END LOOP; END;"
        ),
        true,
    )
    .await;
    assert_eq!(
        rows(
            &mut *connection,
            &format!(
                "SELECT COUNT(*) FROM user_objects WHERE object_name LIKE '{prefix}\\_%' ESCAPE '\\'"
            ),
            true
        )
        .await,
        vec![vec![Value::Integer(0)]]
    );
    connection.close().await.unwrap();
}

async fn with_fixture<F>(check: impl FnOnce(String) -> F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let prefix = unique_table().to_uppercase();
    let outcome = tokio::spawn(check(prefix.clone())).await;
    drop_fixture(&prefix).await;
    if let Err(error) = outcome {
        std::panic::resume_unwind(error.into_panic());
    }
}

async fn children(connection: &mut dyn Connection, parent: &SchemaObject) -> Vec<SchemaObject> {
    let children = connection
        .load_metadata(Some(parent.id.clone()))
        .await
        .unwrap_or_else(|error| panic!("{}: {}", parent.id.0, error.message));
    for child in &children {
        assert_eq!(child.parent.as_ref(), Some(&parent.id), "{}", child.id.0);
    }
    children
}

fn named<'a>(objects: &'a [SchemaObject], name: &str) -> &'a SchemaObject {
    objects
        .iter()
        .find(|object| object.name == name)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn property<'a>(object: &'a SchemaObject, name: &str) -> &'a str {
    &object
        .properties
        .iter()
        .find(|property| property.name == name)
        .unwrap_or_else(|| panic!("{} has no {name}", object.name))
        .value
}

async fn ddl(connection: &mut dyn Connection, object: &SchemaObject) -> String {
    connection
        .object_ddl(&object.id)
        .await
        .unwrap_or_else(|error| panic!("{}: {}", object.name, error.message))
}

async fn cursor_rows(mut cursor: Box<dyn ResultCursor>) -> Vec<Row> {
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::default(), BUDGET)
            .await
            .unwrap();
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    cursor.close().await.unwrap();
    rows
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires disposable oracle fixture"]
async fn the_catalog_tree_ddl_data_and_graph_cover_every_object_kind() {
    with_fixture(|prefix| async move {
        let mut connection = OracleDriver.connect(options()).await.unwrap();
        let connection = &mut *connection;
        for statement in fixture(&prefix) {
            rows(connection, &statement, true).await;
        }
        let schemas = connection.load_metadata(None).await.unwrap();
        let owner = fixture_schema();
        let schema = named(&schemas, &owner).clone();
        assert_eq!(schema.kind, ObjectKind::Schema);
        assert_eq!(schema.qualified_name, format!("\"{owner}\""));
        assert_eq!(property(&schema, "Oracle maintained"), "No");
        assert_eq!(property(named(&schemas, "SYS"), "Oracle maintained"), "Yes");
        let first_maintained = schemas
            .iter()
            .position(|schema| property(schema, "Oracle maintained") == "Yes")
            .unwrap();
        assert!(
            schemas[first_maintained..]
                .iter()
                .all(|schema| property(schema, "Oracle maintained") == "Yes")
        );

        let groups = children(connection, &schema).await;
        assert_eq!(
            groups
                .iter()
                .map(|group| group.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Tables",
                "Views",
                "Materialized views",
                "Indexes",
                "Sequences",
                "Procedures",
                "Functions",
                "Packages"
            ]
        );
        assert!(
            groups
                .iter()
                .all(|group| group.kind == ObjectKind::Group && group.has_children)
        );
        let mut members = Vec::new();
        for group in &groups {
            let listed = children(connection, group).await;
            let mut paged = Vec::new();
            let mut offset = Some(0);
            while let Some(start) = offset {
                let page = connection
                    .load_metadata_page(Some(group.id.clone()), start, 2)
                    .await
                    .unwrap();
                assert!(page.objects.len() <= 2);
                paged.extend(page.objects);
                offset = page.next_offset;
            }
            assert_eq!(
                paged.iter().map(|object| &object.id).collect::<Vec<_>>(),
                listed.iter().map(|object| &object.id).collect::<Vec<_>>(),
                "{}",
                group.name
            );
            members.push(listed);
        }
        let parent_name = format!("{prefix}_PARENT");
        let child_name = format!("{prefix}_CHILD");
        let tables = &members[0];
        assert!(tables.iter().all(|table| table.kind == ObjectKind::Table));
        assert!(
            !tables
                .iter()
                .any(|table| table.name == format!("{prefix}_MV"))
        );
        let parent = named(tables, &parent_name).clone();
        let child = named(tables, &child_name).clone();
        assert_eq!(
            child.qualified_name,
            format!("\"{owner}\".\"{child_name}\"")
        );
        assert!(child.has_children);
        let view = named(&members[1], &format!("{prefix}_V")).clone();
        assert_eq!(view.kind, ObjectKind::View);
        let mview = named(&members[2], &format!("{prefix}_MV")).clone();
        assert_eq!(mview.kind, ObjectKind::View);
        assert_eq!(property(&mview, "Relation subtype"), "materialized_view");
        let index = named(&members[3], &format!("{prefix}_IX")).clone();
        assert_eq!(index.kind, ObjectKind::Index);
        assert_eq!(property(&index, "Columns"), "NOTE");
        assert_eq!(property(&index, "Unique"), "No");
        let sequence = named(&members[4], &format!("{prefix}_SEQ")).clone();
        assert_eq!(sequence.kind, ObjectKind::Sequence);
        assert_eq!(property(&sequence, "Increment"), "2");
        assert!(
            !members[4]
                .iter()
                .any(|sequence| sequence.name.starts_with("ISEQ$$"))
        );
        let procedure = named(&members[5], &format!("{prefix}_PROC")).clone();
        let function = named(&members[6], &format!("{prefix}_FN")).clone();
        let package = named(&members[7], &format!("{prefix}_PKG")).clone();
        for routine in [&procedure, &function, &package] {
            assert_eq!(routine.kind, ObjectKind::Function);
            assert_eq!(property(routine, "Status"), "VALID");
        }

        let child_nodes = children(connection, &child).await;
        let parent_id = named(&child_nodes, "PARENT_ID");
        let column = parent_id.column_metadata().unwrap();
        assert_eq!(column.database_type, "NUMBER(10)");
        assert_eq!((column.precision, column.scale), (Some(10), Some(0)));
        assert_eq!(column.nullable, Some(true));
        assert_eq!(
            parent_id.qualified_name,
            format!("\"{owner}\".\"{child_name}\".\"PARENT_ID\"")
        );
        let stamp = named(&child_nodes, "STAMP").column_metadata().unwrap();
        assert_eq!(stamp.timezone.as_deref(), Some("with time zone"));
        assert!(primary_key_column(&named(&child_nodes, "ID").properties));
        assert!(!primary_key_column(&parent_id.properties));
        let foreign = named(&child_nodes, &format!("{prefix}_FK"));
        assert_eq!(foreign.kind, ObjectKind::ForeignKey);
        assert_eq!(
            property(foreign, "Definition"),
            format!(
                "FOREIGN KEY (\"PARENT_ID\") REFERENCES \"{owner}\".\"{parent_name}\" (\"ID\")"
            )
        );
        let child_index = named(&child_nodes, &format!("{prefix}_IX"));
        assert_eq!(child_index.id, index.id);
        let trigger = named(&child_nodes, &format!("{prefix}_TRG"));
        assert_eq!(trigger.kind, ObjectKind::Trigger);
        assert_eq!(property(trigger, "Timing"), "BEFORE");
        assert_eq!(property(trigger, "Event"), "INSERT");
        let definition = property(trigger, "Definition");
        assert!(
            definition.starts_with(&format!("CREATE OR REPLACE TRIGGER {prefix}_TRG")),
            "{definition}"
        );
        assert!(definition.contains("WHEN (new.id > 0)"), "{definition}");
        assert!(
            definition.contains("NVL(:new.note, 'auto')"),
            "{definition}"
        );
        let trigger = trigger.clone();
        let foreign = foreign.clone();

        let parent_nodes = children(connection, &parent).await;
        let amount = named(&parent_nodes, "AMOUNT");
        assert_eq!(
            amount.column_metadata().unwrap().database_type,
            "NUMBER(10,2)"
        );
        assert_eq!(amount.column_metadata().unwrap().nullable, Some(false));
        assert_eq!(property(amount, "Default"), "0");
        assert_eq!(
            named(&parent_nodes, "CODE")
                .column_metadata()
                .unwrap()
                .database_type,
            "VARCHAR2(20 CHAR)"
        );
        assert_eq!(
            property(named(&parent_nodes, "ID"), PRIMARY_KEY_POSITION),
            "1"
        );
        let primary = named(&parent_nodes, &format!("{prefix}_PK")).clone();
        assert_eq!(primary.kind, ObjectKind::PrimaryKey);
        assert_eq!(property(&primary, "Definition"), "PRIMARY KEY (\"ID\")");
        let unique = named(&parent_nodes, &format!("{prefix}_UK")).clone();
        assert_eq!(unique.kind, ObjectKind::UniqueKey);
        let view_nodes = children(connection, &view).await;
        assert_eq!(
            view_nodes
                .iter()
                .map(|node| node.name.as_str())
                .collect::<Vec<_>>(),
            ["ID", "CODE"]
        );
        assert!(children(connection, &sequence).await.is_empty());

        for (object, keyword) in [
            (&parent, "CREATE TABLE"),
            (&view, "VIEW"),
            (&mview, "CREATE MATERIALIZED VIEW"),
            (&index, "CREATE INDEX"),
            (&sequence, "CREATE SEQUENCE"),
            (&procedure, "PROCEDURE"),
            (&function, "FUNCTION"),
            (&trigger, "TRIGGER"),
            (&primary, "PRIMARY KEY"),
            (&unique, "UNIQUE"),
            (&foreign, "FOREIGN KEY"),
        ] {
            let text = ddl(connection, object).await;
            assert!(text.contains(keyword), "{}: {text}", object.name);
            assert!(
                text.contains(&format!("\"{}\"", object.name)),
                "{}: {text}",
                object.name
            );
            assert_eq!(text, text.trim(), "{}", object.name);
        }
        let package_ddl = ddl(connection, &package).await;
        let (spec, body) = package_ddl.split_once("\n/\n").unwrap();
        let qualified = format!("\"{owner}\".\"{prefix}_PKG\"");
        assert!(
            spec.contains("PACKAGE") && spec.contains(&qualified),
            "{package_ddl}"
        );
        assert!(
            body.contains("PACKAGE BODY") && body.contains(&qualified),
            "{package_ddl}"
        );
        for object in [&schema, &groups[0], parent_id] {
            assert_eq!(
                connection.object_ddl(&object.id).await.unwrap_err().kind,
                ErrorKind::Unsupported,
                "{}",
                object.name
            );
        }

        let data = cursor_rows(
            connection
                .open_object(&child.id, &ObjectDataTime::Current, BUDGET)
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(data.len(), 1);
        assert_eq!(data[0][0], Value::Integer(7));
        assert_eq!(data[0][2], Value::Text("auto".into()));
        let view_data = cursor_rows(
            connection
                .open_object(&view.id, &ObjectDataTime::Current, BUDGET)
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            view_data,
            vec![vec![Value::Integer(7), Value::Text("one".into())]]
        );
        for time in [
            ObjectDataTime::AsOf(HistoryTimestamp::parse("2026-01-01 00:00:00").unwrap()),
            ObjectDataTime::All,
        ] {
            assert_eq!(
                connection
                    .open_object(&child.id, &time, BUDGET)
                    .await
                    .err()
                    .unwrap()
                    .kind,
                ErrorKind::Unsupported
            );
        }
        assert_eq!(
            connection
                .open_object(&sequence.id, &ObjectDataTime::Current, BUDGET)
                .await
                .err()
                .unwrap()
                .kind,
            ErrorKind::InvalidInput
        );

        let graph = connection.load_object_graph(&schema.id).await.unwrap();
        let graph_parent = graph
            .tables
            .iter()
            .find(|table| table.id == parent.id)
            .unwrap();
        assert_eq!(graph_parent.qualified_name, parent.qualified_name);
        assert!(
            graph_parent
                .columns
                .iter()
                .any(|column| column.name == "ID" && column.primary_key)
        );
        assert!(!graph.tables.iter().any(|table| table.id == mview.id));
        let edge = graph
            .edges
            .iter()
            .find(|edge| edge.id == foreign.id.0)
            .unwrap();
        assert_eq!((&edge.source_id, &edge.target_id), (&child.id, &parent.id));
        assert_eq!(
            (
                edge.source_columns.as_slice(),
                edge.target_columns.as_slice()
            ),
            (&["PARENT_ID".to_owned()][..], &["ID".to_owned()][..])
        );
        let graph_child = graph
            .tables
            .iter()
            .find(|table| table.id == child.id)
            .unwrap();
        assert!(
            graph_child
                .columns
                .iter()
                .any(|column| column.name == "PARENT_ID"
                    && column.foreign_key
                    && column.database_type == "NUMBER(10)")
        );
        let one_hop = connection.load_object_graph(&parent.id).await.unwrap();
        assert_eq!(one_hop.tables[0].id, parent.id);
        assert_eq!(one_hop.tables.len(), 2);
        assert_eq!(one_hop.edges.len(), 1);
        assert_eq!(one_hop.availability, MetadataAvailability::Available);
        assert_eq!(
            connection
                .load_object_graph(&view.id)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
        connection.close().await.unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires disposable oracle fixture"]
async fn result_cells_name_the_source_table_and_the_foreign_key_target() {
    with_fixture(|prefix| async move {
        let mut connection = OracleDriver.connect(options()).await.unwrap();
        for sql in fixture(&prefix) {
            rows(&mut *connection, &sql, true).await;
        }
        let schema = fixture_schema();
        let object = |id: &str| ObjectId(id.into());
        let names = |list: &[&str]| list.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
        let sql = format!(
            "select c.id, parent_id, upper(note) as loud from {}_child c order by 1 fetch first 1 rows only",
            prefix.to_lowercase()
        );
        let cells = connection
            .inspect_result_cells(None, &sql, names(&["ID", "PARENT_ID", "LOUD"]))
            .await
            .unwrap();
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].source_column, "ID");
        assert_eq!(cells[0].nullable, Some(false));
        assert_eq!(
            cells[1].source_qualified_name,
            format!("\"{schema}\".\"{prefix}_CHILD\"")
        );
        assert_eq!(cells[1].nullable, Some(true));
        assert_eq!(cells[1].fk_target_column, "ID");
        assert_eq!(cells[2], ResultCellMetadata::default());

        let parent = object(&cells[1].fk_target_object);
        let related = connection.load_object_graph(&parent).await.unwrap();
        assert_eq!(related.edges.len(), 1);
        assert_eq!(related.edges[0].target_id, parent);
        assert_eq!(related.edges[0].source_id.0, cells[1].source_object);

        let child = object(&cells[1].source_object);
        let opened = connection
            .inspect_result_cells(Some(&child), "", names(&["ID", "PARENT_ID"]))
            .await
            .unwrap();
        assert_eq!(opened, cells[..2]);

        for sql in [
            format!("SELECT id FROM {prefix}_V"),
            format!("SELECT id FROM {prefix}_MISSING"),
        ] {
            let cells = connection
                .inspect_result_cells(None, &sql, names(&["ID"]))
                .await
                .unwrap();
            assert_eq!(cells, [ResultCellMetadata::default()], "{sql}");
        }
        connection.close().await.unwrap();
    })
    .await;
}

fn plan_text(rows: &[Row]) -> String {
    format!("{rows:?}")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires disposable oracle fixture"]
async fn explain_plans_a_join_and_keeps_the_transaction_state() {
    with_fixture(|prefix| async move {
        let mut connection = OracleDriver.connect(options()).await.unwrap();
        let connection = &mut *connection;
        for statement in fixture(&prefix).into_iter().take(2) {
            rows(connection, &statement, true).await;
        }
        let join = format!(
            "SELECT c.note FROM {prefix}_CHILD c JOIN {prefix}_PARENT p ON p.id = c.parent_id WHERE p.amount > 0;"
        );
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
        let plan = connection.explain_plan_rows(&join).await.unwrap().unwrap();
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
        assert!(plan.len() >= 3, "{}", plan_text(&plan));
        assert_eq!(plan[0][0], Value::Integer(0));
        assert_eq!(plan[0][1], Value::Text("SELECT STATEMENT".into()));
        for row in &plan {
            assert_eq!(row.len(), 6);
            assert!(matches!(row[0], Value::Integer(_)));
            assert!(matches!(row[1], Value::Text(_)));
            assert!(matches!(row[2], Value::Text(_)));
            assert!(matches!(row[3], Value::Integer(_) | Value::Null));
            assert!(matches!(row[4], Value::Integer(_) | Value::Null));
            assert!(matches!(row[5], Value::Text(_) | Value::Null));
        }
        assert!(
            plan.iter()
                .any(|row| row[2] == Value::Text(format!("{}.{prefix}_CHILD", fixture_schema()))),
            "{}",
            plan_text(&plan)
        );
        assert!(
            plan.iter().any(|row| matches!(&row[5], Value::Text(detail) if detail.contains("PARENT_ID"))),
            "{}",
            plan_text(&plan)
        );

        rows(
            connection,
            &format!("INSERT INTO {prefix}_PARENT VALUES (2, 'two', 1)"),
            false,
        )
        .await;
        assert_eq!(connection.transaction_state().await.unwrap(), Some(true));
        let again = connection.explain_plan_rows(&join).await.unwrap().unwrap();
        assert_eq!(again.len(), plan.len());
        assert!(
            connection
                .explain_plan_rows("SELECT missing_column FROM dual")
                .await
                .is_err()
        );
        assert_eq!(connection.transaction_state().await.unwrap(), Some(true));
        assert_eq!(
            rows(
                connection,
                &format!("SELECT COUNT(*) FROM {prefix}_PARENT WHERE id = 2"),
                false
            )
            .await,
            vec![vec![Value::Integer(1)]]
        );
        assert_eq!(
            rows(
                connection,
                "SELECT COUNT(*) FROM plan_table WHERE statement_id LIKE 'CHOSCOR\\_PLAN\\_%' ESCAPE '\\'",
                false
            )
            .await,
            vec![vec![Value::Integer(0)]]
        );
        connection.rollback().await.unwrap();
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
        assert_eq!(
            rows(
                connection,
                &format!("SELECT COUNT(*) FROM {prefix}_PARENT WHERE id = 2"),
                true
            )
            .await,
            vec![vec![Value::Integer(0)]]
        );
        for statement in ["", "  ;  ", "EXPLAIN PLAN FOR SELECT 1 FROM dual"] {
            assert_eq!(
                connection
                    .explain_plan_rows(statement)
                    .await
                    .unwrap_err()
                    .kind,
                ErrorKind::InvalidInput,
                "{statement:?}"
            );
        }
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
        connection.close().await.unwrap();
    })
    .await;
}
