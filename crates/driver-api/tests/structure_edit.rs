use choscordb_driver_api::{
    GridEditDriver, StructureChange, StructureChangeKind, StructureColumn, StructureDialect,
    StructureGridEdit, StructureGridField, StructureGridLine, StructureGridRow, StructureGridState,
    StructureKey, StructurePane, StructureReview, StructureTable, edit_structure_grid,
    plan_structure, structure_change_summary, structure_grid, structure_review,
};
use std::collections::BTreeMap;

fn change(kind: StructureChangeKind, values: &[(&str, &str)]) -> StructureChange {
    let mut map = BTreeMap::new();
    for (key, value) in values {
        map.entry((*key).to_owned())
            .or_insert_with(Vec::new)
            .push((*value).to_owned());
    }
    StructureChange { kind, values: map }
}

fn table(driver: GridEditDriver, qualified_name: &str) -> Case {
    Case {
        rules: Fake(driver),
        table: StructureTable {
            qualified_name: qualified_name.into(),
            new_table: false,
            columns: vec![
                StructureColumn {
                    name: "id".into(),
                    data_type: "integer".into(),
                    nullable: false,
                },
                StructureColumn {
                    name: "name".into(),
                    data_type: "varchar(50)".into(),
                    nullable: true,
                },
            ],
            indexes: vec!["people_name".into()],
            keys: vec![
                StructureKey {
                    name: "people_pkey".into(),
                    kind: "primarykey".into(),
                },
                StructureKey {
                    name: "people_team".into(),
                    kind: "foreignkey".into(),
                },
            ],
        },
    }
}

#[derive(Clone)]
struct Case {
    table: StructureTable,
    rules: Fake,
}

impl Case {
    fn with(&self, table: StructureTable) -> Case {
        Case {
            table,
            rules: self.rules,
        }
    }
}

#[derive(Clone, Copy)]
struct Fake(GridEditDriver);
impl StructureDialect for Fake {
    fn sql(&self) -> GridEditDriver {
        self.0
    }
    fn column_types(&self) -> &'static [&'static str] {
        &[]
    }
    fn rebuild_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        (self.limited() && kind == StructureChangeKind::DropKey)
            .then_some("Limited rebuild reason.")
    }
    fn column_alter_reason(&self) -> Option<&'static str> {
        self.limited().then_some("Limited alter reason.")
    }
    fn column_comment_reason(&self) -> Option<&'static str> {
        self.limited().then_some("Limited comment reason.")
    }
}

impl Fake {
    fn limited(&self) -> bool {
        self.0 == GridEditDriver::Sqlite
    }
}

fn plan(case: &Case, changes: &[StructureChange]) -> Vec<String> {
    plan_structure(&case.table, &case.rules, changes).unwrap()
}

fn error(case: &Case, changes: &[StructureChange]) -> String {
    plan_structure(&case.table, &case.rules, changes)
        .unwrap_err()
        .to_string()
}

use StructureChangeKind as K;

#[test]
fn add_column_builds_the_definition_and_the_comment_for_each_driver() {
    let add = change(
        K::AddColumn,
        &[
            ("name", "email"),
            ("type", "varchar(255)"),
            ("not_null", "true"),
            ("default", "''"),
            ("comment", "It's mail"),
        ],
    );
    assert_eq!(
        plan(
            &table(GridEditDriver::Postgres, "\"public\".\"people\""),
            std::slice::from_ref(&add)
        ),
        [
            "ALTER TABLE \"public\".\"people\" ADD COLUMN \"email\" varchar(255) NOT NULL DEFAULT ''",
            "COMMENT ON COLUMN \"public\".\"people\".\"email\" IS 'It''s mail'",
        ]
    );
    assert_eq!(
        plan(
            &table(GridEditDriver::Mysql, "`app`.`people`"),
            std::slice::from_ref(&add)
        ),
        [
            "ALTER TABLE `app`.`people` ADD COLUMN `email` varchar(255) NOT NULL DEFAULT '' COMMENT 'It''s mail'"
        ]
    );
    assert_eq!(
        error(
            &table(GridEditDriver::Sqlite, "\"main\".\"people\""),
            &[add]
        ),
        "Change 1: Limited comment reason."
    );
}

