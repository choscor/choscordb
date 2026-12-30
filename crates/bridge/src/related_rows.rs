use crate::{convert, ffi};
use choscordb_core::related_rows::{RelatedTable, related_rows};
use choscordb_core::related_rows_machine::{
    RelatedRowsEffect, RelatedRowsPanel, RelatedRowsTransitionError, RowSource,
};
use choscordb_driver_api::{ObjectId, Value};

#[derive(Default)]
pub struct RustRelatedRows(RelatedRowsPanel);

impl RustRelatedRows {
    fn step(
        &self,
        result: Result<RelatedRowsEffect, RelatedRowsTransitionError>,
    ) -> ffi::RelatedRowsStepDto {
        let (effect, error) = match result {
            Ok(effect) => (effect_dto(effect), String::new()),
            Err(error) => (ffi::RelatedRowsEffectDto::None, error.to_string()),
        };
        ffi::RelatedRowsStepDto {
            effect,
            token: self.0.token(),
            error,
        }
    }
}

fn effect_dto(effect: RelatedRowsEffect) -> ffi::RelatedRowsEffectDto {
    use ffi::RelatedRowsEffectDto as D;
    match effect {
        RelatedRowsEffect::None => D::None,
        RelatedRowsEffect::Request => D::Request,
        RelatedRowsEffect::ShowTables => D::ShowTables,
        RelatedRowsEffect::ShowRow => D::ShowRow,
        RelatedRowsEffect::ShowFailure => D::ShowFailure,
        RelatedRowsEffect::Hide => D::Hide,
    }
}

pub(crate) fn table_dto(table: RelatedTable) -> ffi::RelatedTableDto {
    ffi::RelatedTableDto {
        object: table.object.0,
        qualified_name: table.qualified_name,
        name: table.name,
        source_columns: table.source_columns,
        target_columns: table.target_columns,
    }
}

pub fn related_rows_new() -> Box<RustRelatedRows> {
    Box::default()
}

pub fn related_rows_choose(
    panel: &mut RustRelatedRows,
    connection: u64,
    object: &str,
    result: u64,
) -> ffi::RelatedRowsStepDto {
    let source = (!object.is_empty()).then(|| RowSource {
        connection,
        object: object.into(),
        result,
    });
    let effect = panel.0.choose(source);
    panel.step(effect)
}

pub fn related_rows_reply(
    panel: &mut RustRelatedRows,
    token: u64,
    loaded: bool,
) -> ffi::RelatedRowsStepDto {
    let effect = panel.0.reply(token, loaded);
    panel.step(effect)
}

fn cell_value(cell: ffi::CellDto) -> Value {
    convert::value(cell).unwrap_or_else(|()| Value::Unavailable {
        database_type: String::new(),
        reason: "The text is not valid Unicode".into(),
    })
}

pub fn related_rows_policy(
    tables: Vec<ffi::RelatedTableDto>,
    stored: bool,
    columns: Vec<String>,
    cells: Vec<ffi::CellDto>,
) -> Vec<ffi::RelatedRowsDto> {
    let row: Vec<_> = columns
        .into_iter()
        .zip(cells.into_iter().map(cell_value))
        .collect();
    tables
        .into_iter()
        .map(|table| {
            let table = RelatedTable {
                object: ObjectId(table.object),
                qualified_name: table.qualified_name,
                name: table.name,
                source_columns: table.source_columns,
                target_columns: table.target_columns,
            };
            match related_rows(&table, stored, &row) {
                Ok(rows) => ffi::RelatedRowsDto {
                    filter: rows.filter,
                    summary: rows.summary,
                    gap: String::new(),
                },
                Err(gap) => ffi::RelatedRowsDto {
                    gap: gap.to_string(),
                    ..Default::default()
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffi::RelatedRowsEffectDto as Effect;

    #[test]
    fn an_empty_object_hides_the_list() {
        let mut panel = related_rows_new();
        let first = related_rows_choose(&mut panel, 1, "orders", 1);
        assert!(first.effect == Effect::Request);
        assert!(related_rows_choose(&mut panel, 1, "", 1).effect == Effect::Hide);
        assert!(related_rows_reply(&mut panel, first.token, true).effect == Effect::None);
    }

    #[test]
    fn each_table_gets_a_filter_or_a_reason() {
        let table = |column: &str| ffi::RelatedTableDto {
            object: "orders".into(),
            qualified_name: "orders".into(),
            name: "orders".into(),
            source_columns: vec!["customer_id".into()],
            target_columns: vec![column.into()],
        };
        let cell = ffi::CellDto {
            kind: ffi::CellKindDto::Integer,
            integer: 4,
            ..Default::default()
        };
        let rows = related_rows_policy(
            vec![table("id"), table("code")],
            true,
            vec!["id".into()],
            vec![cell],
        );
        assert_eq!(rows[0].filter, "\"customer_id\" = 4");
        assert_eq!(rows[0].summary, "customer_id = 4");
        assert!(rows[0].gap.is_empty());
        assert!(rows[1].filter.is_empty());
        assert_eq!(rows[1].gap, "code is not in the result");
    }
}
