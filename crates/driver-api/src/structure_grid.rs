use crate::structure_edit::{
    StructureChange, StructureChangeKind, StructureColumn, StructureDialect, StructureFieldKind,
    StructureTable,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureGridField {
    Name,
    Type,
    Nullable,
    Default,
    Comment,
}

const NULLABLE_CHOICES: &[(&str, &str)] = &[("null", "Yes"), ("not_null", "No")];
const DROPPED: &str = "Restore the column to edit it.";

impl StructureGridField {
    pub const ALL: [Self; 5] = [
        Self::Name,
        Self::Type,
        Self::Nullable,
        Self::Default,
        Self::Comment,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Type => "type",
            Self::Nullable => "nullable",
            Self::Default => "default",
            Self::Comment => "comment",
        }
    }

    pub fn property(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Type => "Type",
            Self::Nullable => "Nullable",
            Self::Default => "Default",
            Self::Comment => "Comment",
        }
    }

    pub fn input(self) -> &'static str {
        match self {
            Self::Type => StructureFieldKind::Type,
            Self::Nullable => StructureFieldKind::Nullability,
            Self::Name | Self::Default | Self::Comment => StructureFieldKind::Text,
        }
        .input()
    }

    pub fn choices(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Nullable => NULLABLE_CHOICES,
            _ => &[],
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.code() == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureGridRow {
    Column(String),
    Added(usize),
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureGridEdit {
    Set {
        row: StructureGridRow,
        field: StructureGridField,
        value: String,
    },
    Drop(StructureGridRow),
    Revert(StructureGridRow),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureGridState {
    Unchanged,
    Changed,
    Added,
    Dropped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureGridCell {
    pub field: StructureGridField,
    pub pending: Option<String>,
    pub value: Option<String>,
    pub unavailable: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureGridLine {
    pub row: StructureGridRow,
    pub state: StructureGridState,
    pub cells: Vec<StructureGridCell>,
    pub drop_unavailable: Option<&'static str>,
}

fn nullable_label(code: &str) -> Option<String> {
    NULLABLE_CHOICES
        .iter()
        .find(|(choice, _)| *choice == code)
        .map(|(_, label)| (*label).to_owned())
}

fn nullable_code(nullable: bool) -> &'static str {
    if nullable { "null" } else { "not_null" }
}

fn targets(change: &StructureChange, kind: StructureChangeKind, column: &str) -> bool {
    change.kind == kind && change.text("column").as_deref() == Some(column)
}

fn cell_unavailable(
    table: &StructureTable,
    rules: &dyn StructureDialect,
    row: &StructureGridRow,
    field: StructureGridField,
) -> Option<&'static str> {
    let kind = match row {
        StructureGridRow::Column(_) => StructureChangeKind::ChangeColumn,
        StructureGridRow::Added(_) | StructureGridRow::New => StructureChangeKind::AddColumn,
    };
    if let Some(reason) = kind.unavailable(rules, table.new_table) {
        return Some(reason);
    }
    match (row, field) {
        (_, StructureGridField::Name) => None,
        (StructureGridRow::Column(_), _) => rules.column_alter_reason(),
        (_, StructureGridField::Comment) => rules.column_comment_reason(),
        _ => None,
    }
}

fn set(change: &mut StructureChange, key: &str, value: Option<&str>) {
    match value {
        Some(value) => {
            change.values.insert(key.into(), vec![value.into()]);
        }
        None => {
            change.values.remove(key);
        }
    }
}

fn required(value: &str, field: StructureGridField) -> Result<&str, String> {
    if value.is_empty() {
        Err(format!("Enter a value for {}.", field.property()))
    } else {
        Ok(value)
    }
}

fn nullability(value: &str) -> Result<bool, String> {
    match value {
        "null" => Ok(true),
        "not_null" => Ok(false),
        other => Err(format!("The NULL rule {other:?} is not valid.")),
    }
}

fn optional(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

fn change_column(
    change: &mut StructureChange,
    base: &StructureColumn,
    field: StructureGridField,
    value: &str,
) -> Result<(), String> {
    let unless = |value: &str, base: &str| (value != base).then(|| value.to_owned());
    match field {
        StructureGridField::Name => {
            let name = unless(required(value, field)?, &base.name);
            set(change, "name", name.as_deref());
        }
        StructureGridField::Type => {
            let data_type = unless(required(value, field)?, &base.data_type);
            set(change, "type", data_type.as_deref());
        }
        StructureGridField::Nullable => {
            let nullable = nullability(value)?;
            let rule = (nullable != base.nullable).then_some(value);
            set(change, "nullability", rule);
        }
        StructureGridField::Default => {
            set(change, "default", optional(value));
            set(change, "drop_default", value.is_empty().then_some("true"));
        }
        StructureGridField::Comment => set(change, "comment", optional(value)),
    }
    Ok(())
}

fn alters(change: &StructureChange) -> bool {
    ["name", "type", "default", "comment"]
        .iter()
        .any(|key| change.text(key).is_some())
        || change
            .text("nullability")
            .is_some_and(|rule| rule != "keep")
        || change.text("drop_default").as_deref() == Some("true")
}

fn add_column(
    change: &mut StructureChange,
    field: StructureGridField,
    value: &str,
) -> Result<(), String> {
    match field {
        StructureGridField::Name => set(change, "name", optional(value)),
        StructureGridField::Type => set(change, "type", Some(required(value, field)?)),
        StructureGridField::Nullable => {
            let nullable = nullability(value)?;
            set(
                change,
                "not_null",
                Some(if nullable { "false" } else { "true" }),
            );
        }
        StructureGridField::Default => set(change, "default", optional(value)),
        StructureGridField::Comment => set(change, "comment", optional(value)),
    }
    Ok(())
}

fn added(changes: &[StructureChange], index: usize) -> Result<&StructureChange, String> {
    changes
        .get(index)
        .filter(|change| change.kind == StructureChangeKind::AddColumn)
        .ok_or_else(|| format!("Change {} does not add a column.", index + 1))
}

fn base_column<'a>(table: &'a StructureTable, name: &str) -> Result<&'a StructureColumn, String> {
    table
        .columns
        .iter()
        .find(|column| column.name == name)
        .ok_or_else(|| format!("The table has no column {name}."))
}

fn without_column(changes: &[StructureChange], name: &str) -> Vec<StructureChange> {
    changes
        .iter()
        .filter(|change| {
            !targets(change, StructureChangeKind::ChangeColumn, name)
                && !targets(change, StructureChangeKind::DropColumn, name)
        })
        .cloned()
        .collect()
}

fn without(changes: &[StructureChange], index: usize) -> Vec<StructureChange> {
    let mut changes = changes.to_vec();
    changes.remove(index);
    changes
}

fn dropped(changes: &[StructureChange], name: &str) -> bool {
    changes
        .iter()
        .any(|change| targets(change, StructureChangeKind::DropColumn, name))
}

pub fn edit_structure_grid(
    table: &StructureTable,
    rules: &dyn StructureDialect,
    changes: &[StructureChange],
    edit: &StructureGridEdit,
) -> Result<Vec<StructureChange>, String> {
    match edit {
        StructureGridEdit::Set { row, field, value } => {
            if let Some(reason) = cell_unavailable(table, rules, row, *field) {
                return Err(reason.into());
            }
            let value = value.trim();
            match row {
                StructureGridRow::Column(name) => {
                    let base = base_column(table, name)?;
                    if dropped(changes, name) {
                        return Err(DROPPED.into());
                    }
                    let mut result = changes.to_vec();
                    let existing = changes.iter().position(|change| {
                        targets(change, StructureChangeKind::ChangeColumn, name)
                    });
                    let mut change = existing.map_or_else(
                        || StructureChange {
                            kind: StructureChangeKind::ChangeColumn,
                            values: [("column".to_owned(), vec![name.clone()])].into(),
                        },
                        |index| changes[index].clone(),
                    );
                    change_column(&mut change, base, *field, value)?;
                    match (existing, alters(&change)) {
                        (Some(index), true) => result[index] = change,
                        (Some(index), false) => {
                            result.remove(index);
                        }
                        (None, true) => result.push(change),
                        (None, false) => {}
                    }
                    Ok(result)
                }
                StructureGridRow::Added(index) => {
                    let mut change = added(changes, *index)?.clone();
                    if *field == StructureGridField::Name && value.is_empty() {
                        return Ok(without(changes, *index));
                    }
                    add_column(&mut change, *field, value)?;
                    let mut result = changes.to_vec();
                    result[*index] = change;
                    Ok(result)
                }
                StructureGridRow::New => {
                    if value.is_empty() {
                        return Ok(changes.to_vec());
                    }
                    let mut change = StructureChange {
                        kind: StructureChangeKind::AddColumn,
                        values: Default::default(),
                    };
                    if let Some(first) = rules.column_types().first() {
                        set(&mut change, "type", Some(first));
                    }
                    add_column(&mut change, *field, value)?;
                    let mut result = changes.to_vec();
                    result.push(change);
                    Ok(result)
                }
            }
        }
        StructureGridEdit::Drop(StructureGridRow::Column(name)) => {
            base_column(table, name)?;
            if let Some(reason) =
                StructureChangeKind::DropColumn.unavailable(rules, table.new_table)
            {
                return Err(reason.into());
            }
            if dropped(changes, name) {
                return Ok(changes.to_vec());
            }
            let mut result = without_column(changes, name);
            result.push(StructureChange {
                kind: StructureChangeKind::DropColumn,
                values: [("column".to_owned(), vec![name.clone()])].into(),
            });
            Ok(result)
        }
        StructureGridEdit::Revert(StructureGridRow::Column(name)) => {
            Ok(without_column(changes, name))
        }
        StructureGridEdit::Drop(StructureGridRow::Added(index))
        | StructureGridEdit::Revert(StructureGridRow::Added(index)) => {
            added(changes, *index)?;
            Ok(without(changes, *index))
        }
        StructureGridEdit::Drop(StructureGridRow::New)
        | StructureGridEdit::Revert(StructureGridRow::New) => Ok(changes.to_vec()),
    }
}

fn column_line(
    table: &StructureTable,
    rules: &dyn StructureDialect,
    changes: &[StructureChange],
    base: &StructureColumn,
) -> StructureGridLine {
    let row = StructureGridRow::Column(base.name.clone());
    let is_dropped = dropped(changes, &base.name);
    let pending = changes
        .iter()
        .filter(|change| targets(change, StructureChangeKind::ChangeColumn, &base.name));
    let mut cells: Vec<StructureGridCell> = StructureGridField::ALL
        .into_iter()
        .map(|field| StructureGridCell {
            field,
            pending: None,
            value: match field {
                StructureGridField::Name => Some(base.name.clone()),
                StructureGridField::Type => Some(base.data_type.clone()),
                StructureGridField::Nullable => Some(nullable_code(base.nullable).into()),
                StructureGridField::Default | StructureGridField::Comment => None,
            },
            unavailable: if is_dropped {
                Some(DROPPED)
            } else {
                cell_unavailable(table, rules, &row, field)
            },
        })
        .collect();
    for change in pending {
        for cell in &mut cells {
            let value = match cell.field {
                StructureGridField::Name => change.text("name"),
                StructureGridField::Type => change.text("type"),
                StructureGridField::Nullable => change
                    .text("nullability")
                    .filter(|rule| nullable_label(rule).is_some()),
                StructureGridField::Default => change.text("default").or_else(|| {
                    (change.text("drop_default").as_deref() == Some("true")).then(String::new)
                }),
                StructureGridField::Comment => change.text("comment"),
            };
            if let Some(value) = value {
                cell.pending = Some(match cell.field {
                    StructureGridField::Nullable => nullable_label(&value).unwrap_or_default(),
                    _ => value.clone(),
                });
                cell.value = Some(value);
            }
        }
    }
    let state = if is_dropped {
        StructureGridState::Dropped
    } else if cells.iter().any(|cell| cell.pending.is_some()) {
        StructureGridState::Changed
    } else {
        StructureGridState::Unchanged
    };
    StructureGridLine {
        drop_unavailable: StructureChangeKind::DropColumn.unavailable(rules, table.new_table),
        row,
        state,
        cells,
    }
}

fn added_line(
    table: &StructureTable,
    rules: &dyn StructureDialect,
    row: StructureGridRow,
    change: Option<&StructureChange>,
) -> StructureGridLine {
    let cells = StructureGridField::ALL
        .into_iter()
        .map(|field| {
            let value = match (field, change) {
                (_, None) => String::new(),
                (StructureGridField::Nullable, Some(change)) => {
                    let not_null = change.text("not_null").as_deref() == Some("true");
                    nullable_code(!not_null).into()
                }
                (field, Some(change)) => change.text(field.code()).unwrap_or_default(),
            };
            StructureGridCell {
                field,
                pending: change.map(|_| match field {
                    StructureGridField::Nullable => nullable_label(&value).unwrap_or_default(),
                    _ => value.clone(),
                }),
                value: Some(value),
                unavailable: cell_unavailable(table, rules, &row, field),
            }
        })
        .collect();
    StructureGridLine {
        state: if change.is_some() {
            StructureGridState::Added
        } else {
            StructureGridState::Unchanged
        },
        drop_unavailable: change
            .is_none()
            .then_some("The new row has no column to drop."),
        row,
        cells,
    }
}

pub fn structure_grid(
    table: &StructureTable,
    rules: &dyn StructureDialect,
    changes: &[StructureChange],
) -> Vec<StructureGridLine> {
    let columns = table
        .columns
        .iter()
        .map(|base| column_line(table, rules, changes, base));
    let additions = changes
        .iter()
        .enumerate()
        .filter(|(_, change)| change.kind == StructureChangeKind::AddColumn)
        .map(|(index, change)| {
            added_line(table, rules, StructureGridRow::Added(index), Some(change))
        });
    let new_row = added_line(table, rules, StructureGridRow::New, None);
    columns
        .chain(additions)
        .chain(std::iter::once(new_row))
        .collect()
}