#[test]
fn change_column_uses_separate_alters_on_postgres_and_modify_on_mysql() {
    let changed = change(
        K::ChangeColumn,
        &[
            ("column", "name"),
            ("name", "full_name"),
            ("nullability", "not_null"),
            ("drop_default", "true"),
        ],
    );
    assert_eq!(
        plan(
            &table(GridEditDriver::Postgres, "\"people\""),
            std::slice::from_ref(&changed)
        ),
        [
            "ALTER TABLE \"people\" ALTER COLUMN \"name\" SET NOT NULL",
            "ALTER TABLE \"people\" ALTER COLUMN \"name\" DROP DEFAULT",
            "ALTER TABLE \"people\" RENAME COLUMN \"name\" TO \"full_name\"",
        ]
    );
    assert_eq!(
        plan(&table(GridEditDriver::Mysql, "`people`"), &[changed]),
        [
            "ALTER TABLE `people` MODIFY COLUMN `name` varchar(50) NOT NULL",
            "ALTER TABLE `people` ALTER COLUMN `name` DROP DEFAULT",
            "ALTER TABLE `people` RENAME COLUMN `name` TO `full_name`",
        ]
    );
}

#[test]
fn a_limited_dialect_renames_and_drops_columns_and_names_its_reason_for_other_changes() {
    let sqlite = table(GridEditDriver::Sqlite, "\"main\".\"people\"");
    assert_eq!(
        plan(
            &sqlite,
            &[
                change(K::ChangeColumn, &[("column", "name"), ("name", "label")]),
                change(K::DropColumn, &[("column", "label")]),
            ]
        ),
        [
            "ALTER TABLE \"main\".\"people\" RENAME COLUMN \"name\" TO \"label\"",
            "ALTER TABLE \"main\".\"people\" DROP COLUMN \"label\"",
        ]
    );
    assert_eq!(
        error(
            &sqlite,
            &[change(
                K::ChangeColumn,
                &[("column", "name"), ("type", "TEXT")]
            )]
        ),
        "Change 1: Limited alter reason."
    );
    assert_eq!(
        error(&sqlite, &[change(K::DropKey, &[("key", "people_team")])]),
        "Change 1: Limited rebuild reason."
    );
    assert_eq!(
        error(
            &sqlite.with(StructureTable {
                new_table: true,
                ..sqlite.table.clone()
            }),
            &[change(K::DropKey, &[])]
        ),
        "Change 1: A new table has no columns, indexes or keys to change yet."
    );
}

#[test]
fn indexes_use_the_schema_of_the_table_on_sqlite_and_postgres() {
    let add = change(
        K::AddIndex,
        &[
            ("name", "people_id"),
            ("columns", "id"),
            ("columns", "name"),
            ("unique", "true"),
        ],
    );
    let drop = change(K::DropIndex, &[("index", "people_name")]);
    assert_eq!(
        plan(
            &table(GridEditDriver::Sqlite, "\"main\".\"people\""),
            &[add.clone(), drop.clone()]
        ),
        [
            "CREATE UNIQUE INDEX \"main\".\"people_id\" ON \"people\" (\"id\", \"name\")",
            "DROP INDEX \"main\".\"people_name\"",
        ]
    );
    assert_eq!(
        plan(
            &table(GridEditDriver::Postgres, "\"public\".\"people\""),
            std::slice::from_ref(&drop)
        ),
        ["DROP INDEX \"public\".\"people_name\""]
    );
    assert_eq!(
        plan(&table(GridEditDriver::Mysql, "`app`.`people`"), &[drop]),
        ["DROP INDEX `people_name` ON `app`.`people`"]
    );
}

#[test]
fn keys_add_and_drop_with_the_syntax_of_each_driver() {
    let foreign = change(
        K::AddForeignKey,
        &[
            ("name", "people_team"),
            ("columns", "id"),
            ("ref_table", "public.teams"),
            ("ref_columns", "id"),
            ("on_delete", "cascade"),
        ],
    );
    assert_eq!(
        plan(&table(GridEditDriver::Postgres, "\"people\""), &[foreign]),
        [
            "ALTER TABLE \"people\" ADD CONSTRAINT \"people_team\" FOREIGN KEY (\"id\") REFERENCES \"public\".\"teams\" (\"id\") ON DELETE CASCADE"
        ]
    );
    let drops = [
        change(K::DropKey, &[("key", "people_team")]),
        change(K::DropKey, &[("key", "people_pkey")]),
    ];
    assert_eq!(
        plan(&table(GridEditDriver::Mysql, "`people`"), &drops),
        [
            "ALTER TABLE `people` DROP FOREIGN KEY `people_team`",
            "ALTER TABLE `people` DROP PRIMARY KEY",
        ]
    );
    assert_eq!(
        plan(&table(GridEditDriver::Postgres, "\"people\""), &drops[..1]),
        ["ALTER TABLE \"people\" DROP CONSTRAINT \"people_team\""]
    );
}

