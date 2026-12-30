use crate::value::{bson, document};
use bson::{Bson, Document, doc, oid::ObjectId};
use choscordb_driver_api::Result;
use choscordb_nosql::error::{invalid, unsupported};
use choscordb_sql_language::{MongoCall, MongoCommand, MongoValue};

const CURSOR_OPTIONS: &[&str] = &[
    "allowDiskUse",
    "batchSize",
    "collation",
    "comment",
    "hint",
    "max",
    "maxTimeMS",
    "min",
    "skip",
    "sort",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Batches,
    Rows,
    Field(&'static str),
    Whole,
    List(&'static str),
    Changed,
    Count,
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub(crate) database: Option<String>,
    pub(crate) command: Document,
    pub(crate) answer: Answer,
}

impl Step {
    fn new(command: Document, answer: Answer) -> Self {
        Self {
            database: None,
            command,
            answer,
        }
    }
    fn admin(command: Document, answer: Answer) -> Self {
        Self {
            database: Some("admin".into()),
            command,
            answer,
        }
    }
}

struct Arguments<'a>(&'a MongoCall);

impl Arguments<'_> {
    fn value(&self, index: usize) -> Option<&MongoValue> {
        self.0.arguments.get(index).map(|argument| &argument.value)
    }
    fn bson(&self, index: usize) -> Result<Bson> {
        match self.value(index) {
            Some(value) => bson(value),
            None => Err(invalid(format!(
                "{}() needs {} values.",
                self.0.name,
                index + 1
            ))),
        }
    }
    fn document(&self, index: usize) -> Result<Document> {
        match self.value(index) {
            None | Some(MongoValue::Null) => Ok(Document::new()),
            Some(value) => document(value),
        }
    }
    fn text(&self, index: usize) -> Result<String> {
        match self.value(index) {
            Some(MongoValue::Text(text)) => Ok(text.clone()),
            _ => Err(invalid(format!(
                "Write a name in quotes in {}().",
                self.0.name
            ))),
        }
    }
    fn array(&self, index: usize) -> Result<Vec<Bson>> {
        match self.value(index) {
            Some(MongoValue::Array(values)) => values.iter().map(bson).collect(),
            Some(value @ MongoValue::Document(_)) => Ok(vec![bson(value)?]),
            None => Ok(Vec::new()),
            _ => Err(invalid(format!("Write a list in {}().", self.0.name))),
        }
    }
    fn at_most(&self, count: usize) -> Result<()> {
        if self.0.arguments.len() > count {
            return Err(invalid(format!(
                "{}() accepts up to {count} values.",
                self.0.name
            )));
        }
        Ok(())
    }
}

fn merged(mut command: Document, options: Document) -> Document {
    command.extend(options);
    command
}

fn operators(update: &Bson) -> bool {
    match update {
        Bson::Document(update) => {
            !update.is_empty() && update.keys().all(|name| name.starts_with('$'))
        }
        Bson::Array(stages) => !stages.is_empty(),
        _ => false,
    }
}

fn change(call: &Arguments<'_>, replaces: bool) -> Result<Bson> {
    let update = call.bson(1)?;
    let plain = matches!(&update, Bson::Document(update) if !update.keys().any(|name| name.starts_with('$')));
    if replaces && !plain {
        return Err(invalid(format!(
            "{}() needs a complete document without update operators.",
            call.0.name
        )));
    }
    if !replaces && !operators(&update) {
        return Err(invalid(format!(
            "{}() needs update operators, for example {{ $set: {{ name: \"value\" }} }}.",
            call.0.name
        )));
    }
    Ok(update)
}

fn update(collection: &str, call: &Arguments<'_>, multi: bool, replaces: bool) -> Result<Step> {
    call.at_most(3)?;
    let change = change(call, replaces)?;
    let entry = merged(
        doc! { "q": call.document(0)?, "u": change, "multi": multi },
        call.document(2)?,
    );
    Ok(Step::new(
        doc! { "update": collection, "updates": [entry] },
        Answer::Changed,
    ))
}

fn delete(collection: &str, call: &Arguments<'_>, limit: i32) -> Result<Step> {
    call.at_most(2)?;
    if call.value(0).is_none() {
        return Err(invalid(format!(
            "Write a filter in {}(). Write {{}} to match all documents.",
            call.0.name
        )));
    }
    let entry = merged(
        doc! { "q": call.document(0)?, "limit": limit },
        call.document(1)?,
    );
    Ok(Step::new(
        doc! { "delete": collection, "deletes": [entry] },
        Answer::Changed,
    ))
}

