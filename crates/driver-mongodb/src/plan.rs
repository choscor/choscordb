use crate::{error::NAME, value::shell_text};
use bson::{Bson, Document, doc};
use choscordb_driver_api::{Result, Row, Value};
use choscordb_nosql::error::{invalid, unreadable};

pub(crate) const NOT_A_QUERY: &str = "Only a statement on a collection has a query plan.";
const ALREADY: &str = "The statement already asks for its plan. Run it to see the plan.";
const HIDDEN: &[&str] = &[
    "indexName",
    "indexVersion",
    "inputStage",
    "inputStages",
    "isCached",
    "isMultiKey",
    "isPartial",
    "isSparse",
    "isUnique",
    "memLimit",
    "multiKeyPaths",
    "nss",
    "planNodeId",
    "shards",
    "stage",
    "type",
];

pub(crate) fn request(command: Document) -> Result<Document> {
    if command.contains_key("explain") {
        return Err(invalid(ALREADY));
    }
    Ok(doc! { "explain": command, "verbosity": "queryPlanner" })
}

fn words(name: &str) -> String {
    let mut words = String::new();
    for (index, letter) in name.chars().enumerate() {
        match letter {
            letter if index == 0 => words.extend(letter.to_uppercase()),
            letter if letter.is_uppercase() => {
                words.push(' ');
                words.extend(letter.to_lowercase());
            }
            letter => words.push(letter),
        }
    }
    words
}

fn row(depth: i64, operation: &str, target: &str, detail: String) -> Row {
    vec![
        Value::Integer(depth),
        Value::Text(operation.to_owned()),
        Value::Text(target.to_owned()),
        Value::Null,
        Value::Null,
        if detail.is_empty() {
            Value::Null
        } else {
            Value::Text(detail)
        },
    ]
}

fn target(stage: &Document, namespace: &str) -> String {
    let index = stage.get_str("indexName").ok();
    let collection = stage
        .get_str("nss")
        .ok()
        .or_else(|| index.map(|_| namespace))
        .and_then(|name| name.split_once('.'))
        .map(|(_, collection)| collection);
    match (collection, index) {
        (Some(collection), Some(index)) => format!("{collection} ({index})"),
        (Some(name), None) | (None, Some(name)) => name.to_owned(),
        (None, None) => String::new(),
    }
}

fn stage_rows(stage: &Document, namespace: &str, depth: i64, rows: &mut Vec<Row>) -> Option<()> {
    let detail: Vec<_> = stage
        .iter()
        .filter(|(name, _)| !HIDDEN.contains(&name.as_str()))
        .map(|(name, value)| match value {
            Bson::String(text) => format!("{}: {text}", words(name)),
            value => format!("{}: {}", words(name), shell_text(value)),
        })
        .collect();
    rows.push(row(
        depth,
        stage.get_str("stage").unwrap_or("Plan"),
        &target(stage, namespace),
        detail.join(" · "),
    ));
    let one = stage.get_document("inputStage").into_iter();
    let many = stage.get_array("inputStages").into_iter().flatten();
    for input in one.chain(many.filter_map(Bson::as_document)) {
        stage_rows(input, namespace, depth + 1, rows)?;
    }
    let shards = stage.get_array("shards").into_iter().flatten();
    for shard in shards.filter_map(Bson::as_document) {
        let name = shard.get_str("shardName").unwrap_or_default();
        rows.push(row(depth + 1, "SHARD", name, String::new()));
        winner_rows(shard, depth + 2, rows)?;
    }
    Some(())
}

fn winner_rows(planner: &Document, depth: i64, rows: &mut Vec<Row>) -> Option<()> {
    let winner = planner.get_document("winningPlan").ok()?;
    let stage = winner.get_document("queryPlan").unwrap_or(winner);
    let namespace = planner.get_str("namespace").unwrap_or_default();
    stage_rows(stage, namespace, depth, rows)
}

fn planned(reply: &Document, depth: i64, rows: &mut Vec<Row>) -> Option<()> {
    winner_rows(reply.get_document("queryPlanner").ok()?, depth, rows)
}

