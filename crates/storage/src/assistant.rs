use crate::{Result, Storage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistantAccess {
    #[default]
    Off,
    ReadOnly,
    AskBeforeChanges,
}

impl AssistantAccess {
    pub const ALL: [Self; 3] = [Self::Off, Self::ReadOnly, Self::AskBeforeChanges];
    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ReadOnly => "read_only",
            Self::AskBeforeChanges => "ask_before_changes",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "No access",
            Self::ReadOnly => "Read data",
            Self::AskBeforeChanges => "Read data, and ask me before each change",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantPreferences {
    pub enabled: bool,
}

const KEY: &str = "assistant_preferences";

impl Storage {
    pub fn assistant_preferences(&self) -> Result<AssistantPreferences> {
        Ok(self.setting(KEY)?.unwrap_or_default())
    }
    pub fn set_assistant_preferences(&mut self, value: AssistantPreferences) -> Result<()> {
        self.db.execute(
            "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            rusqlite::params![KEY, serde_json::to_string(&value)?],
        )?;
        Ok(())
    }
}
