use super::*;
use choscordb_sql_language::{MongoStatement, parse_mongo};

fn parsed(text: &str) -> Result<Bson> {
    let statement = format!("db.a.find({{ v: {text} }})");
    let MongoStatement::Command(command) = parse_mongo(&statement).unwrap() else {
        panic!("not a command");
    };
    let mut document = document(&command.calls[0].arguments[0].value)?;
    Ok(document.remove("v").unwrap())
}

fn samples() -> Vec<Bson> {
    let id = ObjectId::parse_str("65f0c0a0b1c2d3e4f5061728").unwrap();
    let scalars = vec![
        Bson::Null,
        Bson::Boolean(true),
        Bson::Int32(-7),
        Bson::Int64(7),
        Bson::Int64(i64::MIN),
        Bson::Double(1.5),
        Bson::Double(2.0),
        Bson::Double(f64::NEG_INFINITY),
        Bson::String("a \"b\" \u{1} é\n".into()),
        Bson::ObjectId(id),
        Bson::DateTime(DateTime::from_millis(1_700_000_000_123)),
        Bson::DateTime(DateTime::from_millis(i64::MAX)),
        Bson::DateTime(DateTime::from_millis(YEAR_ZERO)),
        Bson::DateTime(DateTime::from_millis(YEAR_TEN_THOUSAND - 1)),
        Bson::Decimal128("12.340".parse().unwrap()),
        Bson::Binary(Uuid::from_bytes([7; 16]).into()),
        Bson::Binary(Binary {
            subtype: BinarySubtype::Md5,
            bytes: vec![1, 2, 255],
        }),
        Bson::Timestamp(Timestamp {
            time: 5,
            increment: 6,
        }),
        regex("a/b", "i").unwrap(),
        Bson::MinKey,
        Bson::MaxKey,
        Bson::Symbol("s".into()),
        Bson::JavaScriptCode("x()".into()),
    ];
    let nested = bson::doc! { "x-y": scalars.clone(), "$odd": { "a": 1 } };
    let mut samples = scalars;
    samples.push(nested.into());
    samples
}

#[test]
fn shell_text_reads_back_as_the_same_value_and_type() {
    for value in samples() {
        let text = shell_text(&value);
        assert_eq!(parsed(&text).unwrap(), value, "{text}");
    }
}

#[test]
fn dates_and_constructors_follow_the_shell() {
    let expected = parsed("ISODate(\"2024-01-02T00:00:00Z\")").unwrap();
    for text in [
        "ISODate('2024-01-02')",
        "new Date('2024-01-02 00:00:00')",
        "ISODate('2024-01-02T02:00:00+02:00')",
        "Date(1704153600000)",
    ] {
        assert_eq!(parsed(text).unwrap(), expected, "{text}");
    }
    for text in [
        "ISODate('x')",
        "ObjectId('12')",
        "NumberInt(3000000000)",
        "Foo()",
    ] {
        assert!(parsed(text).is_err(), "{text}");
    }
}

#[test]
fn every_value_has_a_type_name_and_unusual_values_stay_readable() {
    let kinds: Vec<_> = samples()
        .into_iter()
        .map(|value| field_value(value).kind)
        .collect();
    assert_eq!(kinds.len(), 24);
    assert!(kinds.contains(&"objectId") && kinds.contains(&"object"));
    let far = field_value(Bson::DateTime(DateTime::from_millis(i64::MAX)));
    assert!(matches!(far.value, Value::FallbackText { .. }));
    let id = field_value(Bson::ObjectId(ObjectId::from_bytes([1; 12])));
    assert!(id.value == Value::Text("01".repeat(12)));
}
