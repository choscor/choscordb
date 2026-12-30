use crate::catalog::{bounded, required};
use crate::object::quote;
use crate::session::{Client, Texts};
use choscordb_driver_api::{
    BackupColumn, BackupInsert, BackupObject, BackupRows, BackupScript, Result,
    clickhouse_literal as literal, dependencies_first,
};
use std::collections::HashMap;

const SCOPE: &str = "SELECT currentDatabase()";
const TABLES: &str = "SELECT name, engine, create_table_query FROM system.tables WHERE database = currentDatabase() AND NOT is_temporary ORDER BY name";
const COLUMNS: &str = "SELECT table, name, type, default_kind FROM system.columns WHERE database = currentDatabase() AND default_kind NOT IN ('ALIAS', 'EPHEMERAL') ORDER BY table, position";
const POLICIES: &str = "SELECT 'the row policy ' || name || ' (rows that it hides are not in the backup)' FROM system.row_policies WHERE database = currentDatabase()";
const SETTINGS: &str = "SETTINGS input_format_null_as_default = 0, insert_allow_materialized_columns = 1, optimize_on_insert = 0, insert_deduplicate = 0, async_insert = 0, max_partitions_per_insert_block = 0";
const KEEP_NESTED: &str = "SET flatten_nested = 0";
const DEFAULT_NESTED: &str = "SET flatten_nested = DEFAULT";
const LOG_ENGINES: [&str; 4] = ["Log", "TinyLog", "StripeLog", "Memory"];
const RULE_ENGINES: [&str; 3] = ["Distributed", "Merge", "Null"];
const HIDDEN: &str = "[HIDDEN]";

fn known(row: &Texts, index: usize) -> &str {
    row.get(index)
        .and_then(Option::as_deref)
        .unwrap_or_default()
}

struct Listed<'a> {
    name: &'a str,
    engine: &'a str,
    create: &'a str,
}

fn plain_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|next| next.is_ascii_alphanumeric() || next == '_')
}

fn written_name(name: &str) -> Vec<String> {
    let escaped = name.replace('\\', "\\\\").replace('`', "\\`");
    let mut names = vec![format!("`{escaped}`")];
    if plain_name(name) {
        names.push(name.to_owned());
    }
    names
}

fn without_database(create: &str, database: &str, name: &str) -> String {
    for database in written_name(database) {
        for name in written_name(name) {
            let named = format!(" {database}.{name}");
            let Some((head, tail)) = create.split_once(&named) else {
                continue;
            };
            let words = ["CREATE", "TABLE", "VIEW", "MATERIALIZED", "DICTIONARY"];
            if head.split(' ').all(|word| words.contains(&word)) {
                return format!("{head} {name}{tail}");
            }
        }
    }
    create.to_owned()
}

fn names_database(create: &str, database: &str) -> bool {
    written_name(database)
        .iter()
        .any(|name| create.contains(&format!("{name}.")))
        || create.contains(&literal(database))
}

fn reason(item: &Listed) -> Option<&'static str> {
    if item.create.contains(HIDDEN) {
        return Some("ClickHouse hides a password in its definition");
    }
    if item.engine == "MaterializedView" && !item.create.contains(" TO ") {
        return Some(
            "it is a materialized view that stores its own rows. Use a view with a TO table",
        );
    }
    let copied = item.engine.ends_with("MergeTree")
        || LOG_ENGINES.contains(&item.engine)
        || RULE_ENGINES.contains(&item.engine)
        || matches!(item.engine, "View" | "MaterializedView" | "Dictionary");
    (!copied).then_some("its engine keeps its rows outside of the tables that ChoscorDB can read")
}

fn backup_column(name: &str, database_type: &str) -> Option<BackupColumn> {
    let mut column = BackupColumn::plain(name, database_type);
    let states = database_type.replace("SimpleAggregateFunction(", "");
    if states.starts_with("AggregateFunction(") {
        column.read = Some(format!("hex({})", quote(name)));
        column.write = Some((
            "CAST(unhex(".to_owned(),
            format!("), {})", literal(database_type)),
        ));
    } else if states.contains("AggregateFunction(") {
        return None;
    }
    Some(column)
}

