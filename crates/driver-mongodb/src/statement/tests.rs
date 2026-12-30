use super::*;
use choscordb_driver_api::ErrorKind;
use choscordb_sql_language::{MongoStatement, parse_mongo};

fn step(text: &str) -> Result<Step> {
    match parse_mongo(text).unwrap() {
        MongoStatement::Command(command) => compile(&command, "shop"),
        other => panic!("not a command: {other:?}"),
    }
}

fn command(text: &str) -> Document {
    step(text).unwrap().command
}

#[test]
fn reads_become_server_commands() {
    assert_eq!(
        command("db.a.find({ b: 1 }, { b: 1 }).sort({ b: -1 }).skip(2).limit(3)"),
        doc! { "find": "a", "filter": { "b": 1 }, "projection": { "b": 1 },
        "sort": { "b": -1 }, "skip": 2, "limit": 3_i64 }
    );
    assert_eq!(
        command("db.a.find({ b: 1 }).count()"),
        command("db.a.countDocuments({ b: 1 })")
    );
    assert_eq!(
        command("db.a.aggregate([{ $match: {} }])"),
        doc! { "aggregate": "a", "pipeline": [{ "$match": {} }], "cursor": {} }
    );
    assert_eq!(
        command("db.a.find({}).explain('executionStats')"),
        doc! { "explain": { "find": "a", "filter": {} }, "verbosity": "executionStats" }
    );
    let other = step("db.getSiblingDB('x').a.distinct('b')").unwrap();
    assert_eq!(other.database.as_deref(), Some("x"));
    assert_eq!(other.answer, Answer::List("values"));
}

#[test]
fn writes_become_server_commands() {
    assert_eq!(
        command("db.a.updateOne({ b: 1 }, { $set: { c: 2 } }, { upsert: true })"),
        doc! { "update": "a", "updates": [
            { "q": { "b": 1 }, "u": { "$set": { "c": 2 } }, "multi": false, "upsert": true }
        ] }
    );
    assert_eq!(
        command("db.a.deleteMany({})"),
        doc! { "delete": "a", "deletes": [{ "q": {}, "limit": 0 }] }
    );
    let insert = command("db.a.insertMany([{ b: 1 }, { _id: 5 }])");
    let documents = insert.get_array("documents").unwrap();
    assert!(
        documents[0]
            .as_document()
            .unwrap()
            .get_object_id("_id")
            .is_ok()
    );
    assert_eq!(documents[1], Bson::Document(doc! { "_id": 5 }));
    assert_eq!(
        command(
            "db.a.findOneAndUpdate({ b: 1 }, { $inc: { c: 1 } }, { returnDocument: 'after', sort: { b: 1 } })"
        ),
        doc! { "findAndModify": "a", "query": { "b": 1 }, "update": { "$inc": { "c": 1 } },
        "new": true, "sort": { "b": 1 } }
    );
    assert_eq!(
        command("db.a.createIndex({ b: 1, c: -1 }, { unique: true })"),
        doc! { "createIndexes": "a", "indexes": [
            { "name": "b_1_c_-1", "unique": true, "key": { "b": 1, "c": -1 } }
        ] }
    );
    let rename = step("db.a.renameCollection('b')").unwrap();
    assert_eq!(rename.database.as_deref(), Some("admin"));
    assert_eq!(
        rename.command.get_str("renameCollection").unwrap(),
        "shop.a"
    );
}

#[test]
fn statements_that_would_do_something_else_are_refused() {
    for (text, kind) in [
        (
            "db.a.updateOne({ b: 1 }, { c: 2 })",
            ErrorKind::InvalidInput,
        ),
        (
            "db.a.replaceOne({ b: 1 }, { $set: { c: 2 } })",
            ErrorKind::InvalidInput,
        ),
        ("db.a.deleteMany()", ErrorKind::InvalidInput),
        ("db.a.insertOne()", ErrorKind::InvalidInput),
        ("db.a.insertMany([1])", ErrorKind::InvalidInput),
        ("db.a.createIndex({})", ErrorKind::InvalidInput),
        ("db.a.find({ a: Unknown(1) })", ErrorKind::InvalidInput),
        ("db.a.find({}).forEach('x')", ErrorKind::Unsupported),
        ("db.a.deleteOne({ b: 1 }).limit(1)", ErrorKind::Unsupported),
        ("db.a.mapReduce({})", ErrorKind::Unsupported),
        ("db.fsyncLock()", ErrorKind::Unsupported),
    ] {
        assert_eq!(step(text).unwrap_err().kind, kind, "{text}");
    }
    assert!(show("something").is_err());
}