fn pipeline(stages: &[Bson], rows: &mut Vec<Row>) -> Option<()> {
    for (depth, stage) in (0..).zip(stages.iter().rev()) {
        let (name, body) = stage.as_document()?.iter().next()?;
        match body {
            Bson::Document(cursor) if name == "$cursor" => planned(cursor, depth, rows)?,
            body => rows.push(row(depth, name, "", shell_text(body))),
        }
    }
    Some(())
}

fn shards(reply: &Document, rows: &mut Vec<Row>) -> Option<()> {
    for (name, shard) in reply.get_document("shards").ok()? {
        rows.push(row(0, "SHARD", name, String::new()));
        planned(shard.as_document()?, 1, rows)?;
    }
    Some(())
}

pub(crate) fn rows(reply: &Document) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    let read = match reply.get_array("stages") {
        Ok(stages) => pipeline(stages, &mut rows),
        Err(_) if reply.contains_key("shards") => shards(reply, &mut rows),
        Err(_) => planned(reply, 0, &mut rows),
    };
    read.map(|()| rows).ok_or_else(|| unreadable(NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(reply: &Document) -> Vec<String> {
        let cell = |value: &Value| match value {
            Value::Integer(number) => number.to_string(),
            Value::Text(text) => text.clone(),
            _ => String::new(),
        };
        rows(reply)
            .unwrap()
            .iter()
            .map(|row| [0, 1, 2, 5].map(|index| cell(&row[index])).join("|"))
            .collect()
    }

    #[test]
    fn each_stage_shows_its_collection_its_index_and_its_conditions() {
        let scan = doc! {
            "stage": "IXSCAN", "nss": "shop.users", "indexName": "email_1",
            "keyPattern": { "email": 1 }, "isUnique": true, "direction": "forward",
        };
        let winner = doc! {
            "isCached": false, "stage": "SORT", "sortPattern": { "name": 1 }, "memLimit": 1,
            "inputStage": { "stage": "FETCH", "nss": "shop.users", "inputStage": scan },
        };
        let expected = [
            "0|SORT||Sort pattern: { name: 1 }",
            "1|FETCH|users|",
            "2|IXSCAN|users (email_1)|Key pattern: { email: 1 } · Direction: forward",
        ];
        let classic =
            doc! { "queryPlanner": { "namespace": "shop.users", "winningPlan": &winner } };
        assert_eq!(shown(&classic), expected);
        let compiled = doc! { "queryPlanner": { "winningPlan": { "queryPlan": winner } } };
        assert_eq!(shown(&compiled), expected);
    }

    #[test]
    fn a_pipeline_reads_from_its_last_stage_to_the_collection() {
        let cursor = doc! { "queryPlanner": {
            "namespace": "shop.users",
            "winningPlan": { "stage": "EXPRESS_IXSCAN", "indexName": "email_1" },
        } };
        let reply = doc! { "stages": [
            { "$cursor": cursor },
            { "$group": { "_id": "$city" } },
        ] };
        assert_eq!(
            shown(&reply),
            [
                "0|$group||{ _id: \"$city\" }",
                "1|EXPRESS_IXSCAN|users (email_1)|",
            ]
        );
    }

    #[test]
    fn each_shard_has_its_own_plan() {
        let part = doc! { "queryPlanner": { "winningPlan": { "stage": "COLLSCAN" } } };
        let reply = doc! { "shards": { "s1": &part, "s2": part } };
        assert_eq!(
            shown(&reply),
            ["0|SHARD|s1|", "1|COLLSCAN||", "0|SHARD|s2|", "1|COLLSCAN||"]
        );
        let merged = doc! { "queryPlanner": { "winningPlan": {
            "stage": "SHARD_MERGE",
            "shards": [{ "shardName": "s1", "winningPlan": { "stage": "COLLSCAN" } }],
        } } };
        assert_eq!(
            shown(&merged),
            ["0|SHARD_MERGE||", "1|SHARD|s1|", "2|COLLSCAN||"]
        );
    }

    #[test]
    fn a_reply_without_a_plan_and_a_second_explain_are_refused() {
        assert!(rows(&doc! { "ok": 1 }).is_err());
        assert!(request(doc! { "explain": { "find": "a" } }).is_err());
    }
}
