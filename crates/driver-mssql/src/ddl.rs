use crate::catalog::{
    COLUMN_FROM, COLUMN_TYPE, KEYS_SQL, column_type, key_definition, keys, relation_exists,
    required, yes,
};
use crate::error::stale;
use crate::object::{Key, Relation, SqlServerObject, qualified, quote};
use crate::session::{Db, Texts};
use choscordb_driver_api::{DriverError, ErrorKind, ObjectId, Result, TableRef};

const MAX_DDL: usize = 8 * 1024 * 1024;

fn unavailable(message: &str) -> DriverError {
    DriverError::new(ErrorKind::Unsupported, message)
}

pub(crate) async fn object_ddl(db: &mut Db, object: &ObjectId) -> Result<String> {
    let ddl = match SqlServerObject::parse(object)? {
        SqlServerObject::Relation(table, Relation::Table) => table_ddl(db, &table).await?,
        SqlServerObject::Relation(name, Relation::View) | SqlServerObject::Module(name, _) => {
            module_ddl(db, &name).await?
        }
        SqlServerObject::Sequence(name) => sequence_ddl(db, &name, None).await?,
        SqlServerObject::Index(table, index) => index_ddl(db, &table, Some(&index))
            .await?
            .pop()
            .ok_or_else(|| stale("index"))?,
        SqlServerObject::Key(name, key) => key_ddl(db, &name, key).await?,
        SqlServerObject::Schema(_) | SqlServerObject::Group(..) | SqlServerObject::Column(..) => {
            return Err(unavailable("DDL is unavailable for this SQL Server object"));
        }
    };
    if ddl.len() > MAX_DDL {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "The object DDL exceeds the display limit",
        ));
    }
    Ok(ddl)
}

pub(crate) async fn module_ddl(db: &mut Db, name: &TableRef) -> Result<String> {
    let row = db
        .first(
            "SELECT m.definition, m.uses_ansi_nulls, m.uses_quoted_identifier FROM sys.all_objects o LEFT JOIN sys.all_sql_modules m ON m.object_id = o.object_id WHERE o.object_id = OBJECT_ID(@P1)",
            &[&qualified(name)],
        )
        .await?
        .ok_or_else(|| stale("object"))?;
    let mut values = row.into_iter();
    let definition = values
        .next()
        .flatten()
        .ok_or_else(|| unavailable("The definition is encrypted, or your login cannot read it"))?;
    let mut settings = String::new();
    for option in ["ANSI_NULLS", "QUOTED_IDENTIFIER"] {
        if !yes(values.next()) {
            settings.push_str(&format!("SET {option} OFF;\nGO\n"));
        }
    }
    Ok(format!("{settings}{}", definition.trim()))
}

pub(crate) async fn sequence_ddl(
    db: &mut Db,
    name: &TableRef,
    next: Option<&str>,
) -> Result<String> {
    let row = db
        .first(
            "SELECT TYPE_NAME(q.user_type_id), q.precision, CONVERT(varchar(50), q.start_value), CONVERT(varchar(50), q.increment), CONVERT(varchar(50), q.minimum_value), CONVERT(varchar(50), q.maximum_value), q.is_cycling, q.is_cached, q.cache_size FROM sys.sequences q WHERE q.object_id = OBJECT_ID(@P1)",
            &[&qualified(name)],
        )
        .await?
        .ok_or_else(|| stale("sequence"))?;
    let mut values = row.into_iter();
    let base = required(values.next())?;
    let precision = required(values.next())?;
    let data_type = if matches!(base.as_str(), "decimal" | "numeric") {
        format!("{base}({precision},0)")
    } else {
        base
    };
    let mut ddl = format!("CREATE SEQUENCE {}\n  AS {data_type}", qualified(name));
    for clause in ["START WITH", "INCREMENT BY", "MINVALUE", "MAXVALUE"] {
        let stored = required(values.next())?;
        let start = next.filter(|_| clause == "START WITH");
        ddl.push_str(&format!("\n  {clause} {}", start.unwrap_or(&stored)));
    }
    ddl.push_str(if yes(values.next()) {
        "\n  CYCLE"
    } else {
        "\n  NO CYCLE"
    });
    let cached = yes(values.next());
    match (cached, values.next().flatten()) {
        (false, _) => ddl.push_str("\n  NO CACHE"),
        (true, Some(size)) => ddl.push_str(&format!("\n  CACHE {size}")),
        (true, None) => ddl.push_str("\n  CACHE"),
    }
    ddl.push(';');
    Ok(ddl)
}

