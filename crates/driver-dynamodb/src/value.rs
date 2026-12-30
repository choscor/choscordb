use base64::{Engine, engine::general_purpose::STANDARD};
use choscordb_driver_api::Value;
use choscordb_nosql::{Document, FieldValue};
use serde_json::{Map, Number, Value as Json};

fn only(value: &Json) -> Option<(&str, &Json)> {
    let fields = value.as_object()?;
    fields
        .iter()
        .next()
        .filter(|_| fields.len() == 1)
        .map(|(kind, value)| (kind.as_str(), value))
}

fn exact(text: &str) -> Option<Number> {
    let number: Number = serde_json::from_str(text).ok()?;
    (number.to_string() == text).then_some(number)
}

struct Plain {
    value: Json,
    exact: bool,
}

fn plain(value: &Json) -> Option<Plain> {
    let (kind, value) = only(value)?;
    let same = |value: Json| Plain { value, exact: true };
    let rough = |value: Json| Plain {
        value,
        exact: false,
    };
    Some(match kind {
        "S" | "BOOL" => same(value.clone()),
        "NULL" => same(Json::Null),
        "N" => {
            let text = value.as_str()?;
            match exact(text) {
                Some(number) => same(Json::Number(number)),
                None => rough(text.into()),
            }
        }
        "M" => {
            let mut found = same(Json::Object(Map::new()));
            for (name, value) in value.as_object()? {
                let inner = plain(value)?;
                found.exact &= inner.exact;
                if let Json::Object(fields) = &mut found.value {
                    fields.insert(name.clone(), inner.value);
                }
            }
            found
        }
        "L" => {
            let items = value
                .as_array()?
                .iter()
                .map(plain)
                .collect::<Option<Vec<_>>>()?;
            Plain {
                exact: items.iter().all(|item| item.exact),
                value: items.into_iter().map(|item| item.value).collect(),
            }
        }
        _ => rough(value.clone()),
    })
}

fn nested(kind: &'static str, found: Plain) -> FieldValue {
    let text = found.value.to_string();
    FieldValue {
        kind,
        value: if found.exact {
            Value::Json(text)
        } else {
            Value::FallbackText {
                text,
                database_type: kind.into(),
            }
        },
    }
}

fn field(value: &Json) -> Option<FieldValue> {
    let (kind, inner) = only(value)?;
    let field = |kind, value| FieldValue { kind, value };
    Some(match kind {
        "S" => field("string", Value::Text(inner.as_str()?.into())),
        "N" => field("number", Value::Decimal(inner.as_str()?.into())),
        "BOOL" => field("boolean", Value::Bool(inner.as_bool()?)),
        "NULL" => field("null", Value::Null),
        "B" => field(
            "binary",
            Value::Binary(STANDARD.decode(inner.as_str()?).ok()?),
        ),
        "M" => nested("map", plain(value)?),
        "L" => nested("list", plain(value)?),
        "SS" => field("string set", Value::Json(inner.to_string())),
        "NS" => {
            let numbers: Vec<_> = inner
                .as_array()?
                .iter()
                .map(Json::as_str)
                .collect::<Option<_>>()?;
            field(
                "number set",
                Value::Json(format!("[{}]", numbers.join(","))),
            )
        }
        "BS" => field(
            "binary set",
            Value::FallbackText {
                text: inner.to_string(),
                database_type: "binary set".into(),
            },
        ),
        _ => return None,
    })
}

pub(crate) fn document(item: &Json) -> Option<Document> {
    let mut document = item
        .as_object()?
        .iter()
        .map(|(name, value)| Some((name.clone(), field(value)?)))
        .collect::<Option<Document>>()?;
    document.sort_by(|(first, _), (second, _)| first.cmp(second));
    Some(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_columns_of_an_item_keep_their_place_when_the_server_changes_its_order() {
        let names = |text: &str| -> Vec<String> {
            let item = serde_json::from_str(text).unwrap();
            let found = document(&item).unwrap();
            found.into_iter().map(|(name, _)| name).collect()
        };
        let one = names(r#"{"b": {"S": "x"}, "a": {"N": "1"}}"#);
        assert_eq!(one, names(r#"{"a": {"N": "1"}, "b": {"S": "x"}}"#));
    }

    #[test]
    fn a_nested_number_that_json_cannot_hold_is_not_offered_for_a_change() {
        let shown = |number: &str| field(&json!({ "M": { "n": { "N": number } } })).unwrap();
        assert_eq!(shown("12").value, Value::Json("{\"n\":12}".into()));
        assert_eq!(
            shown("12345678901234567890123456789012345678").value,
            Value::FallbackText {
                text: "{\"n\":\"12345678901234567890123456789012345678\"}".into(),
                database_type: "map".into(),
            }
        );
    }
}
