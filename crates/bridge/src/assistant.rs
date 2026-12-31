use crate::{BridgeEngine, ffi, submit_open};
use choscordb_core::{ASSISTANT_ENDPOINT_FILE, AssistantNotice, AssistantPreferences};
use std::borrow::Cow;
use std::path::Path;

const ARGUMENT: &str = "--assistant";
const FAILED: i32 = 1;

pub fn assistant_exit_code(platform_default: &str) -> i32 {
    if std::env::args_os()
        .nth(1)
        .is_none_or(|first| first != ARGUMENT)
    {
        return -1;
    }
    let folder = crate::data_directory::application_data_directory(platform_default);
    let outcome = if folder.error.is_empty() {
        choscordb_assistant::relay(
            &Path::new(&folder.path).join(ASSISTANT_ENDPOINT_FILE),
            std::io::stdin(),
            std::io::stdout(),
        )
        .map_err(|error| error.to_string())
    } else {
        Err(folder.error)
    };
    match outcome {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            FAILED
        }
    }
}

fn quoted(path: &str, windows: bool) -> Cow<'_, str> {
    let plain = |character: char| {
        character.is_ascii_alphanumeric()
            || matches!(character, '/' | '.' | '-' | '_')
            || (windows && matches!(character, '\\' | ':'))
    };
    if !path.is_empty() && path.chars().all(plain) {
        Cow::Borrowed(path)
    } else if windows {
        Cow::Owned(format!("\"{path}\""))
    } else {
        Cow::Owned(format!("'{}'", path.replace('\'', r"'\''")))
    }
}

fn setup(program: &str, windows: bool) -> ffi::AssistantSetupDto {
    let configuration = serde_json::json!({
        "mcpServers": {"choscordb": {"command": program, "args": [ARGUMENT]}}
    });
    ffi::AssistantSetupDto {
        claude_code: format!(
            "claude mcp add --scope user choscordb -- {} {ARGUMENT}",
            quoted(program, windows)
        ),
        configuration: format!("{configuration:#}"),
    }
}

pub fn assistant_setup(program: &str) -> ffi::AssistantSetupDto {
    let image = std::env::var("APPIMAGE").unwrap_or_default();
    setup(
        if image.is_empty() { program } else { &image },
        cfg!(windows),
    )
}

pub fn assistant_preferences_get(engine: &mut BridgeEngine, token: u64) -> ffi::Submit {
    submit_open(engine, |e| {
        e.assistant_preferences_get(token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

pub fn assistant_preferences_set(
    engine: &mut BridgeEngine,
    enabled: bool,
    token: u64,
) -> ffi::Submit {
    submit_open(engine, |e| {
        e.assistant_preferences_set(AssistantPreferences { enabled }, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

pub fn assistant_answer(engine: &mut BridgeEngine, question: u64, approve: bool) -> bool {
    engine
        .engine
        .as_ref()
        .is_some_and(|engine| engine.assistant_answer(question, approve).is_ok())
}

pub(crate) fn notice(event: &mut ffi::BridgeEvent, notice: AssistantNotice) -> &'static str {
    match notice {
        AssistantNotice::Preferences {
            request_token,
            preferences,
        } => {
            event.request_token = request_token;
            event.assistant_enabled = preferences.enabled;
            "assistant_preferences"
        }
        AssistantNotice::Asked(asked) => {
            event.assistant_question = question(asked);
            "assistant_question"
        }
        AssistantNotice::Closed(question) => {
            event.assistant_question.question = question;
            "assistant_question_closed"
        }
        AssistantNotice::Stopped(error) => {
            crate::convert::error(event, error);
            "assistant_stopped"
        }
    }
}

fn question(value: choscordb_core::AssistantQuestion) -> ffi::AssistantQuestionDto {
    ffi::AssistantQuestionDto {
        question: value.question,
        title: value.title,
        reason: value.reason,
        sql: value.sql,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_command_keeps_the_path_as_one_argument() {
        for (path, windows, shown) in [
            ("/usr/bin/choscordb", false, "/usr/bin/choscordb"),
            (
                "/Applications/Choscor DB.app/Contents/MacOS/ChoscorDB",
                false,
                "'/Applications/Choscor DB.app/Contents/MacOS/ChoscorDB'",
            ),
            (
                "/home/o'neil/$(id)/db",
                false,
                r"'/home/o'\''neil/$(id)/db'",
            ),
            (r"C:\Apps\choscordb.exe", true, r"C:\Apps\choscordb.exe"),
            (
                r"C:\Program Files\choscordb.exe",
                true,
                "\"C:\\Program Files\\choscordb.exe\"",
            ),
        ] {
            let dto = setup(path, windows);
            assert_eq!(
                dto.claude_code,
                format!("claude mcp add --scope user choscordb -- {shown} --assistant")
            );
            let json: serde_json::Value = serde_json::from_str(&dto.configuration).unwrap();
            assert_eq!(json["mcpServers"]["choscordb"]["command"], path);
        }
    }
}