async fn key_ddl(db: &mut Db, name: &TableRef, kind: Key) -> Result<String> {
    let row = db
        .first(
            "SELECT SCHEMA_NAME(p.schema_id), p.name FROM sys.objects k JOIN sys.objects p ON p.object_id = k.parent_object_id WHERE k.object_id = OBJECT_ID(@P1)",
            &[&qualified(name)],
        )
        .await?
        .ok_or_else(|| stale("key"))?;
    let mut values = row.into_iter();
    let table = TableRef::new(required(values.next())?, required(values.next())?);
    let key = keys(db.rows(KEYS_SQL, &[&qualified(&table)]).await?)?
        .into_iter()
        .find(|key| key.name == name.name && key.key == kind)
        .ok_or_else(|| stale("key"))?;
    Ok(format!(
        "ALTER TABLE {} ADD CONSTRAINT {} {};",
        qualified(&table),
        quote(&key.name),
        key_definition(&key)
    ))
}

fn index_statement(table: &TableRef, name: &str, rows: &[Texts]) -> Result<String> {
    let first = rows.first().ok_or_else(|| stale("index"))?;
    let flag = |index: usize| first.get(index).cloned().flatten().as_deref() == Some("1");
    let kind = first.get(1).cloned().flatten().unwrap_or_default();
    let mut key_columns = Vec::new();
    let mut included = Vec::new();
    for row in rows {
        let Some(column) = row.get(4).cloned().flatten() else {
            continue;
        };
        let set = |index: usize| row.get(index).cloned().flatten().as_deref() == Some("1");
        if set(6) {
            included.push(quote(&column));
        } else {
            key_columns.push(quote(&column) + if set(5) { " DESC" } else { "" });
        }
    }
    let on = format!("INDEX {} ON {}", quote(name), qualified(table));
    let mut ddl = match kind.as_str() {
        "CLUSTERED COLUMNSTORE" => format!("CREATE CLUSTERED COLUMNSTORE {on}"),
        "NONCLUSTERED COLUMNSTORE" => format!(
            "CREATE NONCLUSTERED COLUMNSTORE {on} ({})",
            included.join(", ")
        ),
        "CLUSTERED" | "NONCLUSTERED" => {
            let mut ddl = format!(
                "CREATE {}{kind} {on} ({})",
                if flag(2) { "UNIQUE " } else { "" },
                key_columns.join(", ")
            );
            if !included.is_empty() {
                ddl.push_str(&format!(" INCLUDE ({})", included.join(", ")));
            }
            ddl
        }
        other => {
            return Err(unavailable(&format!(
                "ChoscorDB cannot write the DDL of a {other} index"
            )));
        }
    };
    if let Some(filter) = first.get(3).cloned().flatten() {
        ddl.push_str(&format!(" WHERE {filter}"));
    }
    ddl.push(';');
    Ok(ddl)
}

pub(crate) async fn index_ddl(
    db: &mut Db,
    table: &TableRef,
    only: Option<&str>,
) -> Result<Vec<String>> {
    let rows = db
        .rows(
            "SELECT i.name, i.type_desc, i.is_unique, i.filter_definition, c.name, ic.is_descending_key, ic.is_included_column FROM sys.indexes i LEFT JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id LEFT JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE i.object_id = OBJECT_ID(@P1) AND i.type > 0 AND i.is_hypothetical = 0 AND ((@P2 = N'' AND i.is_primary_key = 0 AND i.is_unique_constraint = 0) OR i.name = @P2) ORDER BY i.name, ic.is_included_column, ic.key_ordinal, ic.index_column_id",
            &[&qualified(table), only.unwrap_or("")],
        )
        .await?;
    let mut grouped: Vec<(String, Vec<Texts>)> = Vec::new();
    for row in rows {
        let name = required(row.first().cloned())?;
        match grouped.last_mut() {
            Some((last, rows)) if *last == name => rows.push(row),
            _ => grouped.push((name, vec![row])),
        }
    }
    grouped
        .iter()
        .map(|(name, rows)| match index_statement(table, name, rows) {
            Err(error) if only.is_none() && error.kind == ErrorKind::Unsupported => Ok(format!(
                "-- {}: {}",
                quote(name).replace(['\r', '\n'], " "),
                error.message
            )),
            other => other,
        })
        .collect()
}

