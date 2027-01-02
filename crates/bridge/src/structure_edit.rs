use crate::table_import::new_table_name;
use crate::{BridgeEngine, ffi, submit, unpack};
use choscordb_core::structure_edit_unavailable;
use choscordb_driver_api::DatabaseDriver;
use choscordb_driver_api::{
    StructureChange, StructureChangeKind, StructureColumn, StructureDialect, StructureGridEdit,
    StructureGridField, StructureGridRow, StructureGridState, StructureKey, StructurePane,
    StructureTable, edit_structure_grid as edit_grid, plan_structure, structure_change_summary,
    structure_grid as grid, structure_review,
};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

const NO_STRUCTURE: &str = "This connection cannot edit table structures.";

fn structure_dialect(name: &str) -> Result<&'static dyn StructureDialect, String> {
    static DRIVERS: OnceLock<Vec<Arc<dyn DatabaseDriver>>> = OnceLock::new();
    DRIVERS
        .get_or_init(|| crate::drivers(&crate::driver_engine::DriverEngines::default()))
        .iter()
        .find(|driver| driver.id() == name)
        .and_then(|driver| driver.structure_dialect())
        .ok_or_else(|| NO_STRUCTURE.into())
}

pub fn structure_unavailable_reason(driver: &str, kind: &str, relation_subtype: &str) -> String {
    structure_edit_unavailable(driver, kind, relation_subtype)
        .unwrap_or_default()
        .into()
}

