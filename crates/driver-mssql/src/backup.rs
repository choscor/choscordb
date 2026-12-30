use crate::catalog::{
    COLUMN_FROM, COLUMN_TYPE, KEYS_SQL, KeyDefinition, bounded, column_type, key_definition, keys,
    required, yes,
};
use crate::ddl::{column_lines, index_ddl, module_ddl, sequence_ddl};
use crate::object::{Key, qualified, quote};
use crate::session::{Db, Texts};
use choscordb_driver_api::{
    BackupColumn, BackupInsert, BackupObject, BackupRows, BackupScript, DriverError, ErrorKind,
    Result, TableRef, dependencies_first,
};
use std::collections::{HashMap, HashSet};

const SCOPE: &str = "SELECT DB_NAME(), HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION'), CASE WHEN EXISTS (SELECT 1 FROM sys.columns c JOIN sys.objects o ON o.object_id = c.object_id WHERE o.type = 'U' AND c.is_masked = 1) THEN HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'UNMASK') ELSE 1 END, CASE WHEN EXISTS (SELECT 1 FROM sys.sql_expression_dependencies WHERE referenced_database_name = DB_NAME()) OR EXISTS (SELECT 1 FROM sys.synonyms WHERE PARSENAME(base_object_name, 3) = DB_NAME() AND PARSENAME(base_object_name, 4) IS NULL) THEN 1 ELSE 0 END";
const SCHEMAS: &str = "SELECT s.name FROM sys.schemas s WHERE s.schema_id > 4 AND s.schema_id < 16384 AND (EXISTS (SELECT 1 FROM sys.objects o WHERE o.schema_id = s.schema_id) OR EXISTS (SELECT 1 FROM sys.types t WHERE t.schema_id = s.schema_id)) ORDER BY s.name";
const TYPES: &str = "SELECT SCHEMA_NAME(c.schema_id), c.name, c.is_nullable, CASE WHEN c.is_table_type = 1 OR c.is_assembly_type = 1 THEN 1 ELSE 0 END, TYPE_NAME(c.system_type_id), c.max_length, c.precision, c.scale FROM sys.types c WHERE c.is_user_defined = 1 ORDER BY 1, 2";
const OBJECTS: &str = "SELECT o.object_id, SCHEMA_NAME(o.schema_id), o.name, RTRIM(o.type), CASE WHEN m.object_id IS NOT NULL AND m.definition IS NULL THEN 1 ELSE 0 END, CASE WHEN g.is_disabled = 1 THEN 1 ELSE 0 END, OBJECT_SCHEMA_NAME(NULLIF(o.parent_object_id, 0)), OBJECT_NAME(NULLIF(o.parent_object_id, 0)), y.base_object_name FROM sys.objects o LEFT JOIN sys.sql_modules m ON m.object_id = o.object_id LEFT JOIN sys.triggers g ON g.object_id = o.object_id LEFT JOIN sys.synonyms y ON y.object_id = o.object_id WHERE o.is_ms_shipped = 0 AND o.type NOT IN ('C', 'D', 'F', 'PK', 'UQ', 'IT', 'S', 'SQ', 'TT') ORDER BY CASE RTRIM(o.type) WHEN 'SN' THEN 0 WHEN 'SO' THEN 1 WHEN 'U' THEN 2 WHEN 'V' THEN 3 ELSE 4 END, 2, 3";
const NEEDS: &str = "SELECT ISNULL(NULLIF(o.parent_object_id, 0), o.object_id), d.referenced_id FROM sys.sql_expression_dependencies d JOIN sys.objects o ON o.object_id = d.referencing_id LEFT JOIN sys.sql_modules m ON m.object_id = o.object_id WHERE d.referenced_id IS NOT NULL AND (o.type IN ('U', 'V', 'IF', 'D') OR m.is_schema_bound = 1)";
const LEFT_OUT: &str = "SELECT 'the trigger ' + QUOTENAME(name) + ' of the database' FROM sys.triggers WHERE parent_class = 0 AND is_ms_shipped = 0 UNION ALL SELECT 'the XML schema collection ' + name FROM sys.xml_schema_collections WHERE schema_id <> 4 UNION ALL SELECT 'the partitions of ' + OBJECT_SCHEMA_NAME(i.object_id) + '.' + OBJECT_NAME(i.object_id) FROM sys.indexes i JOIN sys.data_spaces d ON d.data_space_id = i.data_space_id JOIN sys.tables t ON t.object_id = i.object_id WHERE d.type = 'PS' AND i.index_id < 2 UNION ALL SELECT 'the security policy ' + name + ' (rows that it hides are not in the backup)' FROM sys.security_policies UNION ALL SELECT 'the data mask of ' + OBJECT_SCHEMA_NAME(c.object_id) + '.' + OBJECT_NAME(c.object_id) + '.' + c.name FROM sys.masked_columns c WHERE c.is_masked = 1 UNION ALL SELECT 'the full-text index of ' + OBJECT_SCHEMA_NAME(f.object_id) + '.' + OBJECT_NAME(f.object_id) FROM sys.fulltext_indexes f UNION ALL SELECT 'the settings of the index ' + i.name + ' on ' + OBJECT_SCHEMA_NAME(i.object_id) + '.' + OBJECT_NAME(i.object_id) FROM sys.indexes i JOIN sys.tables t ON t.object_id = i.object_id WHERE i.is_disabled = 1 OR i.ignore_dup_key = 1";
const TABLE: &str = "SELECT CASE WHEN t.temporal_type <> 0 THEN 'it keeps old versions of its rows' WHEN t.is_memory_optimized = 1 THEN 'it is memory-optimized' WHEN t.is_filetable = 1 THEN 'it is a FileTable' WHEN t.is_external = 1 THEN 'it is an external table' WHEN EXISTS (SELECT 1 FROM sys.columns c WHERE c.object_id = t.object_id AND (c.generated_always_type > 0 OR (c.is_hidden = 1 AND c.name LIKE 'graph[_]id%'))) THEN 'it is a ledger table or a graph table' END, CONVERT(varchar(50), y.last_value) FROM sys.tables t LEFT JOIN sys.identity_columns y ON y.object_id = t.object_id WHERE t.object_id = OBJECT_ID(@P1)";
const TABLE_CHECKS: &str = "SELECT k.name, k.definition, k.is_not_trusted, k.is_disabled FROM sys.check_constraints k WHERE k.parent_object_id = OBJECT_ID(@P1) ORDER BY k.name";
const FOREIGN_KEYS: &str = "SELECT f.name, f.is_not_trusted, f.is_disabled FROM sys.foreign_keys f WHERE f.parent_object_id = OBJECT_ID(@P1)";
const COMMENTS: &str = "SELECT e.name, CONVERT(nvarchar(max), e.value), c.name FROM sys.extended_properties e LEFT JOIN sys.columns c ON c.object_id = e.major_id AND c.column_id = e.minor_id WHERE e.class = 1 AND e.major_id = OBJECT_ID(@P1) ORDER BY e.minor_id, e.name";
const SEQUENCE: &str = "SELECT CONVERT(varchar(50), CASE WHEN q.last_used_value IS NULL THEN NULL ELSE CONVERT(decimal(38, 0), q.last_used_value) + CONVERT(decimal(38, 0), q.increment) END), CASE WHEN q.last_used_value IS NOT NULL AND (CONVERT(decimal(38, 0), q.last_used_value) + CONVERT(decimal(38, 0), q.increment) > CONVERT(decimal(38, 0), q.maximum_value) OR CONVERT(decimal(38, 0), q.last_used_value) + CONVERT(decimal(38, 0), q.increment) < CONVERT(decimal(38, 0), q.minimum_value)) THEN 1 ELSE 0 END FROM sys.sequences q WHERE q.object_id = OBJECT_ID(@P1)";
const READABLE_TYPES: [&str; 31] = [
    "bigint",
    "int",
    "smallint",
    "tinyint",
    "bit",
    "decimal",
    "numeric",
    "money",
    "smallmoney",
    "float",
    "real",
    "date",
    "time",
    "datetime2",
    "datetimeoffset",
    "datetime",
    "smalldatetime",
    "char",
    "varchar",
    "text",
    "nchar",
    "nvarchar",
    "ntext",
    "binary",
    "varbinary",
    "image",
    "uniqueidentifier",
    "xml",
    "geometry",
    "geography",
    "hierarchyid",
];

