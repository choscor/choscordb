use crate::{
    catalog::{qualified, selected},
    connect::Generation,
    store::InfluxStore,
};
use async_trait::async_trait;
use choscordb_driver_api::{DriverError, Result};
use choscordb_nosql::{
    DatasetRef, PartName, Records, SeriesColumn, SeriesRole, Stored, StoredPart, TimeSeriesStore,
    Transfer, damaged, error::invalid,
};
use choscordb_sql_language::influx_name;
use serde::Deserialize;
use serde_json::value::RawValue;

const MEASUREMENT: &str = "measurement";
const POINTS: usize = 5000;
const REQUEST_BYTES: usize = 4 * 1024 * 1024;
const MOST_POINTS: usize = 5_000_000;

#[derive(Deserialize)]
struct Found<'a> {
    #[serde(borrow, default)]
    results: Vec<Answer<'a>>,
}

#[derive(Deserialize)]
struct Answer<'a> {
    #[serde(borrow, default)]
    series: Vec<Points<'a>>,
}

#[derive(Deserialize)]
struct Points<'a> {
    #[serde(borrow, default)]
    values: Vec<Vec<&'a RawValue>>,
}

struct Page {
    lines: Vec<String>,
    next: Option<String>,
}

fn field(cell: &RawValue, kind: &str) -> Option<String> {
    let text = cell.get();
    match kind {
        "string" => {
            let text: String = serde_json::from_str(text).ok()?;
            let text = text.replace('\\', "\\\\").replace('"', "\\\"");
            Some(format!("\"{text}\""))
        }
        "integer" => Some(format!("{text}i")),
        "unsigned" => Some(format!("{text}u")),
        "float" | "boolean" => Some(text.to_owned()),
        _ => None,
    }
}

fn named(name: &str, special: &[char]) -> Option<String> {
    let mut written = String::with_capacity(name.len());
    let mut letters = name.chars().peekable();
    while let Some(letter) = letters.next() {
        let next = letters.peek();
        if letter == '\\' && next.is_none_or(|next| *next == '\\' || special.contains(next)) {
            return None;
        }
        if letter == '\n' || letter == '\r' {
            return None;
        }
        if special.contains(&letter) {
            written.push('\\');
        }
        written.push(letter);
    }
    Some(written)
}

fn line(measurement: &str, columns: &[SeriesColumn], row: &[&RawValue]) -> Option<Option<String>> {
    const IN_KEY: [char; 3] = [',', '=', ' '];
    const IN_NAME: [char; 2] = [',', ' '];
    let (time, cells) = row.split_first()?;
    let mut tags = String::new();
    let mut fields: Vec<String> = Vec::new();
    let shown = columns
        .iter()
        .filter(|column| column.role != SeriesRole::Time);
    for (column, cell) in shown.zip(cells) {
        if cell.get() == "null" {
            continue;
        }
        let name = named(&column.name, &IN_KEY)?;
        if column.role == SeriesRole::Tag {
            let value: String = serde_json::from_str(cell.get()).ok()?;
            if !value.is_empty() {
                tags.push_str(&format!(",{name}={}", named(&value, &IN_KEY)?));
            }
        } else {
            fields.push(format!("{name}={}", field(cell, &column.database_type)?));
        }
    }
    if fields.is_empty() {
        return Some(None);
    }
    let measurement = named(measurement, &IN_NAME)?;
    Some(Some(format!(
        "{measurement}{tags} {} {}",
        fields.join(","),
        time.get()
    )))
}

fn whole_times<'a, 'b>(
    rows: &'a [Vec<&'b RawValue>],
    limit: usize,
) -> Option<(&'a [Vec<&'b RawValue>], Option<String>)> {
    if rows.len() < limit {
        return Some((rows, None));
    }
    let time = |row: &Vec<&RawValue>| row.first().map(|time| time.get().to_owned());
    let last = rows.last().and_then(time)?;
    let end = rows
        .iter()
        .position(|row| time(row).as_ref() == Some(&last))
        .filter(|end| *end > 0)?;
    Some((rows.get(..end)?, Some(last)))
}