#[test]
fn sql_server_uses_its_own_column_and_rename_statements() {
    let people = table(GridEditDriver::SqlServer, "\"dbo\".\"people\"");
    let changes = [
        change(
            K::AddColumn,
            &[("name", "email"), ("type", "nvarchar(255)")],
        ),
        change(
            K::ChangeColumn,
            &[
                ("column", "name"),
                ("name", "full_name"),
                ("nullability", "not_null"),
            ],
        ),
        change(K::DropKey, &[("key", "people_team")]),
    ];
    assert_eq!(
        plan(&people, &changes),
        [
            "ALTER TABLE \"dbo\".\"people\" ADD \"email\" nvarchar(255)",
            "ALTER TABLE \"dbo\".\"people\" ALTER COLUMN \"name\" varchar(50) NOT NULL",
            "EXEC sp_rename N'\"dbo\".\"people\".\"name\"', N'full_name', N'COLUMN'",
            "ALTER TABLE \"dbo\".\"people\" DROP CONSTRAINT \"people_team\"",
        ]
    );
}

#[test]
fn a_new_table_collects_columns_keys_and_indexes_into_create_statements() {
    let teams = table(GridEditDriver::Postgres, "\"public\".\"teams\"");
    let new_table = teams.with(StructureTable {
        new_table: true,
        columns: vec![],
        indexes: vec![],
        keys: vec![],
        ..teams.table.clone()
    });
    let changes = [
        change(
            K::AddColumn,
            &[("name", "id"), ("type", "bigint"), ("not_null", "true")],
        ),
        change(
            K::AddColumn,
            &[("name", "title"), ("type", "text"), ("comment", "Shown")],
        ),
        change(K::PrimaryKey, &[("columns", "id")]),
        change(
            K::AddIndex,
            &[("name", "teams_title"), ("columns", "title")],
        ),
    ];
    assert_eq!(
        plan(&new_table, &changes),
        [
            "CREATE TABLE \"public\".\"teams\" (\n  \"id\" bigint NOT NULL,\n  \"title\" text,\n  PRIMARY KEY (\"id\")\n)",
            "COMMENT ON COLUMN \"public\".\"teams\".\"title\" IS 'Shown'",
            "CREATE INDEX \"teams_title\" ON \"public\".\"teams\" (\"title\")",
        ]
    );
    assert_eq!(
        error(&new_table, &[change(K::DropColumn, &[("column", "id")])]),
        "Change 1: A new table has no columns, indexes or keys to change yet."
    );
    assert_eq!(
        error(
            &new_table,
            &[change(K::AddIndex, &[("name", "x"), ("columns", "id")])]
        ),
        "Change 1: The table has no column id."
    );
}

#[test]
fn changes_are_validated_before_any_sql_is_built() {
    let people = table(GridEditDriver::Postgres, "\"people\"");
    let cases = [
        (
            change(K::AddColumn, &[("name", "id"), ("type", "int")]),
            "The table already has a column id.",
        ),
        (
            change(
                K::AddColumn,
                &[("name", "x"), ("type", "int; DROP TABLE people")],
            ),
            "The type \"int; DROP TABLE people\" is not valid.",
        ),
        (
            change(
                K::AddColumn,
                &[
                    ("name", "x"),
                    ("type", "int"),
                    ("default", "1; DROP TABLE people"),
                ],
            ),
            "The default expression cannot contain ;, --, /*, # or a backslash. Its strings and parentheses must close. A $ must be in a string, and a comma in a string or parentheses.",
        ),
        (
            change(
                K::AddColumn,
                &[("name", "x"), ("type", "int, DROP COLUMN name")],
            ),
            "The type \"int, DROP COLUMN name\" is not valid.",
        ),
        (
            change(
                K::AddColumn,
                &[
                    ("name", "x"),
                    ("type", "int"),
                    ("default", "1, DROP COLUMN name"),
                ],
            ),
            "The default expression cannot contain ;, --, /*, # or a backslash. Its strings and parentheses must close. A $ must be in a string, and a comma in a string or parentheses.",
        ),
        (
            change(K::AddColumn, &[("type", "int")]),
            "Enter a value for Name.",
        ),
        (
            change(K::ChangeColumn, &[("column", "name")]),
            "Choose what to change in the column.",
        ),
        (
            change(K::DropColumn, &[("column", "age")]),
            "The table has no column age.",
        ),
        (
            change(
                K::AddForeignKey,
                &[("columns", "id"), ("ref_table", "teams")],
            ),
            "Enter one referenced column for each column.",
        ),
    ];
    for default in [
        "'\\'', DROP COLUMN name, ADD COLUMN z INT DEFAULT '\\''",
        "E'\\'', DROP COLUMN name, ADD COLUMN z INT DEFAULT E'\\''",
        "0 # hidden",
        "\"'\", DROP COLUMN name, ADD COLUMN z INT DEFAULT \"'\"",
        "$$'$$, DROP COLUMN name, ADD COLUMN z text DEFAULT $$'$$",
        "(1",
        "1)",
        "'open",
    ] {
        assert_eq!(
            error(
                &people,
                &[change(
                    K::AddColumn,
                    &[("name", "x"), ("type", "int"), ("default", default)],
                )]
            ),
            "Change 1: The default expression cannot contain ;, --, /*, # or a backslash. Its strings and parentheses must close. A $ must be in a string, and a comma in a string or parentheses.",
            "{default}"
        );
    }
    for (changed, message) in cases {
        assert_eq!(error(&people, &[changed]), format!("Change 1: {message}"));
    }
    assert_eq!(
        plan(
            &people,
            &[change(
                K::AddColumn,
                &[
                    ("name", "price"),
                    ("type", "numeric(10, 2)"),
                    ("default", "coalesce(NULL, 'a, b')"),
                ],
            )]
        ),
        [
            "ALTER TABLE \"people\" ADD COLUMN \"price\" numeric(10, 2) DEFAULT coalesce(NULL, 'a, b')"
        ]
    );
    assert_eq!(
        plan(
            &people,
            &[change(
                K::AddColumn,
                &[
                    ("name", "label"),
                    ("type", "text"),
                    ("default", "'$5, \"a\"'")
                ],
            )]
        ),
        ["ALTER TABLE \"people\" ADD COLUMN \"label\" text DEFAULT '$5, \"a\"'"]
    );
    assert_eq!(error(&people, &[]), "Add one or more changes.");
}