fn text(value: &str) -> String {
    format!("N'{}'", value.replace('\'', "''"))
}

fn label(name: &TableRef) -> String {
    format!("{}.{}", name.schema, name.name)
}

fn taken(name: &TableRef) -> Option<String> {
    let name = text(&qualified(name));
    Some(format!("SELECT 1 WHERE OBJECT_ID({name}) IS NOT NULL"))
}

struct Listed {
    id: String,
    name: TableRef,
    kind: String,
    encrypted: bool,
    disabled: bool,
    parent: Option<TableRef>,
    synonym: Option<String>,
}

fn listed(row: Texts) -> Result<Listed> {
    let mut values = row.into_iter();
    let id = required(values.next())?;
    let name = TableRef::new(required(values.next())?, required(values.next())?);
    let kind = required(values.next())?;
    let encrypted = yes(values.next());
    let disabled = yes(values.next());
    let parent = values.next().flatten().zip(values.next().flatten());
    Ok(Listed {
        id,
        name,
        kind,
        encrypted,
        disabled,
        parent: parent.map(|(schema, table)| TableRef::new(schema, table)),
        synonym: values.next().flatten(),
    })
}

struct Script<'a> {
    db: &'a mut Db,
    script: BackupScript,
}

pub(crate) async fn load(db: &mut Db) -> Result<BackupScript> {
    let mut script = Script {
        db,
        script: BackupScript::default(),
    };
    script.scope().await?;
    script.schemas().await?;
    script.types().await?;
    script.objects().await?;
    let left_out = bounded(script.db.rows(LEFT_OUT, &[]).await?)?;
    let names = left_out
        .into_iter()
        .filter_map(|row| row.into_iter().next()?);
    script.script.left_out.extend(names);
    Ok(script.script)
}