fn rows(item: &Listed, columns: &[Texts]) -> std::result::Result<BackupRows, String> {
    let own = columns.iter().filter(|row| known(row, 0) == item.name);
    let columns = own
        .map(|row| {
            let name = known(row, 1);
            backup_column(name, known(row, 2))
                .ok_or_else(|| format!("its column {name} has a type that ChoscorDB cannot copy"))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let names: Vec<String> = columns.iter().map(|column| quote(&column.name)).collect();
    let source = quote(item.name);
    let whole = matches!(
        item.engine,
        "MergeTree" | "ReplicatedMergeTree" | "SharedMergeTree"
    ) || LOG_ENGINES.contains(&item.engine);
    let kept = whole && !item.create.contains(" TTL ");
    Ok(BackupRows {
        insert: format!(
            "INSERT INTO {source} ({}) {SETTINGS} VALUES ",
            names.join(", ")
        ),
        batch: BackupInsert::Direct,
        count: kept.then(|| format!("SELECT count() FROM {source}")),
        source,
        columns,
    })
}

fn drop_kind(engine: &str) -> &'static str {
    match engine {
        "View" | "MaterializedView" => "VIEW",
        "Dictionary" => "DICTIONARY",
        _ => "TABLE",
    }
}

fn mentions(create: &str, name: &str) -> bool {
    create.match_indices(name).any(|(at, found)| {
        let word = |character: Option<char>| {
            character.is_some_and(|next| next.is_alphanumeric() || next == '_')
        };
        let before = create.get(..at).and_then(|text| text.chars().next_back());
        let after = create
            .get(at + found.len()..)
            .and_then(|text| text.chars().next());
        !word(before) && !word(after)
    })
}

fn ordered<'a>(items: &'a [Listed<'a>]) -> Vec<&'a Listed<'a>> {
    let is_table = |item: &Listed| drop_kind(item.engine) == "TABLE";
    let indexes: Vec<usize> = (0..items.len()).collect();
    let mut needs: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate().filter(|(_, item)| !is_table(item)) {
        let needed = items.iter().enumerate().filter(|(other, needed)| {
            *other != index && !is_table(needed) && mentions(item.create, needed.name)
        });
        needs.insert(index, needed.map(|(other, _)| other).collect());
    }
    dependencies_first(&indexes, &needs)
        .into_iter()
        .filter_map(|index| items.get(index))
        .collect()
}

fn object(
    item: &Listed,
    scope: &str,
    columns: &[Texts],
) -> std::result::Result<BackupObject, String> {
    if let Some(reason) = reason(item) {
        return Err(reason.to_owned());
    }
    let kind = drop_kind(item.engine);
    let holds_rows = kind == "TABLE" && !RULE_ENGINES.contains(&item.engine);
    let rows = if holds_rows {
        Some(rows(item, columns)?)
    } else {
        None
    };
    Ok(BackupObject {
        label: item.name.to_owned(),
        taken: Some(format!(
            "SELECT 1 FROM system.tables WHERE database = currentDatabase() AND name = {}",
            literal(item.name)
        )),
        create: vec![without_database(item.create, scope, item.name)],
        drop: Some(format!("DROP {kind} {}", quote(item.name))),
        rows,
        after_rows: kind != "TABLE",
        belongs_to_table: kind == "TABLE",
    })
}

fn keep_nested_columns(tables: &mut Vec<BackupObject>) {
    let mut statements = tables.iter().flat_map(|table| &table.create);
    if !statements.any(|sql| sql.contains("Nested(")) {
        return;
    }
    let setting = |statement: &str| BackupObject {
        label: "the setting flatten_nested".to_owned(),
        create: vec![statement.to_owned()],
        belongs_to_table: true,
        ..BackupObject::default()
    };
    tables.insert(
        0,
        BackupObject {
            drop: Some(DEFAULT_NESTED.to_owned()),
            ..setting(KEEP_NESTED)
        },
    );
    tables.push(setting(DEFAULT_NESTED));
}

pub(crate) async fn load(client: &mut Client) -> Result<BackupScript> {
    let row = client.first(SCOPE).await?.unwrap_or_default();
    let scope = required(row.into_iter().next())?;
    let tables = bounded(client.rows(TABLES).await?)?;
    let columns = client.rows(COLUMNS).await?;
    let policies = client.rows(POLICIES).await?;
    let listed: Vec<Listed> = tables
        .iter()
        .filter(|row| !known(row, 0).starts_with(".inner"))
        .map(|row| Listed {
            name: known(row, 0),
            engine: known(row, 1),
            create: known(row, 2),
        })
        .collect();
    let mut script = BackupScript::default();
    let policies = policies
        .into_iter()
        .filter_map(|row| row.into_iter().next()?);
    script.left_out.extend(policies);
    let mut late = Vec::new();
    for item in ordered(&listed) {
        match object(item, &scope, &columns) {
            Err(reason) => script.left_out.push(format!("{} ({reason})", item.name)),
            Ok(object) => {
                let mut statements = object.create.iter();
                script.names_scope |= statements.any(|sql| names_database(sql, &scope));
                if object.after_rows {
                    late.push(object);
                } else {
                    script.objects.push(object);
                }
            }
        }
    }
    keep_nested_columns(&mut script.objects);
    script.objects.append(&mut late);
    script.scope = scope;
    Ok(script)
}