fn with_key(document: Document) -> Document {
    if document.contains_key("_id") {
        return document;
    }
    merged(doc! { "_id": ObjectId::new() }, document)
}

fn insert(collection: &str, documents: Vec<Bson>, options: Document) -> Result<Step> {
    let documents = documents
        .into_iter()
        .map(|value| match value {
            Bson::Document(document) => Ok(with_key(document)),
            _ => Err(invalid("Each inserted value must be a document.")),
        })
        .collect::<Result<Vec<_>>>()?;
    if documents.is_empty() {
        return Err(invalid("Write at least one document to insert."));
    }
    let command = merged(doc! { "insert": collection }, options);
    Ok(Step::new(
        merged(command, doc! { "documents": documents }),
        Answer::Changed,
    ))
}

fn find_and_modify(collection: &str, call: &Arguments<'_>) -> Result<Step> {
    let mut command = doc! { "findAndModify": collection, "query": call.document(0)? };
    let mut options = if call.0.name == "findOneAndDelete" {
        command.insert("remove", true);
        call.document(1)?
    } else {
        command.insert("update", change(call, call.0.name == "findOneAndReplace")?);
        call.document(2)?
    };
    let after = options.remove("returnDocument") == Some(Bson::String("after".into()))
        || options.remove("returnNewDocument") == Some(Bson::Boolean(true));
    if after {
        command.insert("new", true);
    }
    if let Some(projection) = options.remove("projection") {
        command.insert("fields", projection);
    }
    Ok(Step::new(merged(command, options), Answer::Field("value")))
}

fn index_name(keys: &Document) -> String {
    let part = |value: &Bson| match value {
        Bson::String(text) => text.clone(),
        other => other.to_string(),
    };
    keys.iter()
        .map(|(name, order)| format!("{name}_{}", part(order)))
        .collect::<Vec<_>>()
        .join("_")
}

fn create_index(collection: &str, call: &Arguments<'_>) -> Result<Step> {
    call.at_most(2)?;
    let keys = call.document(0)?;
    if keys.is_empty() {
        return Err(invalid(
            "Write the fields of the index, for example { name: 1 }.",
        ));
    }
    let index = merged(doc! { "name": index_name(&keys) }, call.document(1)?);
    Ok(Step::new(
        doc! { "createIndexes": collection, "indexes": [merged(index, doc! { "key": keys })] },
        Answer::Nothing,
    ))
}

fn drop_index(collection: &str, index: Bson) -> Step {
    Step::new(
        doc! { "dropIndexes": collection, "index": index },
        Answer::Nothing,
    )
}

fn count(collection: &str, filter: Document, options: Document) -> Step {
    let mut pipeline = vec![doc! { "$match": filter }];
    for name in ["skip", "limit"] {
        if let Some(value) = options.get(name) {
            pipeline.push(doc! { format!("${name}"): value.clone() });
        }
    }
    pipeline.push(doc! { "$group": { "_id": 1, "n": { "$sum": 1 } } });
    let mut command = doc! { "aggregate": collection, "pipeline": pipeline, "cursor": {} };
    let kept = options
        .into_iter()
        .filter(|(name, _)| !matches!(name.as_str(), "skip" | "limit"));
    command.extend(kept);
    Step::new(command, Answer::Count)
}

fn explained(mut step: Step, call: &Arguments<'_>) -> Result<Step> {
    let verbosity = match call.value(0) {
        None => "queryPlanner".to_owned(),
        Some(_) => call.text(0)?,
    };
    step.command = doc! { "explain": step.command, "verbosity": verbosity };
    step.answer = Answer::Whole;
    Ok(step)
}

fn limited(command: &mut Document, limit: Bson) -> Result<()> {
    let count = crate::error::whole(Some(&limit))
        .ok_or_else(|| invalid("limit() needs a whole number."))?;
    if count < 0 {
        command.insert("singleBatch", true);
    }
    command.insert("limit", count.saturating_abs());
    Ok(())
}

