use crate::{BridgeEngine, ffi, submit_open};
use choscordb_core::{EditorPreferences, ShortcutCommand, ShortcutOverride};
pub(crate) fn dto(value: EditorPreferences) -> ffi::EditorPreferencesDto {
    ffi::EditorPreferencesDto {
        version: value.version,
        font_family: value.font_family.unwrap_or_default(),
        font_size: value.font_size,
        format_indent: value.format_indent,
        format_uppercase_keywords: value.format_uppercase_keywords,
        shortcuts: value
            .shortcuts
            .into_iter()
            .map(|s| ffi::ShortcutOverrideDto {
                command: s.command.id().into(),
                sequence: s.sequence,
            })
            .collect(),
    }
}
pub fn editor_preferences_get(engine: &mut BridgeEngine, token: u64) -> ffi::Submit {
    submit_open(engine, |e| {
        e.editor_preferences_get(token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
pub fn editor_preferences_set(
    engine: &mut BridgeEngine,
    value: ffi::EditorPreferencesDto,
    token: u64,
) -> ffi::Submit {
    submit_open(engine, |e| {
        if value.shortcuts.len() > ShortcutCommand::ALL.len() {
            return Err("Too many shortcuts".into());
        }
        let mut shortcuts = Vec::with_capacity(value.shortcuts.len());
        for s in value.shortcuts {
            let command = ShortcutCommand::ALL
                .into_iter()
                .find(|c| c.id() == s.command)
                .ok_or_else(|| "Unknown shortcut command".to_string())?;
            shortcuts.push(ShortcutOverride {
                command,
                sequence: s.sequence,
            });
        }
        e.editor_preferences_set(
            EditorPreferences {
                version: value.version,
                font_family: (!value.font_family.is_empty()).then_some(value.font_family),
                font_size: value.font_size,
                shortcuts,
                format_indent: value.format_indent,
                format_uppercase_keywords: value.format_uppercase_keywords,
            },
            token,
        )
        .map(|()| token)
        .map_err(|e| e.to_string())
    })
}
pub fn shortcut_blocks_typing(sequence: &str) -> String {
    choscordb_core::shortcut_blocks_typing(sequence)
        .unwrap_or_default()
        .into()
}
pub fn displaced_shortcut_defaults(
    defaults: Vec<ffi::ShortcutDefaultDto>,
    custom: Vec<ffi::ShortcutOverrideDto>,
) -> Vec<String> {
    let defaults: Vec<_> = defaults
        .into_iter()
        .map(|entry| choscordb_core::ShortcutDefault {
            command: entry.command,
            sequence: entry.sequence,
            group: entry.group,
        })
        .collect();
    let custom: Vec<_> = custom
        .into_iter()
        .map(|entry| (entry.command, entry.sequence))
        .collect();
    choscordb_core::displaced_shortcut_defaults(&defaults, &custom)
}
pub fn editor_preference_limits() -> ffi::EditorPreferenceLimitsDto {
    ffi::EditorPreferenceLimitsDto {
        version: choscordb_core::EDITOR_PREFERENCES_VERSION,
        default_font_size: choscordb_core::DEFAULT_EDITOR_FONT_SIZE,
        min_font_size: choscordb_core::MIN_EDITOR_FONT_SIZE,
        max_font_size: choscordb_core::MAX_EDITOR_FONT_SIZE,
        default_format_indent: choscordb_core::DEFAULT_FORMAT_INDENT,
        min_format_indent: choscordb_core::MIN_FORMAT_INDENT,
        max_format_indent: choscordb_core::MAX_FORMAT_INDENT,
    }
}
