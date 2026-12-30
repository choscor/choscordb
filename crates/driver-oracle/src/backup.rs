use crate::metadata::{bounded, column_type, text_rows};
use crate::object::quote;
use crate::session::{Guard, call};
use choscordb_driver_api::{
    BackupColumn, BackupInsert, BackupObject, BackupRows, BackupScript, CancelSignal, DriverError,
    ErrorKind, Escapes, Result, dependencies_first, without_scope,
};
use std::collections::HashMap;
use std::sync::Arc;

const SCOPE: &str = "SELECT SYS_CONTEXT('USERENV', 'SESSION_USER'), SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual";
const TRANSFORM: &str = "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'SEGMENT_ATTRIBUTES', FALSE); DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'SQLTERMINATOR', FALSE); DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'REF_CONSTRAINTS', FALSE); DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'EMIT_SCHEMA', FALSE); END;";
const DEFAULT_TRANSFORM: &str =
    "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'DEFAULT'); END;";
const OBJECTS: &str = "SELECT o.object_type, o.object_name, o.status FROM user_objects o WHERE o.generated = 'N' AND o.secondary = 'N' AND o.object_name NOT LIKE 'BIN$%' AND o.object_type NOT IN ('INDEX', 'LOB', 'TABLE PARTITION', 'TABLE SUBPARTITION', 'INDEX PARTITION', 'INDEX SUBPARTITION', 'LOB PARTITION', 'LOB SUBPARTITION', 'PACKAGE BODY', 'TYPE BODY') AND NOT (o.object_type = 'SEQUENCE' AND o.object_name IN (SELECT i.sequence_name FROM user_tab_identity_cols i)) AND NOT (o.object_type = 'TABLE' AND o.object_name IN (SELECT m.container_name FROM user_mviews m)) ORDER BY DECODE(o.object_type, 'SYNONYM', 0, 'SEQUENCE', 1, 'TYPE', 2, 'FUNCTION', 3, 'PACKAGE', 4, 'TABLE', 5, 'VIEW', 6, 'PROCEDURE', 7, 'MATERIALIZED VIEW', 8, 9), o.object_name";
const NEEDS: &str = "SELECT DISTINCT d.type || ' ' || d.name, d.referenced_type || ' ' || d.referenced_name FROM user_dependencies d WHERE d.referenced_owner = USER AND d.type IN ('TYPE', 'TABLE', 'MATERIALIZED VIEW')";
const BODIES: &str = "SELECT o.object_type, o.object_name FROM user_objects o WHERE o.object_type IN ('PACKAGE BODY', 'TYPE BODY')";
const TABLES: &str = "SELECT t.table_name, CASE WHEN t.nested = 'YES' THEN 'it stores a nested table' WHEN t.cluster_name IS NOT NULL THEN 'it is in a cluster' WHEN t.table_name LIKE 'MLOG$\\_%' ESCAPE '\\' OR t.table_name LIKE 'RUPD$\\_%' ESCAPE '\\' THEN 'it is a materialized view log' WHEN x.table_name IS NOT NULL THEN 'it is an external table' WHEN t.iot_type = 'IOT_OVERFLOW' THEN '-' END, t.temporary FROM user_tables t LEFT JOIN user_external_tables x ON x.table_name = t.table_name UNION ALL SELECT o.table_name, 'it is a table of objects', 'N' FROM user_object_tables o";
const COLUMNS: &str = "SELECT c.table_name, c.column_name, c.data_type, c.data_type_owner, c.char_length, c.data_length, c.char_used, c.data_precision, c.data_scale, c.virtual_column FROM user_tab_cols c WHERE c.user_generated = 'YES' ORDER BY c.table_name, c.internal_column_id";
const IDENTITIES: &str = "SELECT i.table_name, i.column_name, i.generation_type, TO_CHAR(s.last_number) FROM user_tab_identity_cols i JOIN user_sequences s ON s.sequence_name = i.sequence_name";
const UNCHECKED: &str = "SELECT c.table_name, c.constraint_name FROM user_constraints c WHERE c.constraint_type IN ('P', 'U', 'C') AND c.status = 'ENABLED' AND c.validated = 'NOT VALIDATED'";
const INDEXES: &str = "SELECT i.index_name, i.index_type FROM user_indexes i JOIN user_tables t ON t.table_name = i.table_name WHERE i.index_type NOT IN ('LOB', 'IOT - TOP') AND i.index_name NOT IN (SELECT c.index_name FROM user_constraints c WHERE c.index_name IS NOT NULL) AND i.index_name NOT LIKE 'BIN$%' AND i.index_name NOT LIKE 'I_SNAP$%' AND NVL(t.nested, 'NO') = 'NO' ORDER BY i.index_name";
const FOREIGN_KEYS: &str = "SELECT c.constraint_name, c.table_name FROM user_constraints c WHERE c.constraint_type = 'R' ORDER BY c.table_name, c.constraint_name";
const COMMENTS: &str = "SELECT c.table_name, NULL, c.comments FROM user_tab_comments c WHERE c.comments IS NOT NULL AND c.table_name NOT LIKE 'BIN$%' UNION ALL SELECT c.table_name, c.column_name, c.comments FROM user_col_comments c WHERE c.comments IS NOT NULL AND c.table_name NOT LIKE 'BIN$%'";
const OTHER_NAMESPACES: &str = "'INDEX', 'TRIGGER', 'LOB', 'TABLE PARTITION', 'TABLE SUBPARTITION', 'INDEX PARTITION', 'INDEX SUBPARTITION', 'LOB PARTITION', 'LOB SUBPARTITION'";
const ZONED: &str = "SYYYY-MM-DD HH24:MI:SS.FF9 TZR TZD";

