use crate::{
    BUDGET, COPY, Check, SOURCE,
    catalog::{ColumnType, Store, catalog},
    changed, compare_with, query, read, shown, text_exports,
};
use choscordb_driver_api::{
    Column, Connection, EditBatch, EditTarget, GridEditColumn, GridEditRequest, GridEditRow,
    NosqlEngine, ObjectDataTime, ObjectId, Row, Value,
};
use choscordb_sql_language::{nosql_editability, parse_nosql_value, plan_nosql_edits};

struct Shape {
    names: Vec<Column>,
    key: usize,
    value: usize,
}

fn place(names: &[Column], name: &str) -> Check<usize> {
    names
        .iter()
        .position(|column| column.name == name)
        .ok_or_else(|| format!("the column {name} is not shown"))
}

impl Shape {
    fn of(store: &Store, names: Vec<Column>) -> Check<Self> {
        Ok(Self {
            key: place(&names, &store.key)?,
            value: place(&names, &store.value)?,
            names,
        })
    }

    fn pairs(&self, rows: &[Row]) -> Vec<Row> {
        rows.iter()
            .map(|row| {
                let key = shown(&row[self.key]).1;
                let id = key.rsplit(':').next().unwrap_or_default();
                vec![Value::Text(id.into()), row[self.value].clone()]
            })
            .collect()
    }

    fn columns(&self) -> Vec<Column> {
        vec![self.names[self.key].clone(), self.names[self.value].clone()]
    }

    fn touched(&self, row: &Row, changed: Option<usize>) -> Vec<bool> {
        (0..row.len())
            .map(|index| match changed {
                Some(changed) => index == changed,
                None => index == self.value || index == self.key,
            })
            .collect()
    }

    fn with_value(&self, row: &Row, value: Value) -> Row {
        let mut row = row.clone();
        row[self.value] = value;
        row
    }
}

