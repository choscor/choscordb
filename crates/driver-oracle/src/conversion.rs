use crate::value::{BFILE_UNAVAILABLE, Kind};
use oracle::sql_type::OracleType;

const DESCRIBE: &str = "DECLARE
  c INTEGER := DBMS_SQL.OPEN_CURSOR;
  n INTEGER;
  d DBMS_SQL.DESC_TAB3;
  shape CLOB := EMPTY_CLOB();
BEGIN
  DBMS_SQL.PARSE(c, :1, DBMS_SQL.NATIVE);
  DBMS_SQL.DESCRIBE_COLUMNS3(c, n, d);
  FOR i IN 1 .. n LOOP
    shape := shape || d(i).col_type || ':' || LENGTH(d(i).col_name) || ':' || d(i).col_name;
  END LOOP;
  DBMS_SQL.CLOSE_CURSOR(c);
  :2 := shape;
EXCEPTION
  WHEN OTHERS THEN
    DBMS_SQL.CLOSE_CURSOR(c);
    RAISE;
END;";

pub(crate) struct Conversion {
    pub(crate) database_type: &'static str,
    pub(crate) kind: Kind,
    before: &'static str,
    after: &'static str,
}

pub(crate) struct Described {
    pub(crate) name: String,
    pub(crate) conversion: Option<Conversion>,
}

pub(crate) fn may_help(error: &oracle::Error) -> bool {
    error.kind() == oracle::ErrorKind::InternalError
}

pub(crate) fn needed(columns: &[oracle::ColumnInfo]) -> bool {
    columns
        .iter()
        .any(|column| *column.oracle_type() == OracleType::BFILE)
}

pub(crate) fn unreadable() -> oracle::Error {
    oracle::Error::new(
        oracle::ErrorKind::InvalidOperation,
        "Oracle returned an unreadable column description",
    )
}

fn conversion(type_code: u32) -> Option<Conversion> {
    let (database_type, kind, before, after) = match type_code {
        114 => (
            "BFILE",
            Kind::Unavailable(BFILE_UNAVAILABLE),
            "NVL2(",
            ", 'BFILE', NULL)",
        ),
        119 => ("JSON", Kind::Json, "JSON_SERIALIZE(", " RETURNING CLOB)"),
        127 => (
            "VECTOR",
            Kind::Text,
            "VECTOR_SERIALIZE(",
            " RETURNING CLOB)",
        ),
        _ => return None,
    };
    Some(Conversion {
        database_type,
        kind,
        before,
        after,
    })
}

fn parse(mut shape: &str) -> Option<Vec<Described>> {
    let mut columns = Vec::new();
    while !shape.is_empty() {
        let (type_code, rest) = shape.split_once(':')?;
        let (length, rest) = rest.split_once(':')?;
        let end = rest
            .char_indices()
            .map(|(index, _)| index)
            .chain([rest.len()])
            .nth(length.parse().ok()?)?;
        let (name, rest) = rest.split_at(end);
        columns.push(Described {
            name: name.to_owned(),
            conversion: conversion(type_code.parse().ok()?),
        });
        shape = rest;
    }
    Some(columns)
}

pub(crate) fn describe(conn: &oracle::Connection, sql: &str) -> oracle::Result<Vec<Described>> {
    let mut stmt = conn.statement(DESCRIBE).build()?;
    stmt.execute(&[&sql, &OracleType::CLOB])?;
    let shape: String = stmt.bind_value(2)?;
    parse(&shape).ok_or_else(unreadable)
}

pub(crate) fn converted_sql(sql: &str, columns: &[Described]) -> Option<String> {
    if columns.iter().all(|column| column.conversion.is_none()) {
        return None;
    }
    let names: Vec<String> = (1..=columns.len())
        .map(|index| format!("c{index}"))
        .collect();
    let values: Vec<String> = names
        .iter()
        .zip(columns)
        .map(|(name, column)| match &column.conversion {
            Some(conversion) => format!("{}{name}{}", conversion.before, conversion.after),
            None => name.clone(),
        })
        .collect();
    Some(format!(
        "WITH choscordb_result ({}) AS (\n{sql}\n) SELECT {} FROM choscordb_result",
        names.join(", "),
        values.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_keeps_names_with_any_character() {
        let columns = parse("2:2:ID119:5:a:\"é1127:1:V").unwrap();
        let names: Vec<_> = columns.iter().map(|column| column.name.as_str()).collect();
        assert_eq!(names, ["ID", "a:\"é1", "V"]);
        assert!(parse("2:9:ID").is_none());
        assert!(parse("ID").is_none());
    }

    #[test]
    fn only_a_type_that_the_client_cannot_read_is_converted() {
        let columns = parse("2:2:ID119:1:J127:1:V114:1:F").unwrap();
        assert_eq!(
            converted_sql("SELECT * FROM t", &columns).unwrap(),
            "WITH choscordb_result (c1, c2, c3, c4) AS (\nSELECT * FROM t\n) SELECT c1, \
             JSON_SERIALIZE(c2 RETURNING CLOB), VECTOR_SERIALIZE(c3 RETURNING CLOB), \
             NVL2(c4, 'BFILE', NULL) FROM choscordb_result"
        );
        assert!(converted_sql("SELECT 1 FROM dual", &parse("2:1:1").unwrap()).is_none());
    }
}
