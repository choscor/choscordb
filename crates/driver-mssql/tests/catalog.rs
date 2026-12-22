#[path = "support/server.rs"]
mod server;

use choscordb_driver_api::*;
use server::{BUDGET, connect, drain, rows, text, unique};

struct Fixture {
    connection: Box<dyn Connection>,
    schema: String,
}

impl Fixture {
    async fn new() -> Self {
        let mut connection = connect().await;
        let schema = unique("cat");
        for statement in [
            format!("CREATE SCHEMA {schema}"),
            format!(
                "CREATE TABLE {schema}.parent (id int IDENTITY(10, 5) CONSTRAINT parent_pk PRIMARY KEY, code varchar(20) NOT NULL CONSTRAINT parent_uk UNIQUE, amount decimal(10,2) NOT NULL CONSTRAINT parent_amount DEFAULT 0, doubled AS (amount * 2) PERSISTED, version rowversion, CONSTRAINT parent_ck CHECK (amount >= 0))"
            ),
            format!(
                "CREATE TABLE {schema}.child (id bigint NOT NULL, line int NOT NULL, parent_id int NULL, note nvarchar(50) NULL, body nvarchar(max) NULL, stamp datetimeoffset(3) NULL DEFAULT sysdatetimeoffset(), CONSTRAINT child_pk PRIMARY KEY NONCLUSTERED (id, line), CONSTRAINT child_fk FOREIGN KEY (parent_id) REFERENCES {schema}.parent (id) ON DELETE SET NULL)"
            ),
            format!(
                "CREATE INDEX child_ix ON {schema}.child (note DESC, line) INCLUDE (stamp) WHERE note IS NOT NULL"
            ),
            format!(
                "CREATE TRIGGER {schema}.child_tr ON {schema}.child AFTER INSERT, UPDATE AS BEGIN SET NOCOUNT ON; END"
            ),
            format!("CREATE VIEW {schema}.codes AS SELECT id, code FROM {schema}.parent"),
            format!("CREATE SEQUENCE {schema}.numbers AS int START WITH 3 INCREMENT BY 2"),
            format!("CREATE PROCEDURE {schema}.act @n int AS SELECT @n AS n"),
            format!(
                "CREATE FUNCTION {schema}.twice (@n int) RETURNS int AS BEGIN RETURN @n * 2 END"
            ),
        ] {
            rows(&mut *connection, &statement).await;
        }
        Self { connection, schema }
    }

    async fn children(&mut self, parent: &SchemaObject) -> Vec<SchemaObject> {
        self.connection
            .load_metadata(Some(parent.id.clone()))
            .await
            .unwrap_or_else(|error| panic!("{}: {}", parent.name, error.message))
    }

    async fn group(&mut self, label: &str) -> Vec<SchemaObject> {
        let schemas = self.connection.load_metadata(None).await.unwrap();
        let schema = named(&schemas, &self.schema).clone();
        let groups = self.children(&schema).await;
        self.children(named(&groups, label)).await
    }

    async fn object(&mut self, group: &str, name: &str) -> SchemaObject {
        named(&self.group(group).await, name).clone()
    }

    async fn ddl(&mut self, object: &SchemaObject) -> String {
        self.connection.object_ddl(&object.id).await.unwrap()
    }

    async fn drop(mut self) {
        for statement in [
            "DROP VIEW IF EXISTS ~.codes",
            "DROP TABLE IF EXISTS ~.child",
            "DROP TABLE IF EXISTS ~.parent",
            "DROP SEQUENCE ~.numbers",
            "DROP PROCEDURE ~.act",
            "DROP FUNCTION ~.twice",
            "DROP SCHEMA ~",
        ] {
            let statement = statement.replace('~', &self.schema);
            rows(&mut *self.connection, &statement).await;
        }
        self.connection.close().await.unwrap();
    }
}

fn named<'a>(objects: &'a [SchemaObject], name: &str) -> &'a SchemaObject {
    objects
        .iter()
        .find(|object| object.name == name)
        .unwrap_or_else(|| {
            panic!(
                "{name} is not in {:?}",
                objects
                    .iter()
                    .map(|object| &object.name)
                    .collect::<Vec<_>>()
            )
        })
}

