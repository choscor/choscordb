use crate::{
    BUDGET, COPY, Check, SOURCE,
    catalog::{ColumnType, catalog},
    changed, compare_with, query, read, shown, text_exports,
};
use choscordb_driver_api::{
    Connection, EditBatch, EditTarget, GridEditColumn, GridEditRequest, GridEditRow, NosqlEngine,
    ObjectDataTime, ObjectId, Row, Value,
};
use choscordb_sql_language::{nosql_editability, parse_nosql_value, plan_nosql_edits};

const DATABASE: &str = "choscordb_value_types";

fn collection(name: &str) -> String {
    format!("db.getSiblingDB('{DATABASE}').{name}")
}

async fn same(connection: &mut dyn Connection, path: &str, count: usize) -> Check {
    let text = format!(
        "{}.aggregate([
            {{ $lookup: {{ from: '{COPY}', localField: '_id', foreignField: '_id', as: 'copy' }} }},
            {{ $set: {{ copy: {{ $first: '$copy' }} }} }},
            {{ $match: {{ $expr: {{ $and: [
                {{ $eq: ['$v', '$copy.v'] }},
                {{ $eq: [{{ $type: '$v' }}, {{ $type: '$copy.v' }}] }}
            ] }} }} }}
        ])",
        collection(SOURCE)
    );
    let (_, rows) = query(connection, &text).await?;
    if rows.len() == count {
        return Ok(());
    }
    let kept: Vec<_> = rows.iter().map(|row| shown(&row[0]).1).collect();
    Err(format!("{path} kept only the values {kept:?} of {count}"))
}

fn request(target: &EditTarget, rows: Vec<GridEditRow>) -> GridEditRequest<NosqlEngine> {
    GridEditRequest {
        driver: NosqlEngine::MongoDb,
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

async fn apply(
    connection: &mut dyn Connection,
    target: &EditTarget,
    step: &str,
    rows: Vec<GridEditRow>,
) -> Check {
    let plan =
        plan_nosql_edits(&request(target, rows)).map_err(|error| format!("{step}: {error}"))?;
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

async fn target(connection: &mut dyn Connection, name: &str) -> Check<EditTarget> {
    let id = ObjectId(format!("mongodb:table:{DATABASE}:{name}"));
    connection
        .inspect_edit_target(&id)
        .await
        .map_err(|error| error.message)
}

async fn edits(connection: &mut dyn Connection, column: &ColumnType, rows: &[Row]) -> Check {
    let source = target(connection, SOURCE).await?;
    if column.not_editable.is_some() {
        let policy = nosql_editability(&request(&source, Vec::new()));
        let refused = policy.editable.get(1) == Some(&false)
            || rows.iter().all(|row| {
                let touched = changed(row.clone(), Some(row.clone()), vec![false, true], false);
                plan_nosql_edits(&request(&source, vec![touched])).is_err()
            });
        return refused
            .then_some(())
            .ok_or_else(|| "the grid offers an edit that cannot keep the value".into());
    }
    let copy = EditTarget {
        qualified_name: source.qualified_name.replace(SOURCE, COPY),
        ..source
    };
    let insert = |row: Row| changed(row, None, vec![true, true], false);
    let duplicated = rows.iter().cloned().map(insert).collect();
    apply(connection, &copy, "duplicate a row", duplicated).await?;
    same(connection, "duplicating a row", rows.len()).await?;

    let nulled = |row: &Row| vec![row[0].clone(), Value::Null];
    let to_null = rows
        .iter()
        .map(|row| changed(nulled(row), Some(row.clone()), vec![false, true], false))
        .collect();
    apply(connection, &copy, "set a value to null", to_null).await?;
    let from_null = rows
        .iter()
        .map(|row| changed(row.clone(), Some(nulled(row)), vec![false, true], false))
        .collect();
    apply(connection, &copy, "change null to a value", from_null).await?;
    same(connection, "updating a row", rows.len()).await?;
    let deleted = rows
        .iter()
        .map(|row| changed(row.clone(), Some(row.clone()), vec![false, false], true))
        .collect();
    apply(connection, &copy, "delete a row", deleted).await?;

    if rows.iter().any(|row| matches!(row[1], Value::Binary(_))) {
        return Ok(());
    }
    let typed = rows
        .iter()
        .map(|row| {
            let kind = &copy.columns[1].database_type;
            let value = match &row[1] {
                Value::Null => Value::Null,
                value => parse_nosql_value(NosqlEngine::MongoDb, kind, &shown(value).1)?,
            };
            Ok(insert(vec![row[0].clone(), value]))
        })
        .collect::<Check<Vec<_>>>()?;
    apply(connection, &copy, "type the shown text", typed).await?;
    same(connection, "typing the shown text", rows.len()).await
}

async fn check(connection: &mut dyn Connection, column: &ColumnType) -> Check {
    for name in [SOURCE, COPY] {
        query(connection, &format!("{}.drop()", collection(name))).await?;
    }
    for (id, sample) in (1..).zip(&column.values) {
        let insert = format!(
            "{}.insertOne({{ _id: {id}, v: {} }})",
            collection(SOURCE),
            sample.0
        );
        query(connection, &insert).await?;
    }
    let expected: Vec<_> = column
        .values
        .iter()
        .map(|sample| (sample.1.clone(), sample.2.clone()))
        .collect();
    let find = format!("{}.find().sort({{ _id: 1 }})", collection(SOURCE));
    let (columns, rows) = query(connection, &find).await?;
    let id = ObjectId(format!("mongodb:table:{DATABASE}:{SOURCE}"));
    let cursor = connection
        .open_object(&id, &ObjectDataTime::Current, BUDGET)
        .await
        .map_err(|error| error.message)?;
    let (browsed, browsed_rows) = read(cursor).await?;
    for header in [&columns, &browsed] {
        let shown = header.get(1).map(|column| column.database_type.as_str());
        if shown != Some(column.header.as_str()) {
            return Err(format!(
                "the header shows {shown:?} instead of {:?}",
                column.header
            ));
        }
    }
    compare_with("the query result", &expected, &rows)?;
    compare_with("the collection view", &expected, &browsed_rows)?;
    text_exports(&columns, &rows)?;
    edits(connection, column, &rows).await
}

pub async fn show_every_type(mut connection: Box<dyn Connection>) {
    let mut problems = Vec::new();
    for column in &catalog("mongodb").types {
        if let Err(problem) = check(&mut *connection, column).await {
            problems.push(format!("{}: {problem}", column.declared));
        }
    }
    let drop = format!("db.getSiblingDB('{DATABASE}').dropDatabase()");
    query(&mut *connection, &drop).await.unwrap();
    connection.close().await.unwrap();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
