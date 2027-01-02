use crate::{Result, Storage, StorageError};
use serde::{Deserialize, Serialize};
pub const EDITOR_PREFERENCES_VERSION: u32 = 2;
const RETIRED_V1_COMMANDS: [&str; 2] = ["commit", "rollback"];
pub const DEFAULT_EDITOR_FONT_SIZE: u16 = 13;
pub const MIN_EDITOR_FONT_SIZE: u16 = 8;
pub const MAX_EDITOR_FONT_SIZE: u16 = 48;
pub const MAX_FONT_FAMILY_BYTES: usize = 256;
pub const MAX_SHORTCUT_SEQUENCE_BYTES: usize = 128;
pub const DEFAULT_FORMAT_INDENT: u8 = 2;
pub const MIN_FORMAT_INDENT: u8 = 1;
pub const MAX_FORMAT_INDENT: u8 = 8;
macro_rules! shortcut_commands {
    ($($(#[$attribute:meta])* $command:ident => $id:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum ShortcutCommand {
            $(#[serde(rename = $id)] $(#[$attribute])* $command,)*
        }
        impl ShortcutCommand {
            pub const ALL: [Self; [$($id),*].len()] = [$(Self::$command),*];
            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$command => $id,)*
                }
            }
        }
    };
}
shortcut_commands! {
    NewQuery => "new_query",
    #[serde(alias = "choscor_d_b_file")]
    ChoscorDBFile => "open_sql_file",
    SaveSqlFile => "save_sql_file",
    Undo => "undo",
    Redo => "redo",
    Cut => "cut",
    Copy => "copy",
    Paste => "paste",
    Find => "find",
    Replace => "replace",
    FindNext => "find_next",
    FindPrevious => "find_previous",
    RunStatement => "run_statement",
    RunAll => "run_all",
    CancelQuery => "cancel_query",
    GridAddRow => "grid_add_row",
    GridDuplicateRow => "grid_duplicate_row",
    GridDeleteRows => "grid_delete_rows",
    GridRestoreRows => "grid_restore_rows",
    GridSetNull => "grid_set_null",
    GridEditCell => "grid_edit_cell",
    GridApplyEdits => "grid_apply_edits",
    GridDiscardEdits => "grid_discard_edits",
    CloseTab => "close_tab",
    EditorTabs => "editor_tabs",
    MinimizeWindow => "minimize_window",
    Refresh => "refresh",
    ToggleSidebar => "toggle_sidebar",
    FormatSql => "format_sql",
    MinifySql => "minify_sql",
    ToggleLineComment => "toggle_line_comment",
    ToggleBlockComment => "toggle_block_comment",
    GridChooseColumns => "grid_choose_columns",
    SwitchDatabase => "switch_database",
    GridUndo => "grid_undo",
    GridRedo => "grid_redo",
    SelectAll => "select_all",
    QuickSearch => "quick_search",
    ExplainStatement => "explain_statement",
    RunSqlFile => "run_sql_file",
    SearchData => "search_data",
    BackupDatabase => "backup_database",
    RestoreDatabase => "restore_database",
    ManageDatabases => "manage_databases",
    SwitchConnection => "switch_connection",
    ReloadTab => "reload_tab",
    PreviousPane => "previous_pane",
    NextPane => "next_pane",
    PreviousPage => "previous_page",
    NextPage => "next_page",
    ExportResult => "export_result",
    ToggleResults => "toggle_results",
    GridPasteCells => "grid_paste_cells",
    GridRowPanel => "grid_row_panel",
    NextTab => "next_tab",
    PreviousTab => "previous_tab",
    ToggleFullScreen => "toggle_full_screen",
    OpenHelp => "open_help",
    PreviousArea => "previous_area",
    NextArea => "next_area",
    OpenDataFile => "open_data_file",
    SelectTab1 => "select_tab_1",
    SelectTab2 => "select_tab_2",
    SelectTab3 => "select_tab_3",
    SelectTab4 => "select_tab_4",
    SelectTab5 => "select_tab_5",
    SelectTab6 => "select_tab_6",
    SelectTab7 => "select_tab_7",
    SelectTab8 => "select_tab_8",
    SelectTab9 => "select_tab_9",
    SelectNextOccurrence => "select_next_occurrence",
    SelectAllOccurrences => "select_all_occurrences",
    AddCursorAbove => "add_cursor_above",
    AddCursorBelow => "add_cursor_below",
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortcutOverride {
    pub command: ShortcutCommand,
    pub sequence: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutDefault {
    pub command: String,
    pub sequence: String,
    pub group: u8,
}
pub fn shortcut_blocks_typing(sequence: &str) -> Option<&'static str> {
    let first = sequence.split(',').next().unwrap_or_default().trim();
    let lower = first.to_lowercase();
    let function_key = lower
        .rsplit('+')
        .next()
        .and_then(|key| key.strip_prefix('f'))
        .is_some_and(|number| number.parse::<u8>().is_ok());
    let commanded = ["ctrl+", "alt+", "meta+"]
        .iter()
        .any(|modifier| lower.contains(modifier));
    (!first.is_empty() && !function_key && !commanded).then_some(
        "This key types or moves in the editor. Add Ctrl, Alt or Command, or use a function key.",
    )
}
pub fn displaced_shortcut_defaults(
    defaults: &[ShortcutDefault],
    custom: &[(String, String)],
) -> Vec<String> {
    let taken: std::collections::HashSet<(u8, String)> = custom
        .iter()
        .filter(|(_, sequence)| !sequence.is_empty())
        .filter_map(|(command, sequence)| {
            let owner = defaults.iter().find(|entry| entry.command == *command)?;
            Some((owner.group, sequence.to_lowercase()))
        })
        .collect();
    defaults
        .iter()
        .filter(|entry| !custom.iter().any(|(command, _)| *command == entry.command))
        .filter(|entry| taken.contains(&(entry.group, entry.sequence.to_lowercase())))
        .map(|entry| entry.command.clone())
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorPreferences {
    pub version: u32,
    pub font_family: Option<String>,
    pub font_size: u16,
    pub shortcuts: Vec<ShortcutOverride>,
    #[serde(default = "default_format_indent")]
    pub format_indent: u8,
    #[serde(default = "default_uppercase_keywords")]
    pub format_uppercase_keywords: bool,
}
fn default_format_indent() -> u8 {
    DEFAULT_FORMAT_INDENT
}
fn default_uppercase_keywords() -> bool {
    true
}
impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            version: EDITOR_PREFERENCES_VERSION,
            font_family: None,
            font_size: DEFAULT_EDITOR_FONT_SIZE,
            shortcuts: Vec::new(),
            format_indent: DEFAULT_FORMAT_INDENT,
            format_uppercase_keywords: default_uppercase_keywords(),
        }
    }
}
impl EditorPreferences {
    pub fn validate(&self) -> Result<()> {
        if self.version != EDITOR_PREFERENCES_VERSION
            || !(MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(&self.font_size)
            || !(MIN_FORMAT_INDENT..=MAX_FORMAT_INDENT).contains(&self.format_indent)
        {
            return Err(StorageError::InvalidPreferences);
        }
        if self.shortcuts.len() > ShortcutCommand::ALL.len()
            || self
                .font_family
                .as_ref()
                .is_some_and(|s| s.len() > MAX_FONT_FAMILY_BYTES)
        {
            return Err(StorageError::ResourceLimit);
        }
        if self.font_family.as_ref().is_some_and(|s| s.contains('\0')) {
            return Err(StorageError::InvalidPreferences);
        }
        let mut commands = std::collections::HashSet::new();
        for item in &self.shortcuts {
            if item.sequence.len() > MAX_SHORTCUT_SEQUENCE_BYTES {
                return Err(StorageError::ResourceLimit);
            }
            if item.sequence.contains('\0') || !commands.insert(item.command) {
                return Err(StorageError::InvalidPreferences);
            }
        }
        Ok(())
    }
}
impl Storage {
    pub fn editor_preferences(&self) -> Result<EditorPreferences> {
        let Some(mut stored) = self.setting::<serde_json::Value>("editor_preferences")? else {
            return Ok(EditorPreferences::default());
        };
        let migrate = stored.get("version") == Some(&serde_json::Value::from(1));
        if migrate {
            migrate_version_one(&mut stored)?;
        }
        let preferences: EditorPreferences = serde_json::from_value(stored)?;
        preferences.validate()?;
        if migrate {
            match self.write_editor_preferences(&preferences) {
                Err(error) if error.is_unwritable() => {}
                result => result?,
            }
        }
        Ok(preferences)
    }
    pub fn set_editor_preferences(&mut self, preferences: &EditorPreferences) -> Result<()> {
        preferences.validate()?;
        self.write_editor_preferences(preferences)
    }
    fn write_editor_preferences(&self, preferences: &EditorPreferences) -> Result<()> {
        let encoded = serde_json::to_string(preferences)?;
        self.db.execute("INSERT INTO settings(key,value) VALUES ('editor_preferences',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[encoded])?;
        Ok(())
    }
}

fn migrate_version_one(stored: &mut serde_json::Value) -> Result<()> {
    let shortcuts = stored
        .get_mut("shortcuts")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(StorageError::InvalidPreferences)?;
    shortcuts.retain(|item| {
        !item
            .get("command")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|command| RETIRED_V1_COMMANDS.contains(&command))
    });
    stored["version"] = EDITOR_PREFERENCES_VERSION.into();
    Ok(())
}