#[test]
fn summaries_name_the_change_and_its_subject() {
    assert_eq!(
        structure_change_summary(&change(K::AddColumn, &[("name", "email")])),
        "Add column email"
    );
    assert_eq!(
        structure_change_summary(&change(
            K::PrimaryKey,
            &[("columns", "id"), ("columns", "name")]
        )),
        "Set primary key id, name"
    );
}

#[test]
fn the_review_says_that_a_dropped_column_loses_its_data() {
    let drop = |column| change(K::DropColumn, &[("column", column)]);
    let add = change(K::AddColumn, &[("name", "email")]);
    assert!(!structure_review(std::slice::from_ref(&add)).deletes_data);
    let StructureReview { note, deletes_data } = structure_review(&[add, drop("active")]);
    assert!(deletes_data);
    assert!(
        note.ends_with(
            "The column active and all its data are deleted. ChoscorDB cannot undo this."
        )
    );
    let note = structure_review(&[drop("active"), drop("age")]).note;
    assert!(note.contains("The columns active, age and all their data are deleted."));
}

#[test]
fn each_field_names_its_input_and_the_table_names_it_offers() {
    let inputs = |kind: StructureChangeKind| {
        kind.fields()
            .iter()
            .map(|field| (field.key, field.kind.input(), field.kind.names()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        inputs(K::DropColumn),
        [("column", "choice", "table_columns")]
    );
    assert_eq!(inputs(K::DropIndex), [("index", "choice", "table_indexes")]);
    assert_eq!(inputs(K::DropKey), [("key", "choice", "table_keys")]);
    assert_eq!(
        inputs(K::AddIndex),
        [
            ("name", "text", ""),
            ("columns", "text", ""),
            ("unique", "flag", "")
        ]
    );
    assert_eq!(inputs(K::AddColumn)[1], ("type", "editable_choice", ""));
    assert_eq!(inputs(K::ChangeColumn)[3], ("nullability", "choice", ""));
}

#[test]
fn add_column_fields_have_short_labels_and_keep_the_full_meaning_in_hints() {
    let fields: Vec<_> = K::AddColumn
        .fields()
        .iter()
        .map(|field| (field.key, field.label, field.hint))
        .collect();
    assert_eq!(
        fields,
        [
            ("name", "Name", ""),
            ("type", "Type", ""),
            ("default", "Default", "Default expression"),
            ("not_null", "Not null", "Require a value (NOT NULL)"),
            ("comment", "Comment", ""),
        ]
    );
}

#[test]
fn each_change_kind_belongs_to_one_structure_pane() {
    let panes: Vec<_> = StructureChangeKind::ALL
        .into_iter()
        .map(|kind| (kind.code(), kind.pane()))
        .collect();
    assert_eq!(
        panes,
        [
            ("add_column", StructurePane::Columns),
            ("change_column", StructurePane::Columns),
            ("drop_column", StructurePane::Columns),
            ("add_index", StructurePane::Indexes),
            ("drop_index", StructurePane::Indexes),
            ("primary_key", StructurePane::Keys),
            ("add_foreign_key", StructurePane::Keys),
            ("drop_key", StructurePane::Keys),
        ]
    );
}

#[test]
fn a_mysql_comment_with_a_backslash_is_refused_because_the_sql_mode_changes_its_meaning() {
    let comment = change(
        K::AddColumn,
        &[("name", "path"), ("type", "text"), ("comment", "C:\\temp")],
    );
    assert_eq!(
        error(
            &table(GridEditDriver::Mysql, "`people`"),
            std::slice::from_ref(&comment)
        ),
        "Change 1: A MySQL column comment cannot contain a backslash."
    );
    assert_eq!(
        plan(&table(GridEditDriver::Postgres, "\"people\""), &[comment]),
        [
            "ALTER TABLE \"people\" ADD COLUMN \"path\" text",
            "COMMENT ON COLUMN \"people\".\"path\" IS 'C:\\temp'",
        ]
    );
}

fn postgres() -> Case {
    table(GridEditDriver::Postgres, "\"public\".\"people\"")
}

fn set(row: StructureGridRow, field: StructureGridField, value: &str) -> StructureGridEdit {
    StructureGridEdit::Set {
        row,
        field,
        value: value.into(),
    }
}

fn column(name: &str) -> StructureGridRow {
    StructureGridRow::Column(name.into())
}

fn edited(
    case: &Case,
    changes: &[StructureChange],
    edits: &[StructureGridEdit],
) -> Vec<StructureChange> {
    edits.iter().fold(changes.to_vec(), |changes, edit| {
        edit_structure_grid(&case.table, &case.rules, &changes, edit).unwrap()
    })
}

fn grid_error(case: &Case, changes: &[StructureChange], edit: &StructureGridEdit) -> String {
    edit_structure_grid(&case.table, &case.rules, changes, edit).unwrap_err()
}

fn line<'a>(lines: &'a [StructureGridLine], row: &StructureGridRow) -> &'a StructureGridLine {
    lines.iter().find(|line| line.row == *row).unwrap()
}

