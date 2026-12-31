use super::*;
use crate::fake::FakeStore;
use choscordb_driver_api::{ResultCursor, ResultSpool, ValueSpool};

const WHOLE: &[&str] = &["int", "long", "double"];

fn field(kind: &'static str, value: Value) -> FieldValue {
    FieldValue { kind, value }
}

fn document(id: i64, rest: Vec<(&str, FieldValue)>) -> Document {
    let mut document: Document = rest
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    document.push(("_id".into(), field("int", Value::Integer(id))));
    document
}

fn kinds(documents: &[Document]) -> Vec<(String, &'static str, usize)> {
    fields(documents, &["_id".into()], WHOLE)
        .into_iter()
        .map(|(name, found)| (name, found.kind, found.documents))
        .collect()
}

#[test]
fn the_key_is_first_and_types_merge_without_a_loss() {
    let text = || field("string", Value::Text("a".into()));
    let documents = [
        document(1, vec![("a", field("null", Value::Null)), ("b", text())]),
        document(
            2,
            vec![("a", text()), ("n", field("int", Value::Integer(1)))],
        ),
        document(
            3,
            vec![
                ("n", field("long", Value::Integer(1))),
                ("b", field("bool", Value::Bool(true))),
            ],
        ),
    ];
    assert_eq!(
        kinds(&documents),
        [
            ("_id".into(), "int", 3),
            ("a".into(), "string", 2),
            ("b".into(), "mixed", 2),
            ("n".into(), "long", 2),
        ]
    );
}

#[test]
fn a_value_of_another_type_keeps_its_text_and_type() {
    let shape = Shape::of(&[column("_id", "int"), column("a", "string")]);
    let row = shape
        .row(
            document(1, vec![("a", field("bool", Value::Bool(true)))]),
            WHOLE,
        )
        .unwrap();
    let expected = Value::FallbackText {
        text: "true".into(),
        database_type: "bool".into(),
    };
    assert!(row == [Value::Integer(1), expected]);
}

#[tokio::test]
async fn a_stream_puts_late_fields_in_the_last_column() {
    let results = ResultSpool::new(ValueSpool::new().unwrap(), crate::error::cancelled());
    let mut output = Output::new(results.clone(), 1024 * 1024);
    let mut rows = DocumentRows::new::<FakeStore>();
    let plain = (0..1000).map(|id| document(id, Vec::new())).collect();
    rows.push(plain, true, &mut output).await.unwrap();
    let late = document(
        1000,
        vec![
            ("late", field("string", Value::Text("x".into()))),
            ("inner", field("object", Value::Json("{\"a\":1}".into()))),
        ],
    );
    rows.push(vec![late], false, &mut output).await.unwrap();
    output.finish().unwrap();
    results.lock().unwrap().finish(None);
    let cancel = choscordb_driver_api::CancelSignal::new();
    let mut cursor = results.open(cancel, false).await.unwrap();
    let names: Vec<_> = cursor.columns().iter().map(|c| c.name.clone()).collect();
    assert_eq!(names, ["_id", OTHER_FIELDS]);
    let mut last = Vec::new();
    loop {
        let size = choscordb_driver_api::PageSize::new(1000).unwrap();
        let page = cursor.fetch_page(size).await.unwrap();
        last.extend(page.rows.last().cloned());
        if !page.has_more {
            break;
        }
    }
    let json = Value::Json("{\"late\":\"x\",\"inner\":{\"a\":1}}".into());
    assert!(last.last().unwrap() == &vec![Value::Integer(1000), json]);
}

#[test]
fn mixed_columns_are_read_only_and_the_key_is_marked() {
    let documents = [
        document(1, vec![("a", field("bool", Value::Bool(true)))]),
        document(2, vec![("a", field("string", Value::Text("x".into())))]),
    ];
    let target = target::<FakeStore>(
        &DatasetRef::new("d", "c"),
        vec!["_id".into()],
        &documents,
        false,
    );
    assert_eq!(target.qualified_name, "\"d\".\"c\"");
    assert_eq!(target.key_columns, ["_id"]);
    let flags: Vec<_> = target
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.key, column.generated))
        .collect();
    assert_eq!(flags, [("_id", true, false), ("a", false, true)]);
}