fn property<'a>(object: &'a SchemaObject, name: &str) -> &'a str {
    object
        .properties
        .iter()
        .find(|property| property.name == name)
        .map(|property| property.value.as_str())
        .unwrap_or_else(|| panic!("{} has no {name}", object.name))
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn the_tree_lists_schemas_groups_and_relation_children() {
    let mut fixture = Fixture::new().await;
    let schemas = fixture.connection.load_metadata(None).await.unwrap();
    assert!(!schemas.iter().any(|schema| schema.name == "db_owner"));
    let position = |name: &str| schemas.iter().position(|schema| schema.name == name);
    assert!(position(&fixture.schema) < position("sys"));
    let schema = named(&schemas, &fixture.schema).clone();
    let groups = fixture.children(&schema).await;
    assert_eq!(
        groups
            .iter()
            .map(|group| group.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Tables",
            "Views",
            "Indexes",
            "Sequences",
            "Procedures",
            "Functions"
        ]
    );
    for group in &groups {
        let listed = fixture.children(group).await;
        assert!(!listed.is_empty(), "{}", group.name);
        let mut paged = Vec::new();
        let mut offset = Some(0);
        while let Some(start) = offset {
            let page = fixture
                .connection
                .load_metadata_page(Some(group.id.clone()), start, 1)
                .await
                .unwrap();
            assert!(page.objects.len() <= 1);
            paged.extend(page.objects.into_iter().map(|object| object.id));
            offset = page.next_offset;
        }
        let listed: Vec<_> = listed.into_iter().map(|object| object.id).collect();
        assert_eq!(paged, listed, "{}", group.name);
    }

    let child = fixture.object("Tables", "child").await;
    let nodes = fixture.children(&child).await;
    let note = named(&nodes, "note").column_metadata().unwrap();
    assert_eq!(note.database_type, "nvarchar(50)");
    assert_eq!(note.nullable, Some(true));
    let stamp = named(&nodes, "stamp").column_metadata().unwrap();
    assert_eq!(stamp.timezone.as_deref(), Some("with time zone"));
    assert_eq!(property(named(&nodes, "line"), PRIMARY_KEY_POSITION), "2");
    let foreign = named(&nodes, "child_fk");
    assert_eq!(foreign.kind, ObjectKind::ForeignKey);
    assert_eq!(
        property(foreign, "Definition"),
        format!(
            "FOREIGN KEY (\"parent_id\") REFERENCES \"{}\".\"parent\" (\"id\") ON DELETE SET NULL",
            fixture.schema
        )
    );
    let index = named(&nodes, "child_ix");
    assert_eq!(property(index, "Columns"), "note DESC, line");
    assert_eq!(property(index, "Included columns"), "stamp");
    let trigger = named(&nodes, "child_tr");
    assert_eq!(trigger.kind, ObjectKind::Trigger);
    assert_eq!(property(trigger, "Timing"), "AFTER");
    assert_eq!(property(trigger, "Event"), "INSERT, UPDATE");
    assert!(property(trigger, "Definition").starts_with("CREATE TRIGGER"));

    let parent = fixture.object("Tables", "parent").await;
    let nodes = fixture.children(&parent).await;
    assert_eq!(property(named(&nodes, "id"), "Identity"), "Yes");
    assert_eq!(property(named(&nodes, "amount"), "Default"), "((0))");
    assert!(property(named(&nodes, "doubled"), "Generated").starts_with("Computed"));
    assert_eq!(
        property(named(&nodes, "version"), "Generated"),
        "Row version"
    );
    assert_eq!(named(&nodes, "parent_uk").kind, ObjectKind::UniqueKey);
    fixture.drop().await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn ddl_creates_the_same_objects_again() {
    let mut fixture = Fixture::new().await;
    let mut before = Vec::new();
    for (group, name) in [
        ("Tables", "parent"),
        ("Tables", "child"),
        ("Views", "codes"),
        ("Sequences", "numbers"),
        ("Procedures", "act"),
        ("Functions", "twice"),
    ] {
        let object = fixture.object(group, name).await;
        let ddl = fixture.ddl(&object).await;
        before.push((group, name, ddl));
    }
    let child = fixture.object("Tables", "child").await;
    let nodes = fixture.children(&child).await;
    for (name, start) in [
        ("child_fk", "ALTER TABLE"),
        ("child_pk", "ALTER TABLE"),
        ("child_ix", "CREATE NONCLUSTERED INDEX"),
        ("child_tr", "CREATE TRIGGER"),
    ] {
        let node = nodes
            .iter()
            .find(|node| node.name == name)
            .cloned()
            .unwrap();
        let ddl = fixture.ddl(&node).await;
        assert!(ddl.starts_with(start), "{ddl}");
    }
    let schema = fixture.schema.clone();
    for (kind, name) in [
        ("VIEW", "codes"),
        ("TABLE", "child"),
        ("TABLE", "parent"),
        ("SEQUENCE", "numbers"),
        ("PROCEDURE", "act"),
        ("FUNCTION", "twice"),
    ] {
        rows(
            &mut *fixture.connection,
            &format!("DROP {kind} {schema}.{name}"),
        )
        .await;
    }
    for (_, name, ddl) in &before {
        let mut cursor = fixture
            .connection
            .execute_bounded(ddl, QueryOptions::default(), BUDGET)
            .await
            .unwrap_or_else(|error| panic!("{name}: {}\n{ddl}", error.message));
        drain(&mut *cursor).await.unwrap();
        cursor.close().await.unwrap();
    }
    for (group, name, ddl) in before {
        let object = fixture.object(group, name).await;
        assert_eq!(fixture.ddl(&object).await, ddl);
    }
    fixture.drop().await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn table_data_pages_in_key_order_without_loss() {
    let mut fixture = Fixture::new().await;
    let schema = fixture.schema.clone();
    rows(
        &mut *fixture.connection,
        &format!(
            "INSERT INTO {schema}.child (id, line, body) SELECT TOP 1200 5000 - n, n % 7, CASE WHEN n = 1 THEN REPLICATE(CAST(N'é' AS nvarchar(max)), 200000) END FROM (SELECT ROW_NUMBER() OVER (ORDER BY (SELECT NULL)) AS n FROM sys.all_columns) numbered"
        ),
    )
    .await;
    let child = fixture.object("Tables", "child").await;
    let mut cursor = fixture
        .connection
        .open_object(&child.id, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    assert_eq!(cursor.columns()[3].database_type, "nvarchar(50)");
    let first = cursor
        .fetch_page_bounded(PageSize::new(100).unwrap(), BUDGET)
        .await
        .unwrap();
    assert!(first.has_more);
    let others = rows(&mut *fixture.connection, "SELECT 11").await;
    assert_eq!(others, vec![vec![Value::Integer(11)]]);
    let mut found = first.rows;
    found.extend(drain(&mut *cursor).await.unwrap());
    let ids: Vec<_> = found.iter().map(|row| row[0].clone()).collect();
    assert_eq!(ids, (3800..5000).map(Value::Integer).collect::<Vec<_>>());
    assert!(matches!(found[1199][4], Value::Deferred { .. }));
    cursor.close().await.unwrap();

    let codes = fixture.object("Views", "codes").await;
    let mut cursor = fixture
        .connection
        .open_object(&codes.id, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    assert!(drain(&mut *cursor).await.unwrap().is_empty());
    cursor.close().await.unwrap();
    fixture.drop().await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn diagrams_connect_tables_by_foreign_key() {
    let mut fixture = Fixture::new().await;
    let schemas = fixture.connection.load_metadata(None).await.unwrap();
    let schema = named(&schemas, &fixture.schema).id.clone();
    let table = fixture.object("Tables", "parent").await.id;
    for object in [schema, table] {
        let graph = fixture.connection.load_object_graph(&object).await.unwrap();
        assert_eq!(graph.availability, MetadataAvailability::Available);
        assert_eq!(graph.tables.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].source_columns, ["parent_id"]);
        assert_eq!(graph.edges[0].target_columns, ["id"]);
        let child = graph
            .tables
            .iter()
            .find(|table| table.qualified_name.ends_with("\"child\""))
            .unwrap();
        assert_eq!(child.columns.len(), 6);
        assert!(child.columns[0].primary_key && child.columns[2].foreign_key);
    }
    fixture.drop().await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn plans_do_not_run_the_statement() {
    let mut fixture = Fixture::new().await;
    let schema = fixture.schema.clone();
    let plan = fixture
        .connection
        .explain_plan_rows(&format!(
            "SELECT * FROM {schema}.child c JOIN {schema}.parent p ON p.id = c.parent_id"
        ))
        .await
        .unwrap()
        .unwrap();
    assert!(plan.len() >= 3, "{plan:?}");
    assert_eq!(plan[0][0], Value::Integer(0));
    assert!(
        plan.iter()
            .any(|row| matches!(&row[2], Value::Text(name) if name.contains("parent")))
    );
    fixture
        .connection
        .explain_plan_rows(&format!("INSERT INTO {schema}.parent (code) VALUES ('x')"))
        .await
        .unwrap();
    let error = fixture
        .connection
        .explain_plan_rows("SELECT * FROM missing_table")
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Query);
    assert_eq!(
        rows(
            &mut *fixture.connection,
            &format!("SELECT count(*), 'ran' FROM {schema}.parent")
        )
        .await,
        vec![vec![Value::Integer(0), text("ran")]]
    );
    fixture.drop().await;
}