fn find_modifiers(mut step: Step, collection: &str, rest: &[MongoCall]) -> Result<Step> {
    for call in rest {
        let call = Arguments(call);
        match call.0.name.as_str() {
            "toArray" | "pretty" => {}
            "limit" => limited(&mut step.command, call.bson(0)?)?,
            "allowDiskUse" if call.value(0).is_none() => {
                step.command.insert("allowDiskUse", true);
            }
            "count" => {
                let filter = step.command.get_document("filter").cloned();
                return Ok(count(
                    collection,
                    filter.unwrap_or_default(),
                    Document::new(),
                ));
            }
            "explain" => return explained(step, &call),
            name if CURSOR_OPTIONS.contains(&name) => {
                step.command.insert(name, call.bson(0)?);
            }
            name => return Err(unknown(name)),
        }
    }
    Ok(step)
}

fn unknown(name: &str) -> choscordb_driver_api::DriverError {
    unsupported(format!(
        "ChoscorDB does not support {name}() here. Use db.runCommand() for other commands."
    ))
}

fn find(collection: &str, call: &Arguments<'_>) -> Result<Step> {
    call.at_most(3)?;
    let mut command = doc! { "find": collection, "filter": call.document(0)? };
    let projection = call.document(1)?;
    if !projection.is_empty() {
        command.insert("projection", projection);
    }
    let mut options = call.document(2)?;
    if let Some(limit) = options.remove("limit") {
        limited(&mut command, limit)?;
    }
    Ok(Step::new(merged(command, options), Answer::Batches))
}

fn aggregate(target: Bson, call: &Arguments<'_>, rest: &[MongoCall]) -> Result<Step> {
    let mut command = doc! { "aggregate": target, "pipeline": call.array(0)? };
    let options = call.document(1)?;
    if !options.contains_key("cursor") {
        command.insert("cursor", Document::new());
    }
    let step = Step::new(merged(command, options), Answer::Batches);
    for call in rest {
        match call.name.as_str() {
            "toArray" | "pretty" => {}
            "explain" => return explained(step, &Arguments(call)),
            name => return Err(unknown(name)),
        }
    }
    Ok(step)
}

fn write_step(collection: &str, name: &str, call: &Arguments<'_>) -> Result<Step> {
    match name {
        "insertOne" => insert(
            collection,
            vec![Bson::Document(document(
                call.value(0).unwrap_or(&MongoValue::Null),
            )?)],
            call.document(1)?,
        ),
        "insertMany" => insert(collection, call.array(0)?, call.document(1)?),
        "updateOne" => update(collection, call, false, false),
        "updateMany" => update(collection, call, true, false),
        "replaceOne" => update(collection, call, false, true),
        "deleteOne" => delete(collection, call, 1),
        "deleteMany" => delete(collection, call, 0),
        "findOneAndUpdate" | "findOneAndReplace" | "findOneAndDelete" => {
            find_and_modify(collection, call)
        }
        _ => Err(unknown(name)),
    }
}

fn collection_step(
    database: &str,
    collection: &str,
    first: &MongoCall,
    rest: &[MongoCall],
) -> Result<Step> {
    let call = Arguments(first);
    match first.name.as_str() {
        "find" => return find_modifiers(find(collection, &call)?, collection, rest),
        "aggregate" => return aggregate(collection.into(), &call, rest),
        _ => {}
    }
    if let Some(extra) = rest
        .iter()
        .find(|call| !matches!(call.name.as_str(), "toArray" | "pretty"))
    {
        return Err(unknown(&extra.name));
    }
    let simple = |command| Ok(Step::new(command, Answer::Nothing));
    match first.name.as_str() {
        "findOne" => {
            let mut step = find(collection, &call)?;
            step.command.insert("limit", 1);
            step.command.insert("singleBatch", true);
            Ok(step)
        }
        "countDocuments" => Ok(count(collection, call.document(0)?, call.document(1)?)),
        "estimatedDocumentCount" => Ok(Step::new(doc! { "count": collection }, Answer::Field("n"))),
        "distinct" => Ok(Step::new(
            merged(
                doc! { "distinct": collection, "key": call.text(0)?, "query": call.document(1)? },
                call.document(2)?,
            ),
            Answer::List("values"),
        )),
        "createIndex" => create_index(collection, &call),
        "dropIndex" => Ok(drop_index(collection, call.bson(0)?)),
        "dropIndexes" => Ok(drop_index(collection, "*".into())),
        "getIndexes" => Ok(Step::new(
            doc! { "listIndexes": collection },
            Answer::Batches,
        )),
        "drop" => simple(doc! { "drop": collection }),
        "renameCollection" => Ok(Step::admin(
            doc! {
                "renameCollection": format!("{database}.{collection}"),
                "to": format!("{database}.{}", call.text(0)?),
                "dropTarget": call.value(1) == Some(&MongoValue::Bool(true)),
            },
            Answer::Nothing,
        )),
        "stats" => Ok(Step::new(doc! { "collStats": collection }, Answer::Whole)),
        name => write_step(collection, name, &call),
    }
}