fn pending(line: &StructureGridLine, field: StructureGridField) -> Option<&str> {
    line.cells
        .iter()
        .find(|cell| cell.field == field)
        .and_then(|cell| cell.pending.as_deref())
}

fn unavailable(line: &StructureGridLine, field: StructureGridField) -> Option<&'static str> {
    line.cells
        .iter()
        .find(|cell| cell.field == field)
        .and_then(|cell| cell.unavailable)
}

use StructureGridField as G;

#[test]
fn a_second_grid_edit_of_a_column_merges_into_its_change() {
    let case = postgres();
    let changes = edited(
        &case,
        &[],
        &[
            set(column("name"), G::Type, "text"),
            set(column("name"), G::Type, "varchar(80)"),
        ],
    );
    assert_eq!(
        changes,
        [change(
            K::ChangeColumn,
            &[("column", "name"), ("type", "varchar(80)")]
        )]
    );
    assert_eq!(
        plan(&case, &changes),
        ["ALTER TABLE \"public\".\"people\" ALTER COLUMN \"name\" TYPE varchar(80)"]
    );
    let lines = structure_grid(&case.table, &case.rules, &changes);
    let edited = line(&lines, &column("name"));
    assert_eq!(edited.state, StructureGridState::Changed);
    assert_eq!(pending(edited, G::Type), Some("varchar(80)"));
    assert_eq!(pending(edited, G::Name), None);
    assert_eq!(
        line(&lines, &column("id")).state,
        StructureGridState::Unchanged
    );
}

#[test]
fn a_rename_and_a_type_change_of_one_column_share_one_change() {
    let case = postgres();
    let changes = edited(
        &case,
        &[],
        &[
            set(column("name"), G::Name, "full_name"),
            set(column("name"), G::Type, "text"),
            set(column("name"), G::Nullable, "not_null"),
        ],
    );
    assert_eq!(
        changes,
        [change(
            K::ChangeColumn,
            &[
                ("column", "name"),
                ("name", "full_name"),
                ("nullability", "not_null"),
                ("type", "text"),
            ]
        )]
    );
    assert_eq!(
        plan(&case, &changes),
        [
            "ALTER TABLE \"public\".\"people\" ALTER COLUMN \"name\" TYPE text",
            "ALTER TABLE \"public\".\"people\" ALTER COLUMN \"name\" SET NOT NULL",
            "ALTER TABLE \"public\".\"people\" RENAME COLUMN \"name\" TO \"full_name\"",
        ]
    );
    let lines = structure_grid(&case.table, &case.rules, &changes);
    let renamed = line(&lines, &column("name"));
    assert_eq!(pending(renamed, G::Name), Some("full_name"));
    assert_eq!(pending(renamed, G::Nullable), Some("No"));
}

#[test]
fn a_grid_edit_back_to_the_base_value_removes_the_change() {
    let case = postgres();
    let changes = edited(
        &case,
        &[],
        &[
            set(column("name"), G::Type, "text"),
            set(column("name"), G::Type, "varchar(50)"),
        ],
    );
    assert!(changes.is_empty());
    let lines = structure_grid(&case.table, &case.rules, &changes);
    assert_eq!(
        line(&lines, &column("name")).state,
        StructureGridState::Unchanged
    );
}