pub fn structure_change_kinds(driver: &str, new_table: bool) -> Vec<ffi::StructureChangeKindDto> {
    let dialect = structure_dialect(driver);
    StructureChangeKind::ALL
        .into_iter()
        .map(|kind| ffi::StructureChangeKindDto {
            code: kind.code().into(),
            label: kind.label().into(),
            pane: match kind.pane() {
                StructurePane::Columns => ffi::StructurePaneDto::Columns,
                StructurePane::Indexes => ffi::StructurePaneDto::Indexes,
                StructurePane::Keys => ffi::StructurePaneDto::Keys,
            },
            unavailable: match &dialect {
                Ok(dialect) => kind
                    .unavailable(*dialect, new_table)
                    .unwrap_or_default()
                    .into(),
                Err(error) => error.clone(),
            },
            fields: kind
                .fields()
                .iter()
                .map(|field| ffi::StructureFieldDto {
                    key: field.key.into(),
                    label: field.label.into(),
                    input: field.kind.input().into(),
                    names: field.kind.names().into(),
                    required: field.required,
                    hint: field.hint.into(),
                    choices: field
                        .kind
                        .choices()
                        .iter()
                        .map(|(code, label)| ffi::CodeLabelDto {
                            code: (*code).into(),
                            label: (*label).into(),
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

pub fn structure_types(driver: &str) -> Vec<String> {
    match structure_dialect(driver) {
        Ok(dialect) => dialect
            .column_types()
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn table(
    dto: &ffi::StructureTableDto,
    rules: &dyn StructureDialect,
) -> Result<StructureTable, String> {
    Ok(StructureTable {
        qualified_name: if dto.existing {
            dto.qualified_name.clone()
        } else {
            new_table_name(
                rules.sql(),
                &dto.parent_kind,
                &dto.parent_qualified,
                &dto.table_name,
            )?
        },
        new_table: !dto.existing,
        columns: dto
            .columns
            .iter()
            .map(|column| StructureColumn {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect(),
        indexes: dto.indexes.clone(),
        keys: dto
            .keys
            .iter()
            .map(|key| StructureKey {
                name: key.name.clone(),
                kind: key.kind.clone(),
            })
            .collect(),
    })
}

fn changes(dtos: &[ffi::StructureChangeDto]) -> Result<Vec<StructureChange>, String> {
    dtos.iter()
        .map(|dto| {
            let kind = StructureChangeKind::from_code(&dto.kind)
                .ok_or_else(|| format!("The change {:?} is not supported.", dto.kind))?;
            if dto.keys.len() != dto.values.len() {
                return Err("The change fields do not match their values.".into());
            }
            let mut values: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (key, value) in dto.keys.iter().zip(&dto.values) {
                values.entry(key.clone()).or_default().push(value.clone());
            }
            Ok(StructureChange { kind, values })
        })
        .collect()
}

type Parsed = (
    StructureTable,
    &'static dyn StructureDialect,
    Vec<StructureChange>,
);

fn parsed(
    table_dto: &ffi::StructureTableDto,
    change_dtos: &[ffi::StructureChangeDto],
) -> Result<Parsed, String> {
    let rules = structure_dialect(&table_dto.driver)?;
    Ok((table(table_dto, rules)?, rules, changes(change_dtos)?))
}

fn planned(
    table_dto: &ffi::StructureTableDto,
    change_dtos: &[ffi::StructureChangeDto],
) -> Result<Vec<String>, String> {
    let (table, rules, changes) = parsed(table_dto, change_dtos)?;
    plan_structure(&table, rules, &changes).map_err(|error| error.to_string())
}

fn change_dtos(changes: Vec<StructureChange>) -> Vec<ffi::StructureChangeDto> {
    changes
        .into_iter()
        .map(|change| {
            let (keys, values) = change
                .values
                .into_iter()
                .flat_map(|(key, values)| values.into_iter().map(move |value| (key.clone(), value)))
                .unzip();
            ffi::StructureChangeDto {
                kind: change.kind.code().into(),
                keys,
                values,
            }
        })
        .collect()
}

fn grid_row(row: &StructureGridRow) -> (ffi::StructureGridRowDto, String, usize) {
    match row {
        StructureGridRow::Column(name) => (ffi::StructureGridRowDto::Column, name.clone(), 0),
        StructureGridRow::Added(index) => (ffi::StructureGridRowDto::Added, String::new(), *index),
        StructureGridRow::New => (ffi::StructureGridRowDto::New, String::new(), 0),
    }
}

pub fn structure_grid(
    table: &ffi::StructureTableDto,
    changes: Vec<ffi::StructureChangeDto>,
) -> ffi::StructureGridDto {
    let fields = StructureGridField::ALL
        .into_iter()
        .map(|field| ffi::StructureGridFieldDto {
            code: field.code().into(),
            property: field.property().into(),
            input: field.input().into(),
            choices: field
                .choices()
                .iter()
                .map(|(code, label)| ffi::CodeLabelDto {
                    code: (*code).into(),
                    label: (*label).into(),
                })
                .collect(),
        })
        .collect();
    let (table, rules, changes) = match parsed(table, &changes) {
        Ok(parsed) => parsed,
        Err(error) => {
            return ffi::StructureGridDto {
                error,
                fields,
                lines: Vec::new(),
            };
        }
    };
    let lines = grid(&table, rules, &changes)
        .into_iter()
        .map(|line| {
            let (row, column, change) = grid_row(&line.row);
            ffi::StructureGridLineDto {
                row,
                column,
                change,
                state: match line.state {
                    StructureGridState::Unchanged => ffi::StructureGridStateDto::Unchanged,
                    StructureGridState::Changed => ffi::StructureGridStateDto::Changed,
                    StructureGridState::Added => ffi::StructureGridStateDto::Added,
                    StructureGridState::Dropped => ffi::StructureGridStateDto::Dropped,
                },
                cells: line
                    .cells
                    .into_iter()
                    .map(|cell| ffi::StructureGridCellDto {
                        has_pending: cell.pending.is_some(),
                        pending: cell.pending.unwrap_or_default(),
                        has_value: cell.value.is_some(),
                        value: cell.value.unwrap_or_default(),
                        unavailable: cell.unavailable.unwrap_or_default().into(),
                    })
                    .collect(),
                drop_unavailable: line.drop_unavailable.unwrap_or_default().into(),
            }
        })
        .collect();
    ffi::StructureGridDto {
        error: String::new(),
        fields,
        lines,
    }
}

fn grid_edit(dto: &ffi::StructureGridEditDto) -> Result<StructureGridEdit, String> {
    let row = match dto.row {
        ffi::StructureGridRowDto::Column => StructureGridRow::Column(dto.column.clone()),
        ffi::StructureGridRowDto::Added => StructureGridRow::Added(dto.change),
        ffi::StructureGridRowDto::New => StructureGridRow::New,
        _ => return Err("The grid row is not valid.".into()),
    };
    match dto.action {
        ffi::StructureGridActionDto::Set => Ok(StructureGridEdit::Set {
            row,
            field: StructureGridField::from_code(&dto.field)
                .ok_or_else(|| format!("The grid field {:?} is not valid.", dto.field))?,
            value: dto.value.clone(),
        }),
        ffi::StructureGridActionDto::Drop => Ok(StructureGridEdit::Drop(row)),
        ffi::StructureGridActionDto::Revert => Ok(StructureGridEdit::Revert(row)),
        _ => Err("The grid action is not valid.".into()),
    }
}

pub fn edit_structure_grid(
    table: &ffi::StructureTableDto,
    changes: Vec<ffi::StructureChangeDto>,
    edit: &ffi::StructureGridEditDto,
) -> ffi::StructureGridEditResultDto {
    let edited = parsed(table, &changes)
        .and_then(|(table, rules, changes)| edit_grid(&table, rules, &changes, &grid_edit(edit)?));
    match edited {
        Ok(changes) => ffi::StructureGridEditResultDto {
            error: String::new(),
            changes: change_dtos(changes),
        },
        Err(error) => ffi::StructureGridEditResultDto {
            error,
            changes: Vec::new(),
        },
    }
}

pub fn structure_plan(
    table: &ffi::StructureTableDto,
    changes: Vec<ffi::StructureChangeDto>,
) -> ffi::StructurePlanDto {
    let parsed = match self::changes(&changes) {
        Ok(parsed) => parsed,
        Err(error) => {
            return ffi::StructurePlanDto {
                valid: false,
                error,
                summaries: Vec::new(),
                statements: Vec::new(),
                note: String::new(),
                deletes_data: false,
            };
        }
    };
    let review = structure_review(&parsed);
    let summaries = parsed.iter().map(structure_change_summary).collect();
    match planned(table, &changes) {
        Ok(statements) => ffi::StructurePlanDto {
            valid: true,
            error: String::new(),
            summaries,
            statements,
            note: review.note,
            deletes_data: review.deletes_data,
        },
        Err(error) => ffi::StructurePlanDto {
            valid: false,
            error,
            summaries,
            statements: Vec::new(),
            note: review.note,
            deletes_data: review.deletes_data,
        },
    }
}

pub fn apply_structure(
    engine: &mut BridgeEngine,
    connection: u64,
    table: &ffi::StructureTableDto,
    changes: Vec<ffi::StructureChangeDto>,
    request_token: u64,
) -> ffi::Submit {
    let statements = planned(table, &changes);
    submit(engine, |e| {
        e.apply_ddl(unpack(connection), statements?, request_token)
            .map(|()| connection)
            .map_err(|error| error.to_string())
    })
}
