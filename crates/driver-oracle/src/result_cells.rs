use crate::graph::{pair, source_edges};
use crate::metadata::table_filter;
use crate::object::{Name, OracleObject, Relation, table_id};
use crate::session::{Guard, call};
use choscordb_driver_api::{
    ObjectId, Result, ResultCellColumn, ResultCellForeignKey, ResultCellMetadata, ResultCellTable,
    SimpleSelect, TableRef, simple_select,
};
use std::sync::Arc;

fn stored_names(sql: &str) -> Option<String> {
    let mut translated = String::with_capacity(sql.len());
    let mut quote = None;
    let mut previous = ' ';
    for ch in sql.chars() {
        match quote {
            Some(open) => {
                translated.push(ch);
                if ch == open {
                    quote = None;
                }
            }
            None if matches!(ch, '\'' | '"') => {
                if ch == '\'' && matches!(previous, 'q' | 'Q') {
                    return None;
                }
                quote = Some(ch);
                translated.push(ch);
            }
            None => translated.extend(ch.to_uppercase()),
        }
        previous = ch;
    }
    Some(translated)
}

fn query_shape(sql: &str, columns: &[String]) -> Option<SimpleSelect> {
    simple_select(&stored_names(sql)?, columns)
}

struct TableCells {
    table: TableRef,
    columns: Vec<ResultCellColumn>,
    foreign_keys: Vec<ResultCellForeignKey>,
}

fn table_cells(
    conn: &oracle::Connection,
    schema: Option<&str>,
    table: &str,
) -> oracle::Result<Option<TableCells>> {
    let owner = conn
        .query_as::<String>(
            concat!(
                "SELECT t.owner FROM all_tables t WHERE t.owner=NVL(:1, SYS_CONTEXT('USERENV','CURRENT_SCHEMA')) AND t.table_name=:2 AND ",
                table_filter!()
            ),
            &[&schema, &table],
        )?
        .next()
        .transpose()?;
    let Some(owner) = owner else {
        return Ok(None);
    };
    let columns = conn
        .query_as::<(String, String, Option<String>)>(
            "SELECT c.column_name, c.nullable, c.data_type FROM all_tab_cols c WHERE c.owner=:1 AND c.table_name=:2 AND c.hidden_column='NO' ORDER BY c.column_id",
            &[&owner, &table],
        )?
        .map(|row| {
            row.map(|(name, nullable, data_type)| ResultCellColumn {
                name,
                nullable: nullable == "Y",
                boolean: data_type.as_deref() == Some("BOOLEAN"),
                enum_choices: Vec::new(),
            })
        })
        .collect::<oracle::Result<Vec<_>>>()?;
    let foreign_keys = source_edges(conn, &owner, table)?
        .into_iter()
        .map(|row| {
            let pair = pair(row);
            ResultCellForeignKey {
                constraint: pair.constraint,
                column: pair.source_column,
                target: pair.target,
                target_column: pair.target_column,
                available: true,
            }
        })
        .collect();
    Ok(Some(TableCells {
        table: TableRef::new(owner, table),
        columns,
        foreign_keys,
    }))
}

pub(crate) async fn result_cells(
    conn: &Arc<oracle::Connection>,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let plain = vec![ResultCellMetadata::default(); result_columns.len()];
    let (schema, table, sources) = match object {
        Some(object) => match OracleObject::parse(object)? {
            OracleObject::Relation(name, Relation::Table) => {
                (Some(name.owner), name.name, result_columns)
            }
            _ => return Ok(plain),
        },
        None => match query_shape(sql, &result_columns) {
            Some(shape) => (shape.schema, shape.table, shape.source_columns),
            None => return Ok(plain),
        },
    };
    let found = call(conn, Guard::NONE, move |conn| {
        table_cells(conn, schema.as_deref(), &table)
    })
    .await?;
    Ok(found.map_or(plain, |found| {
        ResultCellTable {
            table: found.table,
            columns: found.columns,
            foreign_keys: found.foreign_keys,
            object: &|table| table_id(&table.schema, &table.name).0,
            qualified: &|table| Name::from(table).qualified(),
        }
        .cells(&sources)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(sql: &str, columns: &[&str]) -> Option<(Option<String>, String, Vec<String>)> {
        let columns: Vec<String> = columns.iter().map(|&name| name.into()).collect();
        query_shape(sql, &columns).map(|shape| (shape.schema, shape.table, shape.source_columns))
    }

    #[test]
    fn unquoted_names_use_the_stored_upper_case() {
        assert_eq!(
            shape(
                "select c.id, c.name as title, \"note\" from shop.customers c where name = 'it''s me' fetch first 5 rows only;",
                &["ID", "TITLE", "note"]
            ),
            Some((
                Some("SHOP".into()),
                "CUSTOMERS".into(),
                vec!["ID".into(), "NAME".into(), "note".into()]
            ))
        );
        assert_eq!(
            shape("SELECT * FROM \"Mixed Case\"", &["ID"]),
            Some((None, "Mixed Case".into(), vec!["ID".into()]))
        );
        assert_eq!(
            shape("SELECT * FROM orders FETCH FIRST 5 ROWS ONLY", &["ID"]),
            Some((None, "ORDERS".into(), vec!["ID".into()]))
        );
    }

    #[test]
    fn a_query_without_one_certain_table_has_no_source() {
        for sql in [
            "SELECT a.id FROM a JOIN b ON a.id = b.id",
            "SELECT id FROM a MINUS SELECT id FROM b",
            "SELECT id FROM a@remote",
            "SELECT id FROM a WHERE note = q'[it's]'",
            "SELECT id FROM a START WITH id = 1 CONNECT BY PRIOR id = parent",
            "SELECT id FROM a -- it's",
        ] {
            assert_eq!(shape(sql, &["ID"]), None, "{sql}");
        }
    }
}