#[test]
fn an_empty_default_removes_the_default() {
    let case = postgres();
    let changes = edited(&case, &[], &[set(column("name"), G::Default, "")]);
    assert_eq!(
        plan(&case, &changes),
        ["ALTER TABLE \"public\".\"people\" ALTER COLUMN \"name\" DROP DEFAULT"]
    );
    let lines = structure_grid(&case.table, &case.rules, &changes);
    assert_eq!(pending(line(&lines, &column("name")), G::Default), Some(""));
}

#[test]
fn the_new_row_adds_a_column_and_an_empty_name_removes_it() {
    let case = postgres();
    let changes = edited(&case, &[], &[set(StructureGridRow::New, G::Name, "email")]);
    assert_eq!(changes, [change(K::AddColumn, &[("name", "email")])]);
    let changes = edited(
        &case,
        &changes,
        &[set(StructureGridRow::Added(0), G::Type, "text")],
    );
    assert_eq!(
        plan(&case, &changes),
        ["ALTER TABLE \"public\".\"people\" ADD COLUMN \"email\" text"]
    );
    let lines = structure_grid(&case.table, &case.rules, &changes);
    let rows: Vec<_> = lines
        .iter()
        .map(|line| (line.row.clone(), line.state))
        .collect();
    assert_eq!(
        rows,
        [
            (column("id"), StructureGridState::Unchanged),
            (column("name"), StructureGridState::Unchanged),
            (StructureGridRow::Added(0), StructureGridState::Added),
            (StructureGridRow::New, StructureGridState::Unchanged),
        ]
    );
    assert_eq!(pending(&lines[2], G::Nullable), Some("Yes"));
    let removed = edited(
        &case,
        &changes,
        &[set(StructureGridRow::Added(0), G::Name, "")],
    );
    assert!(removed.is_empty());
    let dropped = edited(
        &case,
        &changes,
        &[StructureGridEdit::Drop(StructureGridRow::Added(0))],
    );
    assert!(dropped.is_empty());
    assert!(edited(&case, &[], &[set(StructureGridRow::New, G::Name, " ")]).is_empty());
}

#[test]
fn dropping_a_column_replaces_its_pending_change_and_blocks_edits() {
    let case = postgres();
    let changes = edited(
        &case,
        &[],
        &[
            set(column("name"), G::Type, "text"),
            StructureGridEdit::Drop(column("name")),
            StructureGridEdit::Drop(column("name")),
        ],
    );
    assert_eq!(changes, [change(K::DropColumn, &[("column", "name")])]);
    let lines = structure_grid(&case.table, &case.rules, &changes);
    let gone = line(&lines, &column("name"));
    assert_eq!(gone.state, StructureGridState::Dropped);
    assert_eq!(
        unavailable(gone, G::Type),
        Some("Restore the column to edit it.")
    );
    assert_eq!(
        grid_error(&case, &changes, &set(column("name"), G::Type, "text")),
        "Restore the column to edit it."
    );
    let restored = edited(
        &case,
        &changes,
        &[StructureGridEdit::Revert(column("name"))],
    );
    assert!(restored.is_empty());
}

#[test]
fn a_grid_edit_keeps_the_other_changes_in_order() {
    let case = postgres();
    let index = change(K::AddIndex, &[("name", "people_id"), ("columns", "id")]);
    let changes = edited(
        &case,
        std::slice::from_ref(&index),
        &[
            set(StructureGridRow::New, G::Name, "email"),
            set(column("id"), G::Name, "person_id"),
            set(StructureGridRow::Added(1), G::Type, "text"),
        ],
    );
    assert_eq!(
        changes,
        [
            index,
            change(K::AddColumn, &[("name", "email"), ("type", "text")]),
            change(K::ChangeColumn, &[("column", "id"), ("name", "person_id")]),
        ]
    );
    assert_eq!(
        grid_error(
            &case,
            &changes,
            &set(StructureGridRow::Added(0), G::Name, "x")
        ),
        "Change 1 does not add a column."
    );
}

