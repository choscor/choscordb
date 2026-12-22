use choscordb_driver_api::Value;
use proptest::prelude::*;

pub fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-z,;\"'\\r\\n\\t \\\\]{0,6}",
        1 => "\\PC{0,4}",
        1 => prop::sample::select(&["", "NULL", "\\N", "''", "\"\"", "0", " "][..])
            .prop_map(str::to_owned),
    ]
}

pub fn name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-z0-9 \"'`,é]{0,6}[a-z]"
}

pub fn decimal() -> impl Strategy<Value = String> {
    "-?(0|[1-9][0-9]{0,20})(\\.[0-9]{1,8})?"
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        1 => Just(Value::Null),
        1 => any::<i64>().prop_map(Value::Integer),
        1 => prop::num::f64::NORMAL.prop_map(Value::Real),
        3 => text().prop_map(Value::Text),
        1 => prop::collection::vec(any::<u8>(), 0..6).prop_map(Value::Binary),
    ]
}

pub fn table_rows() -> impl Strategy<Value = Vec<Vec<Value>>> {
    (1..4_usize)
        .prop_flat_map(|width| prop::collection::vec(prop::collection::vec(value(), width), 1..5))
}
