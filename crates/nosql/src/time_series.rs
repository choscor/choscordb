use crate::{
    error::fields_changed,
    object::{Dataset, DatasetRef},
    store::{Browse, BrowsePage, DatasetGroup, Family, Field, PageLimit, Store, Structure},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    CatalogWindow, Column, EditColumn, EditQueryTarget, EditTarget, MetadataProperty, Result, Row,
    Value, row_estimated_bytes,
};

pub const TIME: &str = "time";
const READ_ONLY: &str =
    "Points are read-only here. Write a point with INSERT and line protocol in the editor.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeriesRole {
    Time,
    Tag,
    Field,
}

#[derive(Clone, Debug)]
pub struct SeriesColumn {
    pub name: String,
    pub database_type: String,
    pub role: SeriesRole,
}

#[derive(Clone, Copy, Debug)]
pub struct PointRange<'a> {
    pub from: Option<&'a str>,
    pub skip: usize,
    pub count: usize,
}

#[async_trait]
pub trait TimeSeriesStore: Store {
    const GROUPS: &'static [DatasetGroup];

    async fn measurements(
        &mut self,
        database: &str,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)>;
    async fn series_columns(&mut self, measurement: &DatasetRef) -> Result<Vec<SeriesColumn>>;
    async fn definition(&mut self, measurement: &DatasetRef) -> Result<String>;
    async fn points(
        &mut self,
        measurement: &DatasetRef,
        columns: &[SeriesColumn],
        range: PointRange<'_>,
    ) -> Result<Vec<Row>>;
}

fn column(found: &SeriesColumn) -> Column {
    Column {
        name: found.name.clone(),
        database_type: found.database_type.clone(),
        precision: None,
        scale: None,
        timezone: (found.role == SeriesRole::Time).then(|| "UTC".into()),
        nullable: Some(found.role != SeriesRole::Time),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PointPosition {
    from: Option<String>,
    skip: usize,
}

impl PointPosition {
    fn after(&self, rows: &[Row]) -> Option<Self> {
        let moment = |row: &Row| match row.first() {
            Some(Value::Timestamp(moment)) => Some(moment.clone()),
            _ => None,
        };
        let last = moment(rows.last()?)?;
        let same = rows
            .iter()
            .rev()
            .take_while(|row| moment(row).as_ref() == Some(&last))
            .count();
        let continued = self.from.as_ref() == Some(&last);
        Some(Self {
            skip: same + if continued { self.skip } else { 0 },
            from: Some(last),
        })
    }
}

fn fitting(rows: &mut Vec<Row>, limit: PageLimit) -> bool {
    let mut used = 0;
    let fits = rows
        .iter()
        .take(limit.rows)
        .take_while(|row| {
            used += std::mem::size_of::<Row>() + row_estimated_bytes(row);
            used <= limit.bytes
        })
        .count()
        .max(1);
    let more = rows.len() > fits;
    rows.truncate(fits);
    more
}

pub struct TimeSeries;

#[async_trait]
impl<S: TimeSeriesStore> Family<S> for TimeSeries {
    const GROUPS: &'static [DatasetGroup] = S::GROUPS;
    type Position = PointPosition;

    async fn datasets(
        store: &mut S,
        namespace: &str,
        _group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        store.measurements(namespace, window).await
    }

    async fn structure(store: &mut S, dataset: &DatasetRef) -> Result<Structure> {
        let columns = store.series_columns(dataset).await?;
        Ok(Structure {
            fields: columns
                .iter()
                .map(|found| Field {
                    column: column(found),
                    key: found.role != SeriesRole::Field,
                    properties: vec![MetadataProperty::available(
                        "Role",
                        match found.role {
                            SeriesRole::Time => "Time",
                            SeriesRole::Tag => "Tag",
                            SeriesRole::Field => "Field",
                        },
                    )],
                })
                .collect(),
            indexes: Vec::new(),
        })
    }

    async fn definition(store: &mut S, dataset: &DatasetRef) -> Result<String> {
        store.definition(dataset).await
    }

    async fn browse(store: &mut S, dataset: &DatasetRef) -> Result<Browse<Self::Position>> {
        Ok(Browse {
            columns: store
                .series_columns(dataset)
                .await?
                .iter()
                .map(column)
                .collect(),
            start: PointPosition::default(),
        })
    }

    async fn page(
        store: &mut S,
        dataset: &DatasetRef,
        columns: &[Column],
        position: Self::Position,
        limit: PageLimit,
    ) -> Result<BrowsePage<Self::Position>> {
        let found = store.series_columns(dataset).await?;
        let same = found.len() == columns.len()
            && found
                .iter()
                .zip(columns)
                .all(|(found, shown)| found.name == shown.name);
        if !same {
            return Err(fields_changed());
        }
        let range = PointRange {
            from: position.from.as_deref(),
            skip: position.skip,
            count: limit.rows + 1,
        };
        let mut rows = store.points(dataset, &found, range).await?;
        let more = fitting(&mut rows, limit);
        let next = more.then(|| position.after(&rows)).flatten();
        Ok(BrowsePage { rows, next })
    }

    async fn edit_target(store: &mut S, dataset: &DatasetRef) -> Result<EditTarget> {
        let columns = store.series_columns(dataset).await?;
        Ok(EditTarget {
            qualified_name: dataset.qualified(),
            parameter_style: String::new(),
            key_columns: Vec::new(),
            columns: columns
                .into_iter()
                .map(|column| EditColumn {
                    nullable: column.role != SeriesRole::Time,
                    generated: false,
                    key: false,
                    name: column.name,
                    database_type: column.database_type,
                })
                .collect(),
            reason: READ_ONLY.into(),
        })
    }

    async fn edit_query(
        _store: &mut S,
        _statement: &str,
        _columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        Ok(EditQueryTarget::read_only(READ_ONLY))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(times: &[&str]) -> Vec<Row> {
        times
            .iter()
            .map(|time| vec![Value::Timestamp((*time).into())])
            .collect()
    }

    #[test]
    fn points_with_the_same_time_are_shown_one_time_each() {
        let all = ["a", "b", "b", "b", "b", "c", "c"];
        for size in 1..=all.len() {
            let mut position = PointPosition::default();
            let mut shown = Vec::new();
            loop {
                let start = all
                    .iter()
                    .position(|time| position.from.as_deref().is_none_or(|from| *time >= from))
                    .unwrap();
                let mut page: Vec<_> = rows(&all[start..])
                    .into_iter()
                    .skip(position.skip)
                    .take(size + 1)
                    .collect();
                let limit = PageLimit {
                    rows: size,
                    bytes: usize::MAX,
                };
                let more = fitting(&mut page, limit);
                let next = position.after(&page);
                shown.extend(page);
                if !more {
                    break;
                }
                position = next.unwrap();
            }
            assert_eq!(shown, rows(&all), "pages of {size}");
        }
    }
}