const COPIED_TYPES: [&str; 17] = [
    "NUMBER",
    "FLOAT",
    "BINARY_FLOAT",
    "BINARY_DOUBLE",
    "VARCHAR2",
    "NVARCHAR2",
    "CHAR",
    "NCHAR",
    "RAW",
    "DATE",
    "CLOB",
    "NCLOB",
    "BLOB",
    "ROWID",
    "JSON",
    "BOOLEAN",
    "XMLTYPE",
];

type Texts = Vec<Option<String>>;

fn text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn known(row: &Texts, index: usize) -> &str {
    row.get(index)
        .and_then(Option::as_deref)
        .unwrap_or_default()
}

struct Catalog {
    names: (String, String),
    objects: Vec<Texts>,
    needs: Vec<Texts>,
    bodies: Vec<Texts>,
    tables: Vec<Texts>,
    columns: Vec<Texts>,
    identities: Vec<Texts>,
    unchecked: Vec<Texts>,
    indexes: Vec<Texts>,
    foreign_keys: Vec<Texts>,
    comments: Vec<Texts>,
}

fn catalog(conn: &oracle::Connection) -> oracle::Result<Catalog> {
    let rows = |sql: &str| text_rows(conn, sql, &[]);
    Ok(Catalog {
        names: conn.query_row_as::<(String, String)>(SCOPE, &[])?,
        objects: rows(OBJECTS)?,
        needs: rows(NEEDS)?,
        bodies: rows(BODIES)?,
        tables: rows(TABLES)?,
        columns: rows(COLUMNS)?,
        identities: rows(IDENTITIES)?,
        unchecked: rows(UNCHECKED)?,
        indexes: rows(INDEXES)?,
        foreign_keys: rows(FOREIGN_KEYS)?,
        comments: rows(COMMENTS)?,
    })
}