fn sorted(mut pairs: Vec<Row>) -> Vec<(String, (&'static str, String))> {
    pairs.sort_by_key(|row| shown(&row[0]).1);
    pairs
        .iter()
        .map(|row| (shown(&row[0]).1, shown(&row[1])))
        .collect()
}

fn request(
    engine: NosqlEngine,
    target: &EditTarget,
    rows: Vec<GridEditRow>,
) -> GridEditRequest<NosqlEngine> {
    GridEditRequest {
        driver: engine,
        qualified_name: target.qualified_name.clone(),
        parameter_style: target.parameter_style.clone(),
        reason: target.reason.clone(),
        object_read_only: !target.reason.is_empty(),
        columns: target
            .columns
            .iter()
            .map(|column| GridEditColumn {
                name: column.name.clone(),
                result_name: column.name.clone(),
                database_type: column.database_type.clone(),
                key: column.key,
                generated: column.generated,
                enum_source_column: String::new(),
                enum_choices: Vec::new(),
            })
            .collect(),
        rows,
    }
}

fn as_the_grid_holds(cell: Value) -> Value {
    match cell {
        Value::Json(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text) => Value::Text(text),
        cell => cell,
    }
}

fn from_the_grid(mut row: GridEditRow) -> GridEditRow {
    for cells in [&mut row.current, &mut row.original] {
        *cells = std::mem::take(cells)
            .into_iter()
            .map(as_the_grid_holds)
            .collect();
    }
    row
}

async fn apply(
    engine: NosqlEngine,
    connection: &mut dyn Connection,
    target: &EditTarget,
    step: &str,
    rows: Vec<GridEditRow>,
) -> Check {
    let rows = rows.into_iter().map(from_the_grid).collect();
    let plan = plan_nosql_edits(&request(engine, target, rows))
        .map_err(|error| format!("{step}: {error}"))?;
    let statements = plan
        .statements
        .into_iter()
        .map(|planned| planned.statement)
        .collect();
    connection
        .apply_edit_batch(EditBatch { statements })
        .await
        .map(|_| ())
        .map_err(|error| format!("{step}: {}", error.message))
}

fn object(engine: NosqlEngine, store: &Store, table: &str) -> ObjectId {
    let id = store.table_id.replace("{table}", table);
    ObjectId(format!("{}:{id}", engine.traits().id))
}

async fn browse(
    engine: NosqlEngine,
    connection: &mut dyn Connection,
    store: &Store,
    table: &str,
) -> Check<(Shape, Vec<Row>)> {
    let cursor = connection
        .open_object(
            &object(engine, store, table),
            &ObjectDataTime::Current,
            BUDGET,
        )
        .await
        .map_err(|error| error.message)?;
    let (columns, rows) = read(cursor).await?;
    Ok((Shape::of(store, columns)?, rows))
}

async fn same(
    engine: NosqlEngine,
    connection: &mut dyn Connection,
    store: &Store,
    path: &str,
    expected: &[Row],
) -> Check {
    if let Some(same) = &store.same {
        let (_, rows) = query(connection, same).await?;
        if rows.len() != expected.len() {
            let kept: Vec<_> = rows.iter().map(|row| shown(&row[0]).1).collect();
            let count = expected.len();
            return Err(format!("{path} kept only the values {kept:?} of {count}"));
        }
    }
    let (shape, rows) = browse(engine, connection, store, COPY).await?;
    let (kept, wanted) = (sorted(shape.pairs(&rows)), sorted(expected.to_vec()));
    (kept == wanted)
        .then_some(())
        .ok_or_else(|| format!("{path} kept {kept:?} instead of {wanted:?}"))
}

async fn edits(
    engine: NosqlEngine,
    connection: &mut dyn Connection,
    store: &Store,
    column: &ColumnType,
    (shape, rows): (Shape, Vec<Row>),
) -> Check {
    let source = connection
        .inspect_edit_target(&object(engine, store, SOURCE))
        .await
        .map_err(|error| error.message)?;
    let value = Some(shape.value);
    if column.not_editable.is_some() {
        let policy = nosql_editability(&request(engine, &source, Vec::new()));
        let refused = policy.editable.get(shape.value) != Some(&true)
            || rows.iter().all(|row| {
                let touched = shape.touched(row, value);
                let same = changed(row.clone(), Some(row.clone()), touched, false);
                plan_nosql_edits(&request(engine, &source, vec![same])).is_err()
            });
        return refused
            .then_some(())
            .ok_or_else(|| "the grid offers an edit that cannot keep the value".into());
    }
    let copy = EditTarget {
        qualified_name: source.qualified_name.replace(SOURCE, COPY),
        ..source
    };
    let rows: Vec<Row> = rows
        .into_iter()
        .map(|mut row| {
            if let Value::Text(key) = &mut row[shape.key] {
                *key = key.replace(SOURCE, COPY);
            }
            row
        })
        .collect();
    let expected = shape.pairs(&rows);
    let insert = |row: Row| {
        let touched = shape.touched(&row, None);
        changed(row, None, touched, false)
    };
    let duplicated = rows.iter().cloned().map(insert).collect();
    apply(engine, connection, &copy, "duplicate a row", duplicated).await?;
    same(engine, connection, store, "duplicating a row", &expected).await?;

    if column.no_null_suffix.is_none() {
        let update = |current: Row, original: Row| {
            let touched = shape.touched(&current, value);
            changed(current, Some(original), touched, false)
        };
        let nulled = |row: &Row| shape.with_value(row, Value::Null);
        let to_null = rows.iter().map(|row| update(nulled(row), row.clone()));
        let to_null = to_null.collect();
        apply(engine, connection, &copy, "set a value to null", to_null).await?;
        let from_null = rows.iter().map(|row| update(row.clone(), nulled(row)));
        let from_null = from_null.collect();
        apply(
            engine,
            connection,
            &copy,
            "change null to a value",
            from_null,
        )
        .await?;
        same(engine, connection, store, "updating a row", &expected).await?;
    }
    let deleted = rows
        .iter()
        .map(|row| {
            let untouched = vec![false; row.len()];
            changed(row.clone(), Some(row.clone()), untouched, true)
        })
        .collect();
    apply(engine, connection, &copy, "delete a row", deleted).await?;

    let is_binary = |row: &Row| matches!(row[shape.value], Value::Binary(_));
    if rows.iter().any(is_binary) {
        return Ok(());
    }
    let typed = rows
        .iter()
        .map(|row| {
            let kind = &copy.columns[shape.value].database_type;
            let value = match &row[shape.value] {
                Value::Null => Value::Null,
                value => parse_nosql_value(engine, kind, &shown(value).1)?,
            };
            Ok(insert(shape.with_value(row, value)))
        })
        .collect::<Check<Vec<_>>>()?;
    apply(engine, connection, &copy, "type the shown text", typed).await?;
    same(
        engine,
        connection,
        store,
        "typing the shown text",
        &expected,
    )
    .await
}

async fn check(
    engine: NosqlEngine,
    connection: &mut dyn Connection,
    store: &Store,
    column: &ColumnType,
) -> Check {
    for table in [SOURCE, COPY] {
        drop(query(connection, &store.drop.replace("{table}", table)).await);
        if let Some(create) = &store.create {
            let create = create
                .replace("{table}", table)
                .replace("{type}", &column.declared);
            query(connection, &create).await?;
        }
    }
    for (id, sample) in (1..).zip(&column.values) {
        let insert = store
            .insert
            .replace("{value}", &sample.0)
            .replace("{table}", SOURCE)
            .replace("{id}", &id.to_string());
        query(connection, &insert).await?;
    }
    let expected: Vec<_> = column
        .values
        .iter()
        .map(|sample| (sample.1.clone(), sample.2.clone()))
        .collect();
    let (shape, rows) = browse(engine, connection, store, SOURCE).await?;
    let mut answers = vec![("the table view", shape.columns(), shape.pairs(&rows))];
    if let Some(find) = &store.find {
        let (columns, rows) = query(connection, &find.replace("{table}", SOURCE)).await?;
        let shape = Shape::of(store, columns)?;
        answers.push(("the query result", shape.columns(), shape.pairs(&rows)));
    }
    for (path, columns, rows) in answers {
        let header = columns[1].database_type.as_str();
        let wanted = match &column.table_header {
            Some(table) if path == "the table view" => table,
            _ => &column.header,
        };
        if header != wanted {
            return Err(format!("{path}: the header is {header:?}, not {wanted:?}"));
        }
        compare_with(path, &expected, &rows)?;
        text_exports(&columns, &rows)?;
    }
    edits(engine, connection, store, column, (shape, rows)).await
}

pub async fn show_every_type(
    product: &str,
    engine: NosqlEngine,
    mut connection: Box<dyn Connection>,
) {
    let catalog = catalog(product);
    let store = catalog.store.expect("the catalog names its statements");
    for statement in &catalog.setup {
        query(&mut *connection, statement).await.unwrap();
    }
    let only = std::env::var("CHOSCORDB_TEST_COLUMN_TYPE").ok();
    let mut problems = Vec::new();
    for column in &catalog.types {
        if only.as_ref().is_some_and(|only| *only != column.declared) {
            continue;
        }
        if let Err(problem) = check(engine, &mut *connection, &store, column).await {
            problems.push(format!("{}: {problem}", column.declared));
        }
    }
    for table in [SOURCE, COPY] {
        drop(query(&mut *connection, &store.drop.replace("{table}", table)).await);
    }
    connection.close().await.unwrap();
    assert!(
        problems.is_empty(),
        "{} on {}: {}",
        product,
        engine.traits().label,
        problems.join("\n")
    );
}