impl Script<'_> {
    async fn scope(&mut self) -> Result<()> {
        let row = self.db.first(SCOPE, &[]).await?.unwrap_or_default();
        let mut values = row.into_iter();
        self.script.scope = required(values.next())?;
        for (allowed, permission, reason) in [
            (yes(values.next()), "VIEW DEFINITION", "see each object"),
            (yes(values.next()), "UNMASK", "read each value"),
        ] {
            if !allowed {
                return Err(DriverError::new(
                    ErrorKind::Query,
                    format!(
                        "The login needs the permission {permission} on the database {} to {reason}.",
                        self.script.scope
                    ),
                ));
            }
        }
        self.script.names_scope = yes(values.next());
        Ok(())
    }

    async fn schemas(&mut self) -> Result<()> {
        for row in bounded(self.db.rows(SCHEMAS, &[]).await?)? {
            let name = required(row.into_iter().next())?;
            let create = text(&format!("CREATE SCHEMA {}", quote(&name)));
            self.script.objects.push(BackupObject {
                create: vec![format!(
                    "IF SCHEMA_ID({}) IS NULL EXEC({create})",
                    text(&name)
                )],
                label: name,
                belongs_to_table: true,
                ..Default::default()
            });
        }
        Ok(())
    }

    async fn types(&mut self) -> Result<()> {
        for row in bounded(self.db.rows(TYPES, &[]).await?)? {
            let mut values = row.into_iter();
            let name = TableRef::new(required(values.next())?, required(values.next())?);
            let nullable = if yes(values.next()) {
                "NULL"
            } else {
                "NOT NULL"
            };
            if yes(values.next()) {
                self.script
                    .left_out
                    .push(format!("the type {}", label(&name)));
                continue;
            }
            let base = column_type(&mut values)?.name;
            let known = text(&qualified(&name));
            self.script.objects.push(BackupObject {
                label: label(&name),
                taken: Some(format!("SELECT 1 WHERE TYPE_ID({known}) IS NOT NULL")),
                create: vec![format!(
                    "CREATE TYPE {} FROM {base} {nullable}",
                    qualified(&name)
                )],
                drop: Some(format!("DROP TYPE {}", qualified(&name))),
                belongs_to_table: true,
                ..Default::default()
            });
        }
        Ok(())
    }

    async fn needs(&mut self) -> Result<Vec<(String, String)>> {
        let rows = bounded(self.db.rows(NEEDS, &[]).await?)?;
        rows.into_iter()
            .map(|row| {
                let mut values = row.into_iter();
                Ok((required(values.next())?, required(values.next())?))
            })
            .collect()
    }

    async fn objects(&mut self) -> Result<()> {
        let rows = bounded(self.db.rows(OBJECTS, &[]).await?)?;
        let listed = rows.into_iter().map(listed).collect::<Result<Vec<_>>>()?;
        let pairs = self.needs().await?;
        let mut needs: HashMap<&str, Vec<&str>> = HashMap::new();
        for (item, needed) in &pairs {
            needs.entry(item).or_default().push(needed);
        }
        let ids: Vec<&str> = listed.iter().map(|item| item.id.as_str()).collect();
        let by_id: HashMap<&str, &Listed> = ids.iter().copied().zip(&listed).collect();
        let ordered = dependencies_first(&ids, &needs);
        let tables = listed.iter().filter(|item| item.kind == "U");
        let base = needs_of(tables.map(|item| item.id.as_str()).collect(), &needs);
        let mut late = Vec::new();
        for item in ordered.iter().filter_map(|id| by_id.get(id)) {
            let for_table = base.contains(&item.id.as_str());
            self.object(item, for_table, &mut late).await?;
        }
        self.script.objects.append(&mut late);
        Ok(())
    }

    fn leave_out(&mut self, item: &Listed, reason: &str) {
        self.script
            .left_out
            .push(format!("{} ({reason})", label(&item.name)));
    }

    async fn object(
        &mut self,
        item: &Listed,
        for_table: bool,
        late: &mut Vec<BackupObject>,
    ) -> Result<()> {
        if item.encrypted {
            self.leave_out(item, "its definition is encrypted");
            return Ok(());
        }
        let drop = match item.kind.as_str() {
            "U" => return self.table(item, late).await,
            "SN" => "SYNONYM",
            "SO" => "SEQUENCE",
            "V" => "VIEW",
            "P" => "PROCEDURE",
            "FN" | "IF" | "TF" => "FUNCTION",
            "TR" => "TRIGGER",
            kind => {
                self.leave_out(item, &format!("object type {kind}"));
                return Ok(());
            }
        };
        let name = qualified(&item.name);
        let create = match &item.synonym {
            Some(target) => vec![format!("CREATE SYNONYM {name} FOR {target}")],
            None if item.kind == "SO" => self.sequence(&item.name).await?,
            None => self.module(item).await?,
        };
        let object = BackupObject {
            label: label(&item.name),
            taken: taken(&item.name),
            create,
            drop: Some(format!("DROP {drop} {name}")),
            after_rows: item.kind == "TR",
            belongs_to_table: for_table || matches!(item.kind.as_str(), "SN" | "SO"),
            ..Default::default()
        };
        if item.kind == "TR" {
            late.push(object);
            return Ok(());
        }
        self.script.objects.push(object);
        if item.kind == "V" {
            let indexes = self.indexes(&item.name).await?;
            late.extend(after_rows(&item.name, "indexes", indexes, false));
        }
        late.append(&mut self.comments(&item.name, drop).await?);
        Ok(())
    }

    async fn module(&mut self, item: &Listed) -> Result<Vec<String>> {
        let definition = module_ddl(self.db, &item.name).await?;
        let changed = definition.starts_with("SET ");
        let mut create = vec![definition];
        if changed {
            create.push("SET ANSI_NULLS, QUOTED_IDENTIFIER ON".to_owned());
        }
        if let Some(parent) = item.parent.as_ref().filter(|_| item.disabled) {
            create.push(format!(
                "DISABLE TRIGGER {} ON {}",
                qualified(&item.name),
                qualified(parent)
            ));
        }
        Ok(create)
    }

    async fn sequence(&mut self, name: &TableRef) -> Result<Vec<String>> {
        let row = self.db.first(SEQUENCE, &[&qualified(name)]).await?;
        let mut values = row.unwrap_or_default().into_iter();
        let next = values.next().flatten();
        let ended = yes(values.next());
        if ended {
            self.script.left_out.push(format!(
                "the position of the sequence {}, which used its last value",
                label(name)
            ));
        }
        let next = next.as_deref().filter(|_| !ended);
        Ok(vec![sequence_ddl(self.db, name, next).await?])
    }

    async fn comments(&mut self, name: &TableRef, kind: &str) -> Result<Vec<BackupObject>> {
        let mut create = Vec::new();
        for row in bounded(self.db.rows(COMMENTS, &[&qualified(name)]).await?)? {
            let mut values = row.into_iter();
            let property = required(values.next())?;
            let value = values.next().flatten().unwrap_or_default();
            let column = values.next().flatten().map_or(String::new(), |column| {
                format!(", N'COLUMN', {}", text(&column))
            });
            create.push(format!(
                "EXEC sys.sp_addextendedproperty {}, {}, N'SCHEMA', {}, N'{kind}', {}{column}",
                text(&property),
                text(&value),
                text(&name.schema),
                text(&name.name)
            ));
        }
        Ok(after_rows(name, "comments", create, kind == "TABLE"))
    }

    async fn table(&mut self, item: &Listed, late: &mut Vec<BackupObject>) -> Result<()> {
        let name = qualified(&item.name);
        let row = self.db.first(TABLE, &[&name]).await?.unwrap_or_default();
        let mut values = row.into_iter();
        if let Some(reason) = values.next().flatten() {
            self.leave_out(item, &reason);
            return Ok(());
        }
        let last_identity = values.next().flatten();
        let rows = match self.rows(&item.name).await? {
            Ok(rows) => rows,
            Err(reason) => {
                self.leave_out(item, &reason);
                return Ok(());
            }
        };
        let own_keys = keys(self.db.rows(KEYS_SQL, &[&name]).await?)?;
        let mut lines = column_lines(self.db, &name).await?;
        let inside = own_keys.iter().filter(|key| key.key != Key::Foreign);
        lines.extend(inside.map(constraint));
        self.script.objects.push(BackupObject {
            label: label(&item.name),
            taken: taken(&item.name),
            create: vec![format!(
                "CREATE TABLE {name} (\n  {}\n)",
                lines.join(",\n  ")
            )],
            drop: Some(format!("DROP TABLE {name}")),
            rows: Some(rows),
            after_rows: false,
            belongs_to_table: true,
        });
        let mut after = self.checks(&name).await?;
        after.extend(last_identity.map(|value| {
            format!(
                "DBCC CHECKIDENT({}, RESEED, {value}) WITH NO_INFOMSGS",
                text(&name)
            )
        }));
        after.append(&mut self.indexes(&item.name).await?);
        let foreign = self.foreign_keys(&name, &own_keys).await?;
        late.splice(
            0..0,
            after_rows(&item.name, "constraints and indexes", after, true),
        );
        late.extend(after_rows(&item.name, "foreign keys", foreign, true));
        late.append(&mut self.comments(&item.name, "TABLE").await?);
        Ok(())
    }

    async fn indexes(&mut self, table: &TableRef) -> Result<Vec<String>> {
        let mut create = Vec::new();
        for index in index_ddl(self.db, table, None).await? {
            match index.strip_prefix("-- ") {
                Some(reason) => self
                    .script
                    .left_out
                    .push(format!("an index of {}: {reason}", label(table))),
                None => create.push(index),
            }
        }
        Ok(create)
    }

    async fn checks(&mut self, name: &str) -> Result<Vec<String>> {
        let mut after = Vec::new();
        for row in self.db.rows(TABLE_CHECKS, &[name]).await? {
            let mut values = row.into_iter();
            let own = quote(&required(values.next())?);
            let definition = required(values.next())?;
            let line = format!("CONSTRAINT {own} CHECK {definition}");
            after.extend(added(name, &own, &line, values));
        }
        Ok(after)
    }

    async fn foreign_keys(&mut self, name: &str, own: &[KeyDefinition]) -> Result<Vec<String>> {
        let mut after = Vec::new();
        for row in self.db.rows(FOREIGN_KEYS, &[name]).await? {
            let mut values = row.into_iter();
            let known = required(values.next())?;
            if let Some(key) = own.iter().find(|key| key.name == known) {
                after.extend(added(name, &quote(&known), &constraint(key), values));
            }
        }
        Ok(after)
    }

    async fn rows(&mut self, table: &TableRef) -> Result<std::result::Result<BackupRows, String>> {
        let name = qualified(table);
        let listed = self
            .db
            .rows(
                format!("SELECT c.name, CASE WHEN c.is_computed = 1 OR c.system_type_id = 189 THEN 1 ELSE 0 END, c.is_identity, CASE WHEN c.encryption_type IS NOT NULL OR c.is_filestream = 1 THEN 1 ELSE 0 END, {COLUMN_TYPE} {COLUMN_FROM} WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id"),
                &[&name],
            )
            .await?;
        let mut columns = Vec::with_capacity(listed.len());
        let mut identity = false;
        for row in listed {
            let mut values = row.into_iter();
            let own = required(values.next())?;
            let generated = yes(values.next());
            let numbered = yes(values.next());
            let special = yes(values.next());
            let database_type = column_type(&mut values)?.name;
            if generated {
                continue;
            }
            identity |= numbered;
            match backup_column(&own, database_type).filter(|_| !special) {
                Some(column) => columns.push(column),
                None => {
                    return Ok(Err(format!(
                        "its column {own} has a type that ChoscorDB cannot copy"
                    )));
                }
            }
        }
        let names: Vec<String> = columns.iter().map(|column| quote(&column.name)).collect();
        let insert = if names.is_empty() {
            return Ok(Err("it has no column that can be written".into()));
        } else {
            format!("INSERT INTO {name} ({}) VALUES ", names.join(", "))
        };
        Ok(Ok(BackupRows {
            insert: if identity {
                format!("SET IDENTITY_INSERT {name} ON; {insert}")
            } else {
                insert
            },
            batch: if identity {
                BackupInsert::OwnBatch {
                    before: "EXEC sys.sp_executesql N'",
                    after: "'",
                }
            } else {
                BackupInsert::Direct
            },
            count: Some(format!("SELECT COUNT_BIG(*) FROM {name}")),
            source: name,
            columns,
        }))
    }
}