impl Catalog {
    fn checked(self) -> Result<Self> {
        let (user, schema) = &self.names;
        if user != schema {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                format!(
                    "The current schema is {schema}. ChoscorDB can back up only the schema of the user {user}."
                ),
            ));
        }
        let lists = [
            &self.objects,
            &self.needs,
            &self.bodies,
            &self.tables,
            &self.indexes,
            &self.foreign_keys,
            &self.columns,
            &self.comments,
        ];
        for list in lists {
            bounded(vec![(); list.len()])?;
        }
        Ok(self)
    }

    fn ordered(&self) -> Vec<(&str, &str)> {
        let items: Vec<(&str, &str)> = self
            .objects
            .iter()
            .map(|row| (known(row, 0), known(row, 1)))
            .collect();
        let mut needs: HashMap<(&str, &str), Vec<(&str, &str)>> = HashMap::new();
        for row in &self.needs {
            let named = |text: &str| {
                let found = items.iter().find(|(kind, name)| {
                    let rest = text.strip_prefix(kind);
                    rest.and_then(|rest| rest.strip_prefix(' ')) == Some(name)
                });
                found.copied()
            };
            if let Some((item, needed)) = named(known(row, 0)).zip(named(known(row, 1))) {
                needs.entry(item).or_default().push(needed);
            }
        }
        dependencies_first(&items, &needs)
    }

    fn check_synonyms(&self) -> Option<BackupObject> {
        let create: Vec<String> = self
            .objects
            .iter()
            .filter(|row| known(row, 0) == "SYNONYM" && known(row, 2) == "VALID")
            .map(|row| format!("ALTER SYNONYM {} COMPILE", quote(known(row, 1))))
            .collect();
        (!create.is_empty()).then(|| BackupObject {
            label: "the synonyms".to_owned(),
            create,
            after_rows: true,
            ..BackupObject::default()
        })
    }

    fn body(&self, kind: &str, name: &str) -> bool {
        let body = format!("{kind} BODY");
        let mut rows = self.bodies.iter();
        rows.any(|row| known(row, 0) == body && known(row, 1) == name)
    }

    fn of<'a>(rows: &'a [Texts], table: &'a str) -> impl Iterator<Item = &'a Texts> {
        rows.iter().filter(move |row| known(row, 0) == table)
    }

    fn rules(&self, name: &str) -> (Vec<String>, Vec<String>) {
        let own = quote(name);
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for row in Self::of(&self.identities, name) {
            let column = quote(known(row, 1));
            before.push(format!(
                "ALTER TABLE {own} MODIFY ({column} GENERATED BY DEFAULT AS IDENTITY)"
            ));
            after.push(format!(
                "ALTER TABLE {own} MODIFY ({column} GENERATED {} AS IDENTITY (START WITH {}))",
                known(row, 2),
                known(row, 3)
            ));
        }
        for row in Self::of(&self.unchecked, name) {
            let constraint = quote(known(row, 1));
            before.push(format!("ALTER TABLE {own} DISABLE CONSTRAINT {constraint}"));
            after.push(format!(
                "ALTER TABLE {own} ENABLE NOVALIDATE CONSTRAINT {constraint}"
            ));
        }
        (before, after)
    }

    fn rows(&self, table: &str) -> std::result::Result<BackupRows, String> {
        let mut columns = Vec::new();
        for row in Self::of(&self.columns, table) {
            let computed = known(row, 9) == "YES" && known(row, 3).is_empty();
            if computed {
                continue;
            }
            let name = known(row, 1);
            let column = backup_column(name, row).ok_or_else(|| {
                format!("its column {name} has a type that ChoscorDB cannot copy")
            })?;
            columns.push(column);
        }
        let names: Vec<String> = columns.iter().map(|column| quote(&column.name)).collect();
        let source = quote(table);
        Ok(BackupRows {
            insert: format!("INSERT INTO {source} ({}) VALUES ", names.join(", ")),
            batch: BackupInsert::Direct,
            count: Some(format!("SELECT COUNT(*) FROM {source}")),
            source,
            columns,
        })
    }
}

fn number(row: &Texts, index: usize) -> Option<i64> {
    known(row, index).parse().ok()
}

fn copied(kind: &str) -> bool {
    let base = kind.split('(').next().unwrap_or_default();
    COPIED_TYPES.contains(&base) || base.starts_with("TIMESTAMP") || base.starts_with("INTERVAL")
}

fn backup_column(name: &str, row: &Texts) -> Option<BackupColumn> {
    let kind = known(row, 2);
    let own = quote(name);
    if !copied(kind) || (!known(row, 3).is_empty() && kind != "XMLTYPE") {
        return None;
    }
    let (database_type, _, _) = column_type(
        kind,
        number(row, 5),
        number(row, 4),
        Some(known(row, 6)),
        number(row, 7),
        number(row, 8),
    );
    let mut column = BackupColumn::plain(name, database_type);
    if kind.starts_with("TIMESTAMP") && kind.ends_with("WITH TIME ZONE") {
        column.read = Some(format!("TO_CHAR({own}, '{ZONED}')"));
        column.write = Some(("TO_TIMESTAMP_TZ(".into(), format!(", '{ZONED}')")));
    }
    if kind == "XMLTYPE" {
        column.read = Some(format!("XMLSERIALIZE(CONTENT {own} AS CLOB)"));
        column.write = Some(("XMLTYPE(".into(), ")".into()));
    }
    Some(column)
}

fn names_schema(sql: &str, schema: &str) -> bool {
    let plain = format!("{}.", schema.to_uppercase());
    sql.contains(&format!("{}.", quote(schema))) || sql.to_uppercase().contains(&plain)
}

struct Writer<'a> {
    conn: &'a oracle::Connection,
    catalog: &'a Catalog,
    script: BackupScript,
    late: Vec<BackupObject>,
}

