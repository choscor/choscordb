use proptest::prelude::*;

const WORDS: &[&str] = &[
    "SELECT",
    "select",
    "FROM",
    "WHERE",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "INSERT INTO",
    "VALUES",
    "WITH",
    "AS",
    "CASE",
    "WHEN",
    "END",
    "BEGIN",
    "COMMIT",
    "GO",
    "go",
    "DECLARE",
    "JOIN",
    "ON",
    "GROUP BY",
    "ORDER BY",
    "LIMIT 1",
    "FOR UPDATE",
    "NULL",
    "AND",
    "OR",
    "DROP TABLE",
    "TRUNCATE",
    "a",
    "b1",
    "t",
    "\"q\"",
    "1",
    "1.5",
    "1e5",
    ".5",
    "@x",
    ":x",
    "$1",
    "?",
];

const MARKS: &[&str] = &[
    " ", "\n", "\r\n", "\t", ";", ",", "(", ")", ".", "=", "<>", "-", "--", "-- c\n", "/*", "*/",
    "/* c */", "/*! x */", "#", "#c\n", "/", "\n/\n", "\nGO\n", "*", "+", "::", "->>", "||", "$$",
    "$a$", "[", "]", "%", "\\", "'", "''", "\"", "`", "'a'", "'a\\'", "`q`", "[q]", "N'a'",
    "E'a\\'b'", "q'[a]'", "é", "\u{a0}",
];

fn token() -> impl Strategy<Value = String> {
    prop_oneof![
        6 => prop::sample::select(WORDS).prop_map(str::to_owned),
        6 => prop::sample::select(MARKS).prop_map(str::to_owned),
        1 => "\\PC{0,3}",
    ]
}

pub fn sql_tokens() -> impl Strategy<Value = String> {
    let tokens = prop::collection::vec(token(), 0..14);
    (tokens, any::<bool>()).prop_map(|(tokens, spaced)| tokens.join(if spaced { " " } else { "" }))
}

fn name() -> impl Strategy<Value = String> {
    prop::sample::select(&["a", "b", "t1", "go", "total", "\"Odd name\""][..])
        .prop_map(str::to_owned)
}

fn literal() -> impl Strategy<Value = String> {
    prop::sample::select(
        &[
            "1",
            "2.5",
            "NULL",
            "'x'",
            "'it''s; -- no'",
            "'/* no */'",
            "'/'",
        ][..],
    )
    .prop_map(str::to_owned)
}

fn gap() -> impl Strategy<Value = String> {
    prop::sample::select(&[" ", "\n", "  \n", " /* ; */ ", " -- ;\n"][..]).prop_map(str::to_owned)
}

pub const STATEMENT_COLUMNS: &str = "a, b, t1, go, total, \"Odd name\"";

pub fn sql_statement() -> impl Strategy<Value = String> {
    let condition = (
        name(),
        prop::sample::select(&["=", "<", "/", "-"][..]),
        literal(),
    )
        .prop_map(|(name, operator, value)| format!("{name} {operator} {value}"));
    let parts = (name(), name(), literal(), condition, gap(), gap());
    (parts, 0..9_u8).prop_map(|((a, b, value, condition, g, h), kind)| match kind {
        0 => format!("SELECT {a}, {b}{g}FROM t{h}WHERE {condition}"),
        1 => format!("UPDATE t{g}SET {a} = {value}{h}WHERE {condition}"),
        2 => format!("UPDATE t{g}SET {a} = {value}"),
        3 => format!("DELETE FROM t{g}WHERE {condition}"),
        4 => format!("DELETE{g}FROM t"),
        5 => format!("INSERT INTO t ({a}, {b}){g}VALUES ({value}, 1)"),
        6 => format!("SELECT count(*), max({a}){g}FROM t"),
        7 => format!("SELECT {a} FROM t{g}WHERE {b} IN ({value}, 2)"),
        _ => format!("SELECT {a}{g}FROM (SELECT * FROM t{h}WHERE {condition}) s"),
    })
}