async fn table_ddl(db: &mut Db, table: &TableRef) -> Result<String> {
    relation_exists(db, table).await?;
    let name = qualified(table);
    let mut lines = column_lines(db, &name).await?;
    for key in keys(db.rows(KEYS_SQL, &[&name]).await?)? {
        lines.push(format!(
            "CONSTRAINT {} {}",
            quote(&key.name),
            key_definition(&key)
        ));
    }
    for row in db
        .rows(
            "SELECT k.name, k.definition FROM sys.check_constraints k WHERE k.parent_object_id = OBJECT_ID(@P1) ORDER BY k.name",
            &[&name],
        )
        .await?
    {
        let mut values = row.into_iter();
        lines.push(format!(
            "CONSTRAINT {} CHECK {}",
            quote(&required(values.next())?),
            required(values.next())?
        ));
    }
    let mut ddl = format!("CREATE TABLE {name} (\n  {}\n);", lines.join(",\n  "));
    for index in index_ddl(db, table, None).await? {
        ddl.push_str(&format!("\n\n{index}"));
    }
    let triggers = db
        .rows(
            "SELECT t.name FROM sys.triggers t WHERE t.parent_id = OBJECT_ID(@P1) ORDER BY t.name",
            &[&name],
        )
        .await?;
    for row in triggers {
        let trigger = TableRef::new(&table.schema, required(row.into_iter().next())?);
        match module_ddl(db, &trigger).await {
            Ok(definition) => ddl.push_str(&format!("\nGO\n\n{definition}")),
            Err(error) if error.kind == ErrorKind::Unsupported => {}
            Err(error) => return Err(error),
        }
    }
    Ok(ddl)
}

pub(crate) async fn column_lines(db: &mut Db, name: &str) -> Result<Vec<String>> {
    let columns = db
        .rows(
            format!(
                "SELECT c.name, CASE WHEN t.is_user_defined = 1 THEN QUOTENAME(SCHEMA_NAME(t.schema_id), '\"') + '.' + QUOTENAME(t.name, '\"') END, x.definition, x.is_persisted, CONVERT(varchar(50), y.seed_value), CONVERT(varchar(50), y.increment_value), CASE WHEN c.collation_name <> CONVERT(sysname, DATABASEPROPERTYEX(DB_NAME(), 'Collation')) THEN c.collation_name END, c.is_sparse, c.is_rowguidcol, c.generated_always_type, c.is_hidden, d.name, d.is_system_named, d.definition, c.is_nullable, {COLUMN_TYPE} {COLUMN_FROM} LEFT JOIN sys.computed_columns x ON x.object_id = c.object_id AND x.column_id = c.column_id LEFT JOIN sys.identity_columns y ON y.object_id = c.object_id AND y.column_id = c.column_id LEFT JOIN sys.default_constraints d ON d.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id"
            ),
            &[name],
        )
        .await?;
    columns.into_iter().map(column_line).collect()
}

fn column_line(row: Texts) -> Result<String> {
    let mut values = row.into_iter();
    let name = quote(&required(values.next())?);
    let alias = values.next().flatten();
    let computed = values.next().flatten();
    let persisted = yes(values.next());
    if let Some(expression) = computed {
        return Ok(format!(
            "{name} AS {expression}{}",
            if persisted { " PERSISTED" } else { "" }
        ));
    }
    let identity = values.next().flatten().zip(values.next().flatten());
    let collation = values.next().flatten();
    let sparse = yes(values.next());
    let row_guid = yes(values.next());
    let generated = values.next().flatten();
    let hidden = yes(values.next());
    let default_name = values.next().flatten();
    let system_named = yes(values.next());
    let default = values.next().flatten();
    let nullable = yes(values.next());
    let data_type = column_type(&mut values)?.name;
    let mut line = format!("{name} {}", alias.unwrap_or(data_type));
    if let Some(collation) = collation {
        line.push_str(&format!(" COLLATE {collation}"));
    }
    if sparse {
        line.push_str(" SPARSE");
    }
    match generated.as_deref() {
        Some("1") => line.push_str(" GENERATED ALWAYS AS ROW START"),
        Some("2") => line.push_str(" GENERATED ALWAYS AS ROW END"),
        _ => {}
    }
    if hidden {
        line.push_str(" HIDDEN");
    }
    if let Some((seed, increment)) = identity {
        line.push_str(&format!(" IDENTITY({seed}, {increment})"));
    }
    if row_guid {
        line.push_str(" ROWGUIDCOL");
    }
    line.push_str(if nullable { " NULL" } else { " NOT NULL" });
    if let Some(default) = default {
        if let Some(name) = default_name.filter(|_| !system_named) {
            line.push_str(&format!(" CONSTRAINT {}", quote(&name)));
        }
        line.push_str(&format!(" DEFAULT {default}"));
    }
    Ok(line)
}