impl Writer<'_> {
    fn ddl(&self, kind: &str, name: &str) -> oracle::Result<String> {
        let ddl = self.conn.query_row_as::<String>(
            "SELECT DBMS_METADATA.GET_DDL(:1, :2) FROM dual",
            &[&kind, &name],
        )?;
        let own = self.catalog.objects.iter().map(|row| known(row, 1));
        let ddl = match kind {
            "TABLE" | "INDEX" | "REF_CONSTRAINT" => without_scope(
                ddl.trim(),
                &self.catalog.names.1,
                &own.collect(),
                Escapes::Doubled,
            ),
            _ => ddl.trim().to_owned(),
        };
        Ok(match ddl.strip_prefix("CREATE OR REPLACE ") {
            Some(rest) => format!("CREATE {rest}"),
            None => ddl,
        })
    }

    fn leave_out(&mut self, name: &str, reason: &str) {
        self.script.left_out.push(format!("{name} ({reason})"));
    }

    fn object(&mut self, kind: &str, name: &str) -> oracle::Result<()> {
        let create = match kind {
            "TABLE" => return self.table(name),
            "TRIGGER" => return self.trigger(name),
            "PACKAGE" | "TYPE" => {
                let mut create = vec![self.ddl(&format!("{kind}_SPEC"), name)?];
                if self.catalog.body(kind, name) {
                    create.push(self.ddl(&format!("{kind}_BODY"), name)?);
                }
                create
            }
            "SYNONYM" | "SEQUENCE" | "FUNCTION" | "PROCEDURE" | "VIEW" => {
                vec![self.ddl(kind, name)?]
            }
            "MATERIALIZED VIEW" => vec![self.ddl("MATERIALIZED_VIEW", name)?],
            _ => {
                self.leave_out(name, &format!("object type {}", kind.to_lowercase()));
                return Ok(());
            }
        };
        let force = if kind == "TYPE" { " FORCE" } else { "" };
        let object = BackupObject {
            label: name.to_owned(),
            taken: Some(taken(name)),
            create,
            drop: Some(format!("DROP {kind} {}{force}", quote(name))),
            after_rows: kind == "MATERIALIZED VIEW",
            belongs_to_table: matches!(
                kind,
                "SYNONYM" | "SEQUENCE" | "TYPE" | "FUNCTION" | "PACKAGE"
            ),
            ..Default::default()
        };
        if object.after_rows {
            self.late.push(object);
        } else {
            self.script.objects.push(object);
        }
        Ok(())
    }

    fn trigger(&mut self, name: &str) -> oracle::Result<()> {
        let ddl = self.ddl("TRIGGER", name)?;
        let (create, state) = match ddl.rfind("\nALTER TRIGGER ") {
            Some(at) => ddl.split_at(at),
            None => (ddl.as_str(), ""),
        };
        let parts = [create.trim(), state.trim()];
        let create = parts.iter().filter(|part| !part.is_empty());
        self.late.push(BackupObject {
            label: name.to_owned(),
            taken: Some(format!(
                "SELECT 1 FROM user_triggers WHERE trigger_name = {}",
                text(name)
            )),
            create: create.map(|part| (*part).to_owned()).collect(),
            drop: Some(format!("DROP TRIGGER {}", quote(name))),
            after_rows: true,
            ..Default::default()
        });
        Ok(())
    }

    fn table(&mut self, name: &str) -> oracle::Result<()> {
        let catalog = self.catalog;
        let described = Catalog::of(&catalog.tables, name).next();
        let reason = described.map_or("", |row| known(row, 1));
        let temporary = described.is_some_and(|row| known(row, 2) == "Y");
        if reason == "-" {
            return Ok(());
        }
        let rows = match catalog.rows(name) {
            Ok(rows) if reason.is_empty() => rows,
            Err(unknown) if reason.is_empty() => {
                self.leave_out(name, &unknown);
                return Ok(());
            }
            _ => {
                self.leave_out(name, reason);
                return Ok(());
            }
        };
        let (mut before, after) = catalog.rules(name);
        let mut create = vec![self.ddl("TABLE", name)?];
        create.append(&mut before);
        self.script.objects.push(BackupObject {
            label: name.to_owned(),
            taken: Some(taken(name)),
            create,
            drop: Some(format!(
                "DROP TABLE {} CASCADE CONSTRAINTS PURGE",
                quote(name)
            )),
            rows: (!temporary).then_some(rows),
            after_rows: false,
            belongs_to_table: true,
        });
        self.after(format!("the rules of {name}"), after);
        Ok(())
    }

    fn after(&mut self, label: String, create: Vec<String>) {
        if !create.is_empty() {
            self.late.push(BackupObject {
                label,
                create,
                after_rows: true,
                belongs_to_table: true,
                ..Default::default()
            });
        }
    }

    fn written(&self, table: &str) -> bool {
        let mut objects = self.script.objects.iter();
        objects.any(|object| object.label == table)
    }

    fn table_parts(&mut self) -> oracle::Result<()> {
        let catalog = self.catalog;
        for row in &catalog.indexes {
            let (name, kind) = (known(row, 0), known(row, 1));
            if matches!(kind, "DOMAIN" | "CLUSTER") {
                self.leave_out(name, "index of a type that ChoscorDB cannot copy");
                continue;
            }
            let ddl = self.ddl("INDEX", name)?;
            self.after(format!("the index {name}"), vec![ddl]);
        }
        for row in &catalog.foreign_keys {
            let (name, table) = (known(row, 0), known(row, 1));
            if self.written(table) {
                let ddl = self.ddl("REF_CONSTRAINT", name)?;
                self.after(format!("the foreign key {name} of {table}"), vec![ddl]);
            }
        }
        Ok(())
    }

    fn comments(&mut self) {
        let catalog = self.catalog;
        for row in &catalog.comments {
            let table = known(row, 0);
            if !self.written(table) {
                continue;
            }
            let place = match known(row, 1) {
                "" => format!("TABLE {}", quote(table)),
                column => format!("COLUMN {}.{}", quote(table), quote(column)),
            };
            let is_table = self
                .script
                .objects
                .iter()
                .any(|object| object.label == table && object.rows.is_some());
            self.late.push(BackupObject {
                label: format!("the comments of {table}"),
                create: vec![format!("COMMENT ON {place} IS {}", text(known(row, 2)))],
                after_rows: true,
                belongs_to_table: is_table,
                ..Default::default()
            });
        }
    }
}

