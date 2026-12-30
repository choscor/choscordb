use crate::{
    error::fields_changed,
    object::{Dataset, DatasetRef},
    store::{Browse, BrowsePage, DatasetGroup, Family, Field, Index, PageLimit, Store, Structure},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    CatalogWindow, Column, EditColumn, EditQueryTarget, EditTarget, MetadataProperty, Result, Row,
    row_estimated_bytes,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ColumnRole {
    Partition,
    Clustering,
    Static,
    Regular,
}

impl ColumnRole {
    fn is_key(self) -> bool {
        matches!(self, Self::Partition | Self::Clustering)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Partition => "Partition key",
            Self::Clustering => "Clustering key",
            Self::Static => "Static",
            Self::Regular => "Regular",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TableColumn {
    pub name: String,
    pub database_type: String,
    pub role: ColumnRole,
    pub counter: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub columns: Vec<TableColumn>,
    pub read_only: &'static str,
}

#[derive(Clone, Debug)]
pub struct RowBatch<P> {
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    pub next: Option<P>,
}

#[async_trait]
pub trait WideColumnStore: Store {
    const GROUPS: &'static [DatasetGroup];
    type Page: Clone + Send + Sync + 'static;

    async fn tables(
        &mut self,
        keyspace: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)>;
    async fn table(&mut self, table: &DatasetRef) -> Result<Table>;
    async fn indexes(&mut self, table: &DatasetRef) -> Result<Vec<Index>>;
    async fn definition(&mut self, table: &DatasetRef) -> Result<String>;
    async fn rows(
        &mut self,
        table: &DatasetRef,
        after: Option<Self::Page>,
        count: usize,
    ) -> Result<RowBatch<Self::Page>>;
    async fn query_source(&mut self, statement: &str) -> Result<Option<(DatasetRef, Vec<String>)>>;
}

fn column(column: &TableColumn) -> Column {
    Column {
        name: column.name.clone(),
        database_type: column.database_type.clone(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: Some(!column.role.is_key()),
    }
}

fn target(name: &DatasetRef, table: Table) -> EditTarget {
    EditTarget {
        qualified_name: name.qualified(),
        parameter_style: String::new(),
        key_columns: table
            .columns
            .iter()
            .filter(|column| column.role.is_key())
            .map(|column| column.name.clone())
            .collect(),
        columns: table
            .columns
            .into_iter()
            .map(|column| EditColumn {
                generated: column.counter || column.role == ColumnRole::Static,
                nullable: !column.role.is_key(),
                key: column.role.is_key(),
                name: column.name,
                database_type: column.database_type,
            })
            .collect(),
        reason: table.read_only.into(),
    }
}

#[derive(Clone)]
pub struct RowPosition<P> {
    after: Option<P>,
    count: Option<usize>,
}

fn fitting(rows: usize, used: usize, limit: usize) -> usize {
    let share = rows as u128 * limit as u128 / used.max(1) as u128;
    usize::try_from(share).unwrap_or(rows).clamp(1, rows - 1)
}

pub struct WideColumns;

#[async_trait]
impl<S: WideColumnStore> Family<S> for WideColumns {
    const GROUPS: &'static [DatasetGroup] = S::GROUPS;
    type Position = RowPosition<S::Page>;

    async fn datasets(
        store: &mut S,
        namespace: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        store.tables(namespace, group, window).await
    }

    async fn structure(store: &mut S, dataset: &DatasetRef) -> Result<Structure> {
        let table = store.table(dataset).await?;
        Ok(Structure {
            fields: table
                .columns
                .iter()
                .map(|found| Field {
                    column: column(found),
                    key: found.role.is_key(),
                    properties: vec![MetadataProperty::available("Role", found.role.label())],
                })
                .collect(),
            indexes: store.indexes(dataset).await?,
        })
    }

    async fn definition(store: &mut S, dataset: &DatasetRef) -> Result<String> {
        store.definition(dataset).await
    }

    async fn browse(store: &mut S, dataset: &DatasetRef) -> Result<Browse<Self::Position>> {
        Ok(Browse {
            columns: store
                .table(dataset)
                .await?
                .columns
                .iter()
                .map(column)
                .collect(),
            start: RowPosition {
                after: None,
                count: None,
            },
        })
    }

    async fn page(
        store: &mut S,
        dataset: &DatasetRef,
        columns: &[Column],
        mut position: Self::Position,
        limit: PageLimit,
    ) -> Result<BrowsePage<Self::Position>> {
        loop {
            let count = position.count.unwrap_or(limit.rows).min(limit.rows);
            let batch = store.rows(dataset, position.after.clone(), count).await?;
            let same = batch.columns.len() == columns.len()
                && batch
                    .columns
                    .iter()
                    .zip(columns)
                    .all(|(found, expected)| *found == expected.name);
            if !same {
                return Err(fields_changed());
            }
            let used: usize = batch
                .rows
                .iter()
                .map(|row| std::mem::size_of::<Row>() + row_estimated_bytes(row))
                .sum();
            if used > limit.bytes && batch.rows.len() > 1 {
                position.count = Some(fitting(batch.rows.len(), used, limit.bytes));
                continue;
            }
            let next = batch.next.map(|after| RowPosition {
                after: Some(after),
                count: position.count,
            });
            match next {
                Some(next) if batch.rows.is_empty() => position = next,
                next => {
                    return Ok(BrowsePage {
                        rows: batch.rows,
                        next,
                    });
                }
            }
        }
    }

    async fn edit_target(store: &mut S, dataset: &DatasetRef) -> Result<EditTarget> {
        Ok(target(dataset, store.table(dataset).await?))
    }

    async fn edit_query(
        store: &mut S,
        statement: &str,
        names: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let Some((dataset, sources)) = store.query_source(statement).await? else {
            return Ok(EditQueryTarget::read_only(
                "Only a SELECT of the columns of one table can be edited.",
            ));
        };
        if sources != names {
            return Err(fields_changed());
        }
        let target = target(&dataset, store.table(&dataset).await?);
        let sources = sources
            .into_iter()
            .map(|name| {
                let known = target.columns.iter().any(|column| column.name == name);
                if known { name } else { String::new() }
            })
            .collect::<Vec<_>>();
        let width = sources.len();
        Ok(EditQueryTarget::resolve(target, sources, width))
    }
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn a_page_that_is_too_large_gets_smaller_each_time_until_one_row() {
        assert_eq!(fitting(1000, 4_000, 1_000), 250);
        assert_eq!(fitting(2, 1_001, 1_000), 1);
        assert_eq!(fitting(3, usize::MAX, 1), 1);
    }
}