#[test]
fn a_limited_driver_allows_only_renames_drops_and_new_columns_without_comments() {
    let case = table(GridEditDriver::Sqlite, "\"main\".\"people\"");
    let lines = structure_grid(&case.table, &case.rules, &[]);
    let existing = line(&lines, &column("name"));
    assert_eq!(unavailable(existing, G::Name), None);
    for field in [G::Type, G::Nullable, G::Default, G::Comment] {
        assert_eq!(unavailable(existing, field), Some("Limited alter reason."));
    }
    assert_eq!(existing.drop_unavailable, None);
    let new_row = line(&lines, &StructureGridRow::New);
    assert_eq!(unavailable(new_row, G::Type), None);
    assert_eq!(
        unavailable(new_row, G::Comment),
        Some("Limited comment reason.")
    );
    assert_eq!(
        grid_error(&case, &[], &set(column("name"), G::Type, "TEXT")),
        "Limited alter reason."
    );
    assert_eq!(
        grid_error(&case, &[], &set(StructureGridRow::New, G::Comment, "note")),
        "Limited comment reason."
    );
    let renamed = edited(&case, &[], &[set(column("name"), G::Name, "label")]);
    assert_eq!(
        plan(&case, &renamed),
        ["ALTER TABLE \"main\".\"people\" RENAME COLUMN \"name\" TO \"label\""]
    );
    let open = postgres();
    let lines = structure_grid(&open.table, &open.rules, &[]);
    assert!(
        line(&lines, &column("id"))
            .cells
            .iter()
            .all(|cell| cell.unavailable.is_none())
    );
}

#[test]
fn grid_fields_name_the_metadata_property_they_edit() {
    let fields: Vec<_> = StructureGridField::ALL
        .into_iter()
        .map(|field| {
            (
                field.code(),
                field.property(),
                StructureGridField::from_code(field.code()),
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("name", "Name", Some(G::Name)),
            ("type", "Type", Some(G::Type)),
            ("nullable", "Nullable", Some(G::Nullable)),
            ("default", "Default", Some(G::Default)),
            ("comment", "Comment", Some(G::Comment)),
        ]
    );
    assert_eq!(G::Nullable.choices(), [("null", "Yes"), ("not_null", "No")]);
    let inputs: Vec<_> = StructureGridField::ALL
        .into_iter()
        .map(StructureGridField::input)
        .collect();
    assert_eq!(
        inputs,
        ["text", "editable_choice", "choice", "text", "text"]
    );
}

#[test]
fn a_grid_edit_refuses_a_missing_column_an_empty_type_and_an_unknown_null_rule() {
    let case = postgres();
    assert_eq!(
        grid_error(&case, &[], &set(column("ghost"), G::Name, "x")),
        "The table has no column ghost."
    );
    assert_eq!(
        grid_error(&case, &[], &set(column("name"), G::Type, " ")),
        "Enter a value for Type."
    );
    assert_eq!(
        grid_error(&case, &[], &set(column("name"), G::Nullable, "maybe")),
        "The NULL rule \"maybe\" is not valid."
    );
}

#[derive(Clone, Copy)]
struct ClickHouseRules;
impl StructureDialect for ClickHouseRules {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::ClickHouse
    }
    fn column_types(&self) -> &'static [&'static str] {
        &["String"]
    }
    fn create_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        (kind == K::AddForeignKey).then_some("No foreign keys.")
    }
    fn rebuild_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        (kind == K::PrimaryKey).then_some("Fixed primary key.")
    }
    fn column_alter_reason(&self) -> Option<&'static str> {
        None
    }
    fn column_comment_reason(&self) -> Option<&'static str> {
        None
    }
}

fn clickhouse(
    new_table: bool,
    columns: &[(&str, &str, bool)],
    changes: &[StructureChange],
) -> Result<Vec<String>, String> {
    let table = StructureTable {
        qualified_name: r#""db"."a\\b""c""#.into(),
        new_table,
        columns: columns
            .iter()
            .map(|(name, data_type, nullable)| StructureColumn {
                name: (*name).into(),
                data_type: (*data_type).into(),
                nullable: *nullable,
            })
            .collect(),
        indexes: vec!["old".into()],
        keys: vec![],
    };
    plan_structure(&table, &ClickHouseRules, changes).map_err(|error| error.to_string())
}