fn taken(name: &str) -> String {
    format!(
        "SELECT 1 FROM user_objects WHERE object_name = {} AND object_type NOT IN ({OTHER_NAMESPACES}) AND ROWNUM = 1",
        text(name)
    )
}

fn write(conn: &oracle::Connection, catalog: &Catalog) -> oracle::Result<BackupScript> {
    let mut writer = Writer {
        conn,
        catalog,
        script: BackupScript {
            scope: catalog.names.0.clone(),
            ..Default::default()
        },
        late: Vec::new(),
    };
    let ordered = catalog.ordered();
    let (triggers, others): (Vec<_>, Vec<_>) = ordered
        .into_iter()
        .partition(|(kind, _)| *kind == "TRIGGER");
    for (kind, name) in others {
        writer.object(kind, name)?;
    }
    writer.table_parts()?;
    writer.comments();
    for (kind, name) in triggers {
        writer.object(kind, name)?;
    }
    writer.script.objects.append(&mut writer.late);
    writer.script.objects.extend(catalog.check_synonyms());
    let schema = &catalog.names.1;
    let mut statements = writer.script.objects.iter().flat_map(|item| &item.create);
    writer.script.names_scope = statements.any(|sql| names_schema(sql, schema));
    Ok(writer.script)
}

pub(crate) async fn load(
    conn: &Arc<oracle::Connection>,
    cancel: &CancelSignal,
) -> Result<BackupScript> {
    let guard = || Guard {
        cancel: Some(cancel),
        deadline: None,
    };
    let catalog = call(conn, guard(), catalog).await?.checked()?;
    call(conn, Guard::NONE, |conn| conn.execute(TRANSFORM, &[])).await?;
    let script = call(conn, guard(), move |conn| write(conn, &catalog)).await;
    let reset = call(conn, Guard::NONE, |conn| {
        conn.execute(DEFAULT_TRANSFORM, &[])
    })
    .await;
    let script = script?;
    reset?;
    Ok(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_that_names_its_schema_is_found() {
        for sql in [
            "CREATE TABLE \"T\" (\"A\" NUMBER DEFAULT \"SHOP\".\"S\".\"NEXTVAL\")",
            "CREATE PROCEDURE p AS BEGIN shop.q; END;",
        ] {
            assert!(names_schema(sql, "SHOP"), "{sql}");
        }
        assert!(!names_schema(
            "CREATE TABLE \"SHOP\" (\"A\" NUMBER)",
            "SHOP"
        ));
    }
}