impl InfluxStore {
    async fn page(
        &mut self,
        measurement: &DatasetRef,
        columns: &[SeriesColumn],
        from: Option<&str>,
    ) -> Result<Page> {
        let mut limit = POINTS;
        loop {
            let after = from.map_or(String::new(), |from| format!(" WHERE time >= {from}"));
            let statement = format!(
                "SELECT {} FROM {}{after} ORDER BY time LIMIT {limit}",
                selected(columns),
                qualified(measurement)
            );
            let reply = self.exact(&measurement.namespace, &statement).await?;
            let found: Found = serde_json::from_slice(&reply.body)
                .map_err(|_| self.server.endpoint.unreadable())?;
            let rows: Vec<_> = found
                .results
                .into_iter()
                .flat_map(|answer| answer.series)
                .flat_map(|series| series.values)
                .collect();
            let Some((rows, next)) = whole_times(&rows, limit) else {
                limit *= 2;
                if limit > MOST_POINTS {
                    return Err(invalid(format!(
                        "{} has too many points at the same time.",
                        measurement.name
                    )));
                }
                continue;
            };
            let mut lines = Vec::with_capacity(rows.len());
            for row in rows {
                let line = line(&measurement.name, columns, row);
                lines.extend(line.ok_or_else(|| cannot_write(&measurement.name))?);
            }
            return Ok(Page { lines, next });
        }
    }

    async fn other_policies(&mut self, database: &str) -> Result<Vec<String>> {
        if self.generation == Generation::Sql {
            return Ok(Vec::new());
        }
        let statement = format!("SHOW RETENTION POLICIES ON {}", influx_name(database));
        let mut others = Vec::new();
        for series in self
            .query(database, &statement)
            .await?
            .into_iter()
            .flat_map(|answer| answer.series)
        {
            let place = |name: &str| series.columns.iter().position(|column| column == name);
            let (Some(name), Some(default)) = (place("name"), place("default")) else {
                return Err(self.server.endpoint.unreadable());
            };
            others.extend(
                series
                    .values
                    .iter()
                    .filter(|row| row.get(default) != Some(&serde_json::Value::Bool(true)))
                    .filter_map(|row| row.get(name)?.as_str().map(str::to_owned)),
            );
        }
        let mut used = Vec::new();
        for policy in others {
            let statement = format!(
                "SELECT * FROM {}.{}./.*/ LIMIT 1",
                influx_name(database),
                influx_name(&policy)
            );
            let found = self.query(database, &statement).await?;
            if found.iter().any(|answer| !answer.series.is_empty()) {
                used.push(policy);
            }
        }
        Ok(used)
    }

    async fn mixed_field(&mut self, measurement: &DatasetRef) -> Result<Option<String>> {
        let statement = format!(
            "SHOW FIELD KEYS ON {} FROM {}",
            influx_name(&measurement.namespace),
            influx_name(&measurement.name)
        );
        let mut seen = std::collections::HashMap::new();
        for row in self
            .query(&measurement.namespace, &statement)
            .await?
            .into_iter()
            .flat_map(|answer| answer.series)
            .flat_map(|series| series.values)
        {
            let mut row = row.into_iter();
            if let Some((name, kind)) = row.next().zip(row.next()) {
                let name = name.as_str().unwrap_or_default().to_owned();
                let before = seen.insert(name.clone(), kind.clone());
                if before.is_some_and(|before| before != kind) {
                    return Ok(Some(name));
                }
            }
        }
        Ok(None)
    }

    async fn every_measurement(&mut self, database: &str) -> Result<Vec<DatasetRef>> {
        let statement = format!("SHOW MEASUREMENTS ON {}", influx_name(database));
        let names = self.names(database, &statement).await?;
        Ok(names
            .into_iter()
            .map(|name| DatasetRef::new(database, name))
            .collect())
    }
}

fn cannot_write(measurement: &str) -> DriverError {
    invalid(format!(
        "A point of {measurement} has a name or a tag that InfluxDB cannot write again without a change. A backslash before a space, a comma or an equal sign is an example."
    ))
}