#[test]
fn clickhouse_alters_columns_with_modify_and_wraps_nullable_types() {
    let columns = [
        ("id", "UInt64", false),
        ("tag", "LowCardinality(Nullable(String))", true),
        ("list", "Array(String)", false),
    ];
    let sql = |changes: &[StructureChange]| clickhouse(false, &columns, changes);
    let head = r#"ALTER TABLE "db"."a\\b""c" "#;
    for (changed, expected) in [
        (
            change(
                K::AddColumn,
                &[
                    ("name", r"x\y"),
                    ("type", "Enum8('a b' = -1, 'c' = 2)"),
                    ("default", "'c'"),
                    ("comment", r"it's \ x"),
                ],
            ),
            vec![
                r#"ADD COLUMN "x\\y" Nullable(Enum8('a b' = -1, 'c' = 2)) DEFAULT 'c' COMMENT 'it''s \\ x'"#,
            ],
        ),
        (
            change(
                K::AddColumn,
                &[
                    ("name", "l"),
                    ("type", "Array(Int8)"),
                    ("not_null", "true"),
                    ("default", "[1, 2]"),
                ],
            ),
            vec![r#"ADD COLUMN "l" Array(Int8) DEFAULT [1, 2]"#],
        ),
        (
            change(
                K::ChangeColumn,
                &[
                    ("column", "tag"),
                    ("nullability", "not_null"),
                    ("default", "'x'"),
                    ("comment", "c"),
                    ("name", "label"),
                ],
            ),
            vec![
                r#"MODIFY COLUMN "tag" LowCardinality(String) DEFAULT 'x'"#,
                r#"COMMENT COLUMN "tag" 'c'"#,
                r#"RENAME COLUMN "tag" TO "label""#,
            ],
        ),
        (
            change(
                K::ChangeColumn,
                &[("column", "tag"), ("type", "FixedString(3)")],
            ),
            vec![r#"MODIFY COLUMN "tag" Nullable(FixedString(3))"#],
        ),
        (
            change(K::ChangeColumn, &[("column", "id"), ("default", "7")]),
            vec![r#"MODIFY COLUMN "id" DEFAULT 7"#],
        ),
        (
            change(
                K::ChangeColumn,
                &[("column", "id"), ("drop_default", "true")],
            ),
            vec![r#"MODIFY COLUMN "id" REMOVE DEFAULT"#],
        ),
        (
            change(K::DropColumn, &[("column", "id")]),
            vec![r#"DROP COLUMN "id""#],
        ),
        (
            change(K::AddIndex, &[("name", "i"), ("columns", "id, tag")]),
            vec![r#"ADD INDEX "i" ("id", "tag") TYPE minmax GRANULARITY 1"#],
        ),
        (
            change(K::DropIndex, &[("index", "old")]),
            vec![r#"DROP INDEX "old""#],
        ),
    ] {
        let expected: Vec<String> = expected
            .iter()
            .map(|clause| format!("{head}{clause}"))
            .collect();
        assert_eq!(sql(&[changed]).unwrap(), expected);
    }
    for (changed, message) in [
        (
            change(
                K::ChangeColumn,
                &[("column", "list"), ("nullability", "null")],
            ),
            "ClickHouse cannot store NULL in the type Array. Require a value for the column.",
        ),
        (
            change(
                K::AddColumn,
                &[
                    ("name", "n"),
                    ("type", "Nullable(Int8)"),
                    ("not_null", "true"),
                ],
            ),
            "The type Nullable(Int8) allows NULL. Remove Nullable from the type or allow NULL.",
        ),
        (
            change(
                K::AddColumn,
                &[("name", "n"), ("type", "Int8 CODEC(ZSTD), x Int8")],
            ),
            r#"The type "Int8 CODEC(ZSTD), x Int8" is not valid."#,
        ),
        (
            change(
                K::AddIndex,
                &[("name", "i"), ("columns", "id"), ("unique", "true")],
            ),
            "ClickHouse has no unique indexes.",
        ),
        (
            change(K::PrimaryKey, &[("columns", "id")]),
            "Fixed primary key.",
        ),
    ] {
        assert_eq!(sql(&[changed]).unwrap_err(), format!("Change 1: {message}"));
    }
}

#[test]
fn clickhouse_new_tables_name_the_engine_and_the_sorting_key() {
    let id = change(
        K::AddColumn,
        &[("name", "id"), ("type", "UInt64"), ("not_null", "true")],
    );
    let note = change(K::AddColumn, &[("name", "note"), ("type", "String")]);
    let key = |columns: &str| change(K::PrimaryKey, &[("columns", columns)]);
    let index = change(K::AddIndex, &[("name", "i"), ("columns", "note")]);
    assert_eq!(
        clickhouse(true, &[], &[id.clone(), note.clone(), key("id"), index]).unwrap(),
        [
            r#"CREATE TABLE "db"."a\\b""c" (
  "id" UInt64,
  "note" Nullable(String)
)
ENGINE = MergeTree
ORDER BY ("id")"#,
            r#"ALTER TABLE "db"."a\\b""c" ADD INDEX "i" ("note") TYPE minmax GRANULARITY 1"#,
        ]
    );
    assert!(
        clickhouse(true, &[], std::slice::from_ref(&id)).unwrap()[0]
            .ends_with("ENGINE = MergeTree\nORDER BY tuple()")
    );
    assert_eq!(
        clickhouse(true, &[], &[id.clone(), note, key("id, note")]).unwrap_err(),
        "Change 3: The primary key column note allows NULL. Require a value for it."
    );
    let foreign = change(
        K::AddForeignKey,
        &[("columns", "id"), ("ref_table", "t"), ("ref_columns", "id")],
    );
    assert_eq!(
        clickhouse(true, &[], &[id, foreign]).unwrap_err(),
        "Change 2: No foreign keys."
    );
}
