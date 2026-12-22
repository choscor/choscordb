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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutCommand {
    NewQuery,
    ChoscorDBFile,
    SaveSqlFile,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    Replace,
    FindNext,
    FindPrevious,
    RunStatement,
    RunAll,
    CancelQuery,
    GridAddRow,
    GridDuplicateRow,
    GridDeleteRows,
    GridRestoreRows,
    GridSetNull,
    GridEditCell,
    GridApplyEdits,
    GridDiscardEdits,
    CloseTab,
    EditorTabs,
    MinimizeWindow,
    Refresh,
    ToggleSidebar,
    FormatSql,
    MinifySql,
    ToggleLineComment,
    ToggleBlockComment,
    GridChooseColumns,
    SwitchDatabase,
    GridUndo,
    GridRedo,
    SelectAll,
    QuickSearch,
    ExplainStatement,
    RunSqlFile,
    BackupDatabase,
    RestoreDatabase,
    ManageDatabases,
    SwitchConnection,
    ReloadTab,
    PreviousPane,
    NextPane,
    PreviousPage,
    NextPage,
    ExportResult,
    ToggleResults,
    GridPasteCells,
    NextTab,
    PreviousTab,
    ToggleFullScreen,
    OpenHelp,
    #[serde(rename = "select_tab_1")]
    SelectTab1,
    #[serde(rename = "select_tab_2")]
    SelectTab2,
    #[serde(rename = "select_tab_3")]
    SelectTab3,
    #[serde(rename = "select_tab_4")]
    SelectTab4,
    #[serde(rename = "select_tab_5")]
    SelectTab5,
    #[serde(rename = "select_tab_6")]
    SelectTab6,
    #[serde(rename = "select_tab_7")]
    SelectTab7,
    #[serde(rename = "select_tab_8")]
    SelectTab8,
    #[serde(rename = "select_tab_9")]
    SelectTab9,
}
impl ShortcutCommand {
    pub const ALL: [Self; 65] = [
        Self::NewQuery,
        Self::ChoscorDBFile,
        Self::SaveSqlFile,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Find,
        Self::Replace,
        Self::FindNext,
        Self::FindPrevious,
        Self::RunStatement,
        Self::RunAll,
        Self::CancelQuery,
        Self::GridAddRow,
        Self::GridDuplicateRow,
        Self::GridDeleteRows,
        Self::GridRestoreRows,
        Self::GridSetNull,
        Self::GridEditCell,
        Self::GridApplyEdits,
        Self::GridDiscardEdits,
        Self::CloseTab,
        Self::EditorTabs,
        Self::MinimizeWindow,
        Self::Refresh,
        Self::ToggleSidebar,
        Self::FormatSql,
        Self::MinifySql,
        Self::ToggleLineComment,
        Self::ToggleBlockComment,
        Self::GridChooseColumns,
        Self::SwitchDatabase,
        Self::GridUndo,
        Self::GridRedo,
        Self::SelectAll,
        Self::QuickSearch,
        Self::ExplainStatement,
        Self::RunSqlFile,
        Self::BackupDatabase,
        Self::RestoreDatabase,
        Self::ManageDatabases,
        Self::SwitchConnection,
        Self::ReloadTab,
        Self::PreviousPane,
        Self::NextPane,
        Self::PreviousPage,
        Self::NextPage,
        Self::ExportResult,
        Self::ToggleResults,
        Self::GridPasteCells,
        Self::NextTab,
        Self::PreviousTab,
        Self::ToggleFullScreen,
        Self::OpenHelp,
        Self::SelectTab1,
        Self::SelectTab2,
        Self::SelectTab3,
        Self::SelectTab4,
        Self::SelectTab5,
        Self::SelectTab6,
        Self::SelectTab7,
        Self::SelectTab8,
        Self::SelectTab9,
    ];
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