#[async_trait]
impl Transfer for InfluxStore {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let database = match chosen.and_then(<[DatasetRef]>::first) {
            Some(first) => first.namespace.clone(),
            None => self.current()?,
        };
        let measurements = match chosen {
            Some(chosen) => chosen.to_vec(),
            None => self.every_measurement(&database).await?,
        };
        let mut stored = Stored {
            left_out: self
                .other_policies(&database)
                .await?
                .into_iter()
                .map(|policy| format!("the points of the retention policy {policy}"))
                .collect(),
            scope: database,
            ..Default::default()
        };
        for measurement in measurements {
            if let Some(field) = self.mixed_field(&measurement).await? {
                stored.left_out.push(format!(
                    "{} (its field {field} has values of more than one type)",
                    measurement.name
                ));
                continue;
            }
            stored.parts.push(
                StoredPart::new(MEASUREMENT, &measurement.name, String::new())
                    .with_records(measurement),
            );
        }
        Ok(stored)
    }

    async fn taken(&mut self, part: &PartName) -> Result<bool> {
        let database = self.current()?;
        let known = self.every_measurement(&database).await?;
        Ok(known
            .iter()
            .any(|measurement| measurement.name == part.name))
    }

    async fn create(&mut self, _part: &PartName, _definition: &str) -> Result<()> {
        self.current().map(drop)
    }

    async fn records(
        &mut self,
        measurement: &DatasetRef,
        after: Option<String>,
    ) -> Result<Records> {
        let columns = match (&after, self.reading.take()) {
            (Some(_), Some(columns)) => columns,
            _ => self.series_columns(measurement).await?,
        };
        let page = self.page(measurement, &columns, after.as_deref()).await?;
        self.reading = Some(columns);
        Ok(Records {
            part: PartName {
                kind: MEASUREMENT.into(),
                name: measurement.name.clone(),
            },
            count: page.lines.len() as u64,
            content: serde_json::to_string(&page.lines)
                .map_err(|_| self.server.endpoint.unreadable())?,
            next: page.next,
        })
    }

    async fn add(&mut self, _part: &PartName, content: &str) -> Result<()> {
        let lines: Vec<String> = serde_json::from_str(content).map_err(|_| damaged())?;
        let mut waiting = String::new();
        for line in lines {
            waiting.push_str(&line);
            waiting.push('\n');
            if waiting.len() >= REQUEST_BYTES {
                self.insert(&std::mem::take(&mut waiting)).await?;
            }
        }
        if waiting.is_empty() {
            Ok(())
        } else {
            self.insert(&waiting).await
        }
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        let measurement = DatasetRef::new(self.current()?, &part.name);
        if !self.taken(part).await? {
            return Ok(Some(0));
        }
        let columns = self.series_columns(&measurement).await?;
        let mut count = 0;
        let mut after: Option<String> = None;
        loop {
            let page = self.page(&measurement, &columns, after.as_deref()).await?;
            count += page.lines.len() as u64;
            after = page.next;
            if after.is_none() {
                return Ok(Some(count));
            }
        }
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        if !self.taken(part).await? {
            return Ok(());
        }
        let database = self.current()?;
        self.drop_measurement(&database, &part.name).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, kind: &str, role: SeriesRole) -> SeriesColumn {
        SeriesColumn {
            name: name.into(),
            database_type: kind.into(),
            role,
        }
    }

    fn columns() -> Vec<SeriesColumn> {
        vec![
            column("time", "timestamp", SeriesRole::Time),
            column("city", "tag", SeriesRole::Tag),
            column("big", "integer", SeriesRole::Field),
            column("size", "unsigned", SeriesRole::Field),
            column("heat", "float", SeriesRole::Field),
            column("note", "string", SeriesRole::Field),
            column("on", "boolean", SeriesRole::Field),
        ]
    }

    #[test]
    fn a_point_keeps_the_type_and_each_digit_of_its_fields() {
        for (row, wanted) in [
            (
                r#"[1700000000123456789,"Đà Nẵng, a=b",9223372036854775807,18446744073709551615,0.30000000000000004,"a \"b\" \\",true]"#,
                "my\\ m,city=Đà\\ Nẵng\\,\\ a\\=b big=9223372036854775807i,size=18446744073709551615u,heat=0.30000000000000004,note=\"a \\\"b\\\" \\\\\",on=true 1700000000123456789",
            ),
            (r#"[-5,"",null,null,2,null,null]"#, "my\\ m heat=2 -5"),
        ] {
            let row: Vec<&RawValue> = serde_json::from_str(row).unwrap();
            assert_eq!(
                line("my m", &columns(), &row).unwrap().as_deref(),
                Some(wanted)
            );
        }
        let read = |row: &str| {
            let row: Vec<&RawValue> = serde_json::from_str(row).unwrap();
            line("a=b", &columns(), &row)
        };
        assert_eq!(read(r#"[5,"x",null,null,null,null,null]"#), Some(None));
        assert_eq!(
            read(r#"[5,null,1,null,null,null,null]"#),
            Some(Some("a=b big=1i 5".into()))
        );
        for tag in ["C:\\\\", "a\\\\ b", "a\\nb"] {
            assert_eq!(read(&format!(r#"[5,"{tag}",1,null,null,null,null]"#)), None);
        }
    }

    #[test]
    fn a_page_never_splits_the_points_of_one_time() {
        let rows =
            |text: &'static str| -> Vec<Vec<&RawValue>> { serde_json::from_str(text).unwrap() };
        let kept = |rows: &[Vec<&RawValue>], limit| {
            whole_times(rows, limit).map(|(rows, next)| (rows.len(), next))
        };
        let points = rows("[[1],[2],[2]]");
        assert_eq!(kept(&points, 4), Some((3, None)));
        assert_eq!(kept(&points, 3), Some((1, Some("2".into()))));
        assert_eq!(kept(&rows("[[2],[2]]"), 2), None);
        assert_eq!(kept(&[], 2), Some((0, None)));
    }
}
