use crate::{
    connect::Flavor,
    frame::{Answer, Rows},
    kind::quoted,
    store::{CqlStore, Page},
};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, ErrorKind, MetadataProperty, Result, Value};
use choscordb_nosql::{
    ColumnRole, Dataset, DatasetGroup, DatasetRef, Index, RowBatch, Table, TableColumn,
    WideColumnStore,
    error::{stale, unsupported},
};
use choscordb_sql_language::cql_plain_select;

const TABLES: &str = "table";
const VIEWS: &str = "view";
pub(crate) const COUNTER: &str = "counter";
const VIEW_REASON: &str =
    "The data of a materialized view is read-only. Change the rows in its table.";
const SYSTEM_REASON: &str = "The tables of the system keyspaces are read-only.";

pub(crate) fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Text(text) | Value::Json(text) | Value::FallbackText { text, .. }) => {
            text.clone()
        }
        _ => String::new(),
    }
}

fn filter(table: &DatasetRef) -> String {
    format!(
        "keyspace_name = {} AND table_name = {}",
        quoted(&table.namespace),
        quoted(&table.name)
    )
}

fn schema(keyspace: &str) -> &'static str {
    if keyspace == "system_views" || keyspace == "system_virtual_schema" {
        "system_virtual_schema"
    } else {
        "system_schema"
    }
}

fn role(kind: &str) -> ColumnRole {
    match kind {
        "partition_key" => ColumnRole::Partition,
        "clustering" => ColumnRole::Clustering,
        "static" => ColumnRole::Static,
        _ => ColumnRole::Regular,
    }
}

fn columns(found: &Rows) -> Vec<TableColumn> {
    let mut columns: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            let position = match row.get(3) {
                Some(Value::Integer(position)) => *position,
                _ => 0,
            };
            let database_type = text(row.get(2));
            let column = TableColumn {
                name: text(row.first()),
                counter: database_type == COUNTER,
                database_type,
                role: role(&text(row.get(1))),
            };
            (column.role, position, column)
        })
        .collect();
    columns.sort_by(
        |(role, position, column), (other_role, other_position, other)| {
            (role, position, &column.name).cmp(&(other_role, other_position, &other.name))
        },
    );
    columns.into_iter().map(|(_, _, column)| column).collect()
}

#[async_trait]
impl<F: Flavor> WideColumnStore for CqlStore<F> {
    const GROUPS: &'static [DatasetGroup] = &[
        DatasetGroup {
            tag: TABLES,
            label: "Tables",
            view: false,
        },
        DatasetGroup {
            tag: VIEWS,
            label: "Materialized views",
            view: true,
        },
    ];
    type Page = Vec<u8>;

    async fn tables(
        &mut self,
        keyspace: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let schema = schema(keyspace);
        if group.view && schema != "system_schema" {
            return Ok((Vec::new(), None));
        }
        let (name, table, detail) = if group.view {
            ("view_name", "views", "base_table_name")
        } else {
            ("table_name", "tables", "comment")
        };
        let found = self
            .all(&format!(
                "SELECT {name}, {detail} FROM {schema}.{table} WHERE keyspace_name = {}",
                quoted(keyspace)
            ))
            .await?;
        let label = if group.view { "Table" } else { "Comment" };
        let mut datasets: Vec<_> = found
            .rows
            .iter()
            .map(|row| {
                let detail = text(row.get(1));
                Dataset {
                    name: text(row.first()),
                    properties: (!detail.is_empty())
                        .then(|| MetadataProperty::available(label, detail))
                        .into_iter()
                        .collect(),
                }
            })
            .collect();
        datasets.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(window.slice(datasets))
    }

    async fn table(&mut self, table: &DatasetRef) -> Result<Table> {
        let schema = schema(&table.namespace);
        let found = self
            .all(&format!(
                "SELECT column_name, kind, type, position FROM {schema}.columns WHERE {}",
                filter(table)
            ))
            .await?;
        let columns = columns(&found);
        if columns.is_empty() {
            return Err(stale(&table.name));
        }
        let read_only = if table.namespace.starts_with("system") {
            SYSTEM_REASON
        } else {
            let views = self
                .texts(&format!(
                    "SELECT view_name FROM system_schema.views WHERE keyspace_name = {} AND view_name = {}",
                    quoted(&table.namespace),
                    quoted(&table.name)
                ))
                .await?;
            if views.is_empty() { "" } else { VIEW_REASON }
        };
        Ok(Table { columns, read_only })
    }

    async fn indexes(&mut self, table: &DatasetRef) -> Result<Vec<Index>> {
        if table.namespace.starts_with("system") {
            return Ok(Vec::new());
        }
        let found = self
            .all(&format!(
                "SELECT index_name, kind, options FROM system_schema.indexes WHERE {}",
                filter(table)
            ))
            .await?;
        Ok(found
            .rows
            .iter()
            .map(|row| Index {
                name: text(row.first()),
                properties: vec![
                    MetadataProperty::available("Kind", text(row.get(1))),
                    MetadataProperty::available("Options", text(row.get(2))),
                ],
            })
            .collect())
    }

    async fn definition(&mut self, table: &DatasetRef) -> Result<String> {
        let found = self
            .all(&format!("DESCRIBE {}", table.qualified()))
            .await
            .map_err(|error| match error.kind {
                ErrorKind::Query if error.message.contains("no viable alternative") => {
                    unsupported("This server version cannot show the definition of a table.")
                }
                _ => error,
            })?;
        let statement = found
            .columns
            .iter()
            .position(|column| column.name == "create_statement")
            .ok_or_else(|| self.unreadable())?;
        let statements: Vec<_> = found
            .rows
            .iter()
            .map(|row| text(row.get(statement)))
            .collect();
        Ok(statements.join("\n\n"))
    }

    async fn rows(
        &mut self,
        table: &DatasetRef,
        after: Option<Vec<u8>>,
        count: usize,
    ) -> Result<RowBatch<Vec<u8>>> {
        let page = Page {
            after: after.as_deref(),
            count,
        };
        let statement = format!("SELECT * FROM {}", table.qualified());
        let (Answer::Rows(found), _) = self.page(&statement, page).await? else {
            return Err(self.unreadable());
        };
        Ok(RowBatch {
            columns: found
                .columns
                .into_iter()
                .map(|column| column.name)
                .collect(),
            rows: found.rows,
            next: found.next,
        })
    }

    async fn query_source(&mut self, statement: &str) -> Result<Option<(DatasetRef, Vec<String>)>> {
        if !cql_plain_select(statement) {
            return Ok(None);
        }
        let columns = self.result_columns(statement).await?;
        let Some((keyspace, table)) = columns.first().and_then(|column| column.table.clone())
        else {
            return Ok(None);
        };
        let names = columns.into_iter().map(|column| column.name).collect();
        Ok(Some((DatasetRef::new(keyspace, table), names)))
    }
}