fn needs_of<'a>(
    mut open: Vec<&'a str>,
    needs: &HashMap<&'a str, Vec<&'a str>>,
) -> HashSet<&'a str> {
    let mut found = HashSet::new();
    while let Some(item) = open.pop() {
        if found.insert(item) {
            open.extend(needs.get(item).into_iter().flatten());
        }
    }
    found
}

fn constraint(key: &KeyDefinition) -> String {
    format!("CONSTRAINT {} {}", quote(&key.name), key_definition(key))
}

fn added(
    table: &str,
    own: &str,
    line: &str,
    mut flags: impl Iterator<Item = Option<String>>,
) -> Vec<String> {
    let (unchecked, disabled) = (yes(flags.next()), yes(flags.next()));
    let check = if unchecked { "NOCHECK" } else { "CHECK" };
    let mut statements = vec![format!("ALTER TABLE {table} WITH {check} ADD {line}")];
    if disabled {
        statements.push(format!("ALTER TABLE {table} NOCHECK CONSTRAINT {own}"));
    }
    statements
}

fn after_rows(
    name: &TableRef,
    part: &str,
    create: Vec<String>,
    belongs_to_table: bool,
) -> Vec<BackupObject> {
    if create.is_empty() {
        return Vec::new();
    }
    vec![BackupObject {
        label: format!("the {part} of {}", label(name)),
        create,
        after_rows: true,
        belongs_to_table,
        ..Default::default()
    }]
}

fn backup_column(name: &str, database_type: String) -> Option<BackupColumn> {
    let own = quote(name);
    let base = database_type.split('(').next().unwrap_or_default();
    if !READABLE_TYPES.contains(&base) {
        return None;
    }
    let mut column = BackupColumn::plain(name, &database_type);
    match base {
        "datetimeoffset" => column.read = Some(format!("CONVERT(nvarchar(40), {own}, 121)")),
        "xml" => column.write = Some(("CONVERT(xml, ".into(), ", 1)".into())),
        "geometry" | "geography" | "hierarchyid" => {
            column.read = Some(format!("CONVERT(varbinary(max), {own})"));
            column.write = Some((format!("CONVERT({base}, "), ")".into()));
        }
        _ => {}
    }
    Some(column)
}