fn raw_command(call: &Arguments<'_>) -> Result<Document> {
    call.at_most(1)?;
    match call.value(0) {
        Some(MongoValue::Text(name)) => Ok(doc! { name.clone(): 1 }),
        _ => Some(call.document(0)?)
            .filter(|command| !command.is_empty())
            .ok_or_else(|| invalid("Write a command, for example { ping: 1 }.")),
    }
}

fn database_step(first: &MongoCall, rest: &[MongoCall]) -> Result<Step> {
    let call = Arguments(first);
    if first.name == "aggregate" {
        return aggregate(Bson::Int32(1), &call, rest);
    }
    if let Some(extra) = rest.first() {
        return Err(unknown(&extra.name));
    }
    match first.name.as_str() {
        "runCommand" => Ok(Step::new(raw_command(&call)?, Answer::Whole)),
        "adminCommand" => Ok(Step::admin(raw_command(&call)?, Answer::Whole)),
        "createCollection" => Ok(Step::new(
            merged(doc! { "create": call.text(0)? }, call.document(1)?),
            Answer::Nothing,
        )),
        "createView" => Ok(Step::new(
            merged(
                doc! { "create": call.text(0)?, "viewOn": call.text(1)?, "pipeline": call.array(2)? },
                call.document(3)?,
            ),
            Answer::Nothing,
        )),
        "dropDatabase" => Ok(Step::new(doc! { "dropDatabase": 1 }, Answer::Nothing)),
        "getCollectionNames" => Ok(collections(Document::new())),
        "getCollectionInfos" => Ok(Step::new(
            doc! { "listCollections": 1, "filter": call.document(0)? },
            Answer::Batches,
        )),
        "stats" => Ok(Step::new(doc! { "dbStats": 1 }, Answer::Whole)),
        "version" => Ok(Step::new(doc! { "buildInfo": 1 }, Answer::Field("version"))),
        name => Err(unsupported(format!(
            "ChoscorDB does not support db.{name}(). Write a collection name before the method, or use db.runCommand()."
        ))),
    }
}

pub(crate) fn collections(filter: Document) -> Step {
    Step::new(
        doc! { "listCollections": 1, "nameOnly": true, "authorizedCollections": true, "filter": filter },
        Answer::Rows,
    )
}

pub(crate) fn show(subject: &str) -> Result<Step> {
    match subject {
        "dbs" | "databases" => Ok(Step::admin(
            doc! { "listDatabases": 1, "authorizedDatabases": true },
            Answer::List("databases"),
        )),
        "collections" | "tables" => Ok(collections(Document::new())),
        "users" => Ok(Step::new(doc! { "usersInfo": 1 }, Answer::List("users"))),
        "roles" => Ok(Step::new(
            doc! { "rolesInfo": 1, "showBuiltinRoles": true },
            Answer::List("roles"),
        )),
        "profile" => Ok(Step::new(
            doc! { "find": "system.profile", "sort": { "ts": -1 }, "limit": 5 },
            Answer::Batches,
        )),
        _ => Err(unsupported(format!(
            "ChoscorDB does not support show {subject}. Use show databases, show collections, show users or show roles."
        ))),
    }
}

pub(crate) fn compile(command: &MongoCommand, current: &str) -> Result<Step> {
    let database = command.database.as_deref().unwrap_or(current);
    let Some((first, rest)) = command.calls.split_first() else {
        return Err(invalid("Write a method, for example .find({})."));
    };
    let mut step = match &command.collection {
        Some(collection) => collection_step(database, collection, first, rest)?,
        None => database_step(first, rest)?,
    };
    step.database.get_or_insert_with(|| database.to_owned());
    Ok(step)
}

#[cfg(test)]
mod tests;
