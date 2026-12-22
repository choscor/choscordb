use crate::{id, limit, normalize, quote};
use choscordb_driver_api::{
    DriverError, ErrorKind, MetadataProperty, ObjectId, ObjectKind, Result, SchemaObject,
};
use mysql_async::{Conn, prelude::Queryable};

const MAX_ROWS: usize = 10_000;
const KEYS_SQL: &str = "SELECT k.CONSTRAINT_NAME, k.COLUMN_NAME, k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME, r.UPDATE_RULE, r.DELETE_RULE FROM information_schema.KEY_COLUMN_USAGE k LEFT JOIN information_schema.REFERENTIAL_CONSTRAINTS r ON r.CONSTRAINT_SCHEMA = ? AND r.TABLE_NAME = ? AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME WHERE k.TABLE_SCHEMA = ? AND k.TABLE_NAME = ? ORDER BY k.CONSTRAINT_NAME <> 'PRIMARY', k.CONSTRAINT_NAME, k.ORDINAL_POSITION LIMIT 10001";
const INDEXES_SQL: &str = "SELECT INDEX_NAME, CAST(NON_UNIQUE AS SIGNED), INDEX_TYPE, COLUMN_NAME, CAST(SUB_PART AS SIGNED) FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY INDEX_NAME <> 'PRIMARY', INDEX_NAME, SEQ_IN_INDEX LIMIT 10001";

type KeyRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
type IndexRow = (String, i64, String, Option<String>, Option<i64>);

struct Reference {
    table: String,
    columns: Vec<String>,
    rules: String,
}
struct Key {
    name: String,
    columns: Vec<String>,
    reference: Option<Reference>,
}
struct Index {
    name: String,
    unique: bool,
    method: String,
    columns: Vec<String>,
}

fn rule(event: &str, action: Option<String>) -> String {
    action
        .filter(|action| action != "NO ACTION")
        .map(|action| format!(" ON {event} {action}"))
        .unwrap_or_default()
}

fn group_keys(rows: Vec<KeyRow>) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for (name, column, schema, table, referenced, update, delete) in rows {
        if keys.last().is_none_or(|key| key.name != name) {
            keys.push(Key {
                name,
                columns: Vec::new(),
                reference: schema.zip(table).map(|(schema, table)| Reference {
                    table: format!("{}.{}", quote(&schema), quote(&table)),
                    columns: Vec::new(),
                    rules: rule("UPDATE", update) + &rule("DELETE", delete),
                }),
            });
        }
        if let Some(key) = keys.last_mut() {
            key.columns.push(quote(&column));
            if let Some((reference, column)) = key.reference.as_mut().zip(referenced) {
                reference.columns.push(quote(&column));
            }
        }
    }
    keys
}

fn group_indexes(rows: Vec<IndexRow>) -> Vec<Index> {
    let mut indexes: Vec<Index> = Vec::new();
    for (name, non_unique, method, column, prefix) in rows {
        if indexes.last().is_none_or(|index| index.name != name) {
            indexes.push(Index {
                name,
                unique: non_unique == 0,
                method,
                columns: Vec::new(),
            });
        }
        if let Some(index) = indexes.last_mut() {
            let mut column = column.map_or_else(|| "(expression)".into(), |name| quote(&name));
            if let Some(prefix) = prefix {
                column.push_str(&format!("({prefix})"));
            }
            index.columns.push(column);
        }
    }
    indexes
}

impl Key {
    fn kind(&self) -> ObjectKind {
        if self.reference.is_some() {
            ObjectKind::ForeignKey
        } else if self.name == "PRIMARY" {
            ObjectKind::PrimaryKey
        } else {
            ObjectKind::UniqueKey
        }
    }
    fn definition(&self) -> String {
        let columns = self.columns.join(", ");
        match &self.reference {
            Some(reference) => format!(
                "FOREIGN KEY ({columns}) REFERENCES {} ({}){}",
                reference.table,
                reference.columns.join(", "),
                reference.rules
            ),
            None if self.name == "PRIMARY" => format!("PRIMARY KEY ({columns})"),
            None => format!("UNIQUE ({columns})"),
        }
    }
}

impl Index {
    fn definition(&self, schema: &str, table: &str) -> String {
        let table = format!("{}.{}", quote(schema), quote(table));
        let columns = self.columns.join(", ");
        if self.name == "PRIMARY" {
            return format!("ALTER TABLE {table} ADD PRIMARY KEY ({columns})");
        }
        let kind = match self.method.as_str() {
            method @ ("FULLTEXT" | "SPATIAL") => format!("{method} "),
            _ if self.unique => "UNIQUE ".into(),
            _ => String::new(),
        };
        format!(
            "CREATE {kind}INDEX {} ON {table} ({columns})",
            quote(&self.name)
        )
    }
}

