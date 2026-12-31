use crate::{reply::value, store::InfluxStore};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, Result, Row};
use choscordb_nosql::{
    Dataset, DatasetGroup, DatasetRef, PointRange, SeriesColumn, SeriesRole, TIME, TimeSeriesStore,
    error::stale,
};
use choscordb_sql_language::{influx_name, influx_text};

pub(crate) fn qualified(measurement: &DatasetRef) -> String {
    format!(
        "{}..{}",
        influx_name(&measurement.namespace),
        influx_name(&measurement.name)
    )
}

fn escaped(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if matches!(character, ',' | '=' | ' ') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn sample(kind: &str) -> &'static str {
    match kind {
        "integer" => "1i",
        "unsigned" => "1u",
        "string" => "\"text\"",
        "boolean" => "true",
        _ => "1.5",
    }
}

fn line(measurement: &DatasetRef, columns: &[SeriesColumn]) -> String {
    let named = |role: SeriesRole| columns.iter().filter(move |column| column.role == role);
    let tags: String = named(SeriesRole::Tag)
        .map(|tag| format!(",{}=value", escaped(&tag.name)))
        .collect();
    let fields: Vec<_> = named(SeriesRole::Field)
        .map(|field| format!("{}={}", escaped(&field.name), sample(&field.database_type)))
        .collect();
    format!(
        "INSERT {}{tags} {}",
        escaped(&measurement.name),
        fields.join(",")
    )
}

pub(crate) fn selected(columns: &[SeriesColumn]) -> String {
    let names: Vec<_> = columns
        .iter()
        .filter_map(|column| {
            let kind = match column.role {
                SeriesRole::Time => return None,
                SeriesRole::Tag => "tag",
                SeriesRole::Field => "field",
            };
            Some(format!("{}::{kind}", influx_name(&column.name)))
        })
        .collect();
    names.join(", ")
}

impl InfluxStore {
    async fn keys(
        &mut self,
        measurement: &DatasetRef,
        kind: &str,
    ) -> Result<Vec<(String, String)>> {
        let statement = format!(
            "SHOW {kind} KEYS ON {} FROM {}",
            influx_name(&measurement.namespace),
            influx_name(&measurement.name)
        );
        let mut found: Vec<(String, String)> = Vec::new();
        for series in self
            .query(&measurement.namespace, &statement)
            .await?
            .into_iter()
            .flat_map(|statement| statement.series)
        {
            for row in series.values {
                let mut texts = row.into_iter().map(|cell| match cell {
                    serde_json::Value::String(text) => text,
                    other => other.to_string(),
                });
                let name = texts.next().unwrap_or_default();
                if !found.iter().any(|(known, _)| *known == name) {
                    found.push((name, texts.next().unwrap_or_default()));
                }
            }
        }
        Ok(found)
    }
}

#[async_trait]
impl TimeSeriesStore for InfluxStore {
    const GROUPS: &'static [DatasetGroup] = &[DatasetGroup {
        tag: "measurement",
        label: "Measurements",
        view: false,
    }];

    async fn measurements(
        &mut self,
        database: &str,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let statement = format!(
            "SHOW MEASUREMENTS ON {} LIMIT {} OFFSET {}",
            influx_name(database),
            window.probe(),
            window.skip()
        );
        let names = self.names(database, &statement).await?;
        Ok(window.split(
            names
                .into_iter()
                .map(|name| Dataset {
                    name,
                    properties: Vec::new(),
                })
                .collect(),
        ))
    }

    async fn series_columns(&mut self, measurement: &DatasetRef) -> Result<Vec<SeriesColumn>> {
        let fields = self.keys(measurement, "FIELD").await?;
        if fields.is_empty() {
            return Err(stale(&measurement.name));
        }
        let tags = self.keys(measurement, "TAG").await?;
        let mut columns = vec![SeriesColumn {
            name: TIME.into(),
            database_type: "timestamp".into(),
            role: SeriesRole::Time,
        }];
        columns.extend(tags.into_iter().map(|(name, _)| SeriesColumn {
            name,
            database_type: "tag".into(),
            role: SeriesRole::Tag,
        }));
        columns.extend(
            fields
                .into_iter()
                .map(|(name, database_type)| SeriesColumn {
                    name,
                    database_type,
                    role: SeriesRole::Field,
                }),
        );
        Ok(columns)
    }

    async fn definition(&mut self, measurement: &DatasetRef) -> Result<String> {
        let columns = self.series_columns(measurement).await?;
        Ok(line(measurement, &columns))
    }

    async fn points(
        &mut self,
        measurement: &DatasetRef,
        columns: &[SeriesColumn],
        range: PointRange<'_>,
    ) -> Result<Vec<Row>> {
        let from = range.from.map_or(String::new(), |from| {
            format!(" WHERE time >= {}", influx_text(from))
        });
        let statement = format!(
            "SELECT {} FROM {}{from} ORDER BY time LIMIT {} OFFSET {}",
            selected(columns),
            qualified(measurement),
            range.count,
            range.skip
        );
        let found = self.query(&measurement.namespace, &statement).await?;
        Ok(found
            .into_iter()
            .flat_map(|statement| statement.series)
            .flat_map(|series| series.values)
            .map(|row| {
                row.into_iter()
                    .zip(columns)
                    .map(|(cell, column)| value(cell, &column.database_type))
                    .collect()
            })
            .collect())
    }
}