fn node(
    parent: &ObjectId,
    path: [&str; 4],
    kind: ObjectKind,
    properties: Vec<MetadataProperty>,
) -> SchemaObject {
    SchemaObject {
        id: id(&path),
        parent: Some(parent.clone()),
        name: path[3].to_owned(),
        qualified_name: format!("{}.{}.{}", quote(path[0]), quote(path[1]), quote(path[3])),
        kind,
        has_children: false,
        column: None,
        properties,
    }
}

async fn load_indexes(conn: &mut Conn, schema: &str, table: &str) -> Result<Vec<Index>> {
    let rows: Vec<IndexRow> = conn
        .exec(INDEXES_SQL, (schema, table))
        .await
        .map_err(normalize)?;
    if rows.len() > MAX_ROWS {
        return Err(limit());
    }
    Ok(group_indexes(rows))
}

pub(crate) async fn index_ddl(conn: &mut Conn, object: &ObjectId) -> Result<Option<String>> {
    let Ok([schema, table, kind, name]) = serde_json::from_str::<[String; 4]>(&object.0) else {
        return Ok(None);
    };
    if kind != "index" {
        return Ok(None);
    }
    load_indexes(conn, &schema, &table)
        .await?
        .iter()
        .find(|index| index.name == name)
        .map(|index| Some(index.definition(&schema, &table)))
        .ok_or_else(|| DriverError::new(ErrorKind::StaleHandle, "The index no longer exists"))
}

pub(crate) async fn children(
    conn: &mut Conn,
    parent: &ObjectId,
    schema: &str,
    table: &str,
) -> Result<Vec<SchemaObject>> {
    let rows: Vec<KeyRow> = conn
        .exec(KEYS_SQL, (schema, table, schema, table))
        .await
        .map_err(normalize)?;
    if rows.len() > MAX_ROWS {
        return Err(limit());
    }
    let mut result = Vec::new();
    for key in group_keys(rows) {
        result.push(node(
            parent,
            [schema, table, "key", &key.name],
            key.kind(),
            vec![MetadataProperty::available("Definition", key.definition())],
        ));
    }
    for index in load_indexes(conn, schema, table).await? {
        result.push(node(
            parent,
            [schema, table, "index", &index.name],
            ObjectKind::Index,
            vec![
                MetadataProperty::flag("Unique", index.unique),
                MetadataProperty::available("Type", &index.method),
                MetadataProperty::available("Columns", index.columns.join(", ")),
                MetadataProperty::available("Definition", index.definition(schema, table)),
            ],
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Option<String> {
        Some(value.into())
    }

    #[test]
    fn keys_group_their_columns_and_show_the_referential_actions() {
        let keys = group_keys(vec![
            ("PRIMARY".into(), "id".into(), None, None, None, None, None),
            ("mail".into(), "a`b".into(), None, None, None, None, None),
            (
                "owner".into(),
                "x".into(),
                text("shop"),
                text("people"),
                text("x"),
                text("NO ACTION"),
                text("CASCADE"),
            ),
            (
                "owner".into(),
                "y".into(),
                text("shop"),
                text("people"),
                text("y"),
                text("NO ACTION"),
                text("CASCADE"),
            ),
        ]);
        let shown: Vec<_> = keys
            .iter()
            .map(|key| (key.kind(), key.definition()))
            .collect();
        assert_eq!(
            shown,
            [
                (ObjectKind::PrimaryKey, "PRIMARY KEY (`id`)".to_owned()),
                (ObjectKind::UniqueKey, "UNIQUE (`a``b`)".to_owned()),
                (
                    ObjectKind::ForeignKey,
                    "FOREIGN KEY (`x`, `y`) REFERENCES `shop`.`people` (`x`, `y`) ON DELETE CASCADE"
                        .to_owned()
                ),
            ]
        );
    }

    #[test]
    fn indexes_group_their_columns_with_prefixes_and_expressions() {
        let indexes = group_indexes(vec![
            ("one".into(), 0, "BTREE".into(), text("id"), None),
            ("two".into(), 1, "BTREE".into(), text("name"), Some(10)),
            ("two".into(), 1, "BTREE".into(), None, None),
        ]);
        assert_eq!(indexes.len(), 2);
        assert!(indexes[0].unique && !indexes[1].unique);
        assert_eq!(
            indexes[1].definition("shop", "people"),
            "CREATE INDEX `two` ON `shop`.`people` (`name`(10), (expression))"
        );
    }
}
