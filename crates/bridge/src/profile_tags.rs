use crate::ffi;
use choscordb_core::{
    AssistantAccess, ConnectionColor, ConnectionEnvironment, ConnectionProfile, ConnectionTags,
    ConnectionTone, ExecutionGate, MAX_ENVIRONMENT_LABEL_BYTES, SafetyLevel,
};

pub(crate) fn parsed<T: Default>(
    text: &str,
    parse: fn(&str) -> Option<T>,
    field: &str,
) -> Result<T, String> {
    if text.is_empty() {
        return Ok(T::default());
    }
    parse(text).ok_or_else(|| format!("Unknown {field}"))
}

pub(crate) struct ParsedTags {
    pub environment: ConnectionEnvironment,
    pub environment_label: Option<String>,
    pub color: ConnectionColor,
    pub safety: SafetyLevel,
    pub assistant: AssistantAccess,
}

pub(crate) fn parse(dto: &ffi::ProfileDto) -> Result<ParsedTags, String> {
    let label = &dto.environment_label;
    Ok(ParsedTags {
        environment_label: (!label.is_empty()).then(|| label.clone()),
        environment: parsed(
            &dto.environment,
            ConnectionEnvironment::from_code,
            "environment",
        )?,
        color: parsed(&dto.color, ConnectionColor::from_code, "connection color")?,
        safety: parsed(&dto.safety, SafetyLevel::from_code, "safety level")?,
        assistant: parsed(
            &dto.assistant,
            AssistantAccess::from_code,
            "assistant access",
        )?,
    })
}

pub(crate) fn fill_defaults(dto: &mut ffi::ProfileDto) {
    if dto.environment.is_empty() {
        dto.environment = ConnectionEnvironment::default().code().into();
    }
    if dto.color.is_empty() {
        dto.color = ConnectionColor::default().code().into();
    }
    if dto.safety.is_empty() {
        dto.safety = SafetyLevel::default().code().into();
    }
    if dto.assistant.is_empty() {
        dto.assistant = AssistantAccess::default().code().into();
    }
}

pub(crate) fn tone_code(tone: Option<ConnectionTone>) -> &'static str {
    match tone {
        None => "",
        Some(ConnectionTone::Neutral) => "neutral",
        Some(ConnectionTone::Brand) => "brand",
        Some(ConnectionTone::Success) => "success",
        Some(ConnectionTone::Warning) => "warning",
        Some(ConnectionTone::Danger) => "danger",
    }
}

pub(crate) fn fill(dto: &mut ffi::ProfileDto, profile: &ConnectionProfile) {
    dto.environment = profile.environment.code().into();
    dto.environment_label = profile.environment_label.clone().unwrap_or_default();
    dto.color = profile.color.code().into();
    dto.safety = profile.safety.code().into();
    dto.assistant = profile.assistant.code().into();
    let fields = tag_fields(profile.tags());
    (dto.tone, dto.tag_label, dto.chip_label) = fields;
}

pub(crate) fn refresh(dto: &mut ffi::ProfileDto) {
    let environment = parsed(
        &dto.environment,
        ConnectionEnvironment::from_code,
        "environment",
    );
    let color = parsed(&dto.color, ConnectionColor::from_code, "connection color");
    let (Ok(environment), Ok(color)) = (environment, color) else {
        dto.tone.clear();
        dto.tag_label.clear();
        dto.chip_label.clear();
        return;
    };
    let tags = ConnectionTags {
        name: &dto.name,
        environment,
        environment_label: (!dto.environment_label.is_empty())
            .then_some(dto.environment_label.as_str()),
        color,
    };
    let fields = tag_fields(tags);
    (dto.tone, dto.tag_label, dto.chip_label) = fields;
}

fn tag_fields(tags: ConnectionTags<'_>) -> (String, String, String) {
    (
        tone_code(tags.tone()).into(),
        tags.tag_label().unwrap_or_default(),
        tags.chip_label().unwrap_or_default(),
    )
}

fn choices<T: Copy>(
    all: &[T],
    code: fn(T) -> &'static str,
    label: fn(T) -> &'static str,
) -> Vec<ffi::ProfileChoiceDto> {
    all.iter()
        .map(|value| ffi::ProfileChoiceDto {
            code: code(*value).into(),
            label: label(*value).into(),
        })
        .collect()
}

pub fn profile_tag_options() -> ffi::ProfileTagOptionsDto {
    ffi::ProfileTagOptionsDto {
        environments: choices(
            &ConnectionEnvironment::ALL,
            ConnectionEnvironment::code,
            ConnectionEnvironment::label,
        ),
        colors: choices(
            &ConnectionColor::ALL,
            ConnectionColor::code,
            ConnectionColor::label,
        ),
        safety_levels: choices(&SafetyLevel::ALL, SafetyLevel::code, SafetyLevel::label),
        safety_names: choices(&SafetyLevel::ALL, SafetyLevel::code, SafetyLevel::name),
        assistant_access: choices(
            &AssistantAccess::ALL,
            AssistantAccess::code,
            AssistantAccess::label,
        ),
        labelled_environment: ConnectionEnvironment::Custom.code().into(),
        session_safety: SafetyLevel::ALL
            .into_iter()
            .map(|level| ffi::SessionSafetyDto {
                code: level.code().into(),
                unavailable: level.session_unavailable().unwrap_or("").into(),
                locks_session: level.locks_session(),
            })
            .collect(),
        max_environment_label_bytes: MAX_ENVIRONMENT_LABEL_BYTES as u32,
    }
}

struct GateTexts {
    title: &'static str,
    destructive: &'static str,
    accept: &'static str,
    rejected: &'static str,
}

const STATEMENT_GATE: GateTexts = GateTexts {
    title: "Run statement?",
    destructive: "This statement can change or delete data.",
    accept: "Run statement",
    rejected: "This connection is read-only. The statement can change data.",
};

const SQL_FILE_GATE: GateTexts = GateTexts {
    title: "Run SQL file?",
    destructive: "The statements in this file can change or delete data.",
    accept: "Run SQL file",
    rejected: "This connection is read-only. The SQL file can change data.",
};

const BACKUP_GATE: GateTexts = GateTexts {
    title: "Back up database?",
    accept: "Back up",
    ..STATEMENT_GATE
};

const RESTORE_GATE: GateTexts = GateTexts {
    title: "Restore database?",
    destructive: "The restore can replace or delete the data that this database has now.",
    accept: "Restore",
    rejected: "This connection is read-only. A restore can change data.",
};

const RESTORE_NEW_GATE: GateTexts = GateTexts {
    destructive: "The restore creates objects and rows in this database. It does not change the objects that exist.",
    ..RESTORE_GATE
};

const MIGRATION_GATE: GateTexts = GateTexts {
    title: "Copy data?",
    destructive: "The copy adds new data to the target database.",
    accept: "Copy data",
    rejected: "The target connection is read-only. A copy adds new data.",
};

pub fn sql_execution_gate(
    safety: &str,
    reads_only: bool,
    destructive: bool,
    unknown_word: &str,
    connection: &str,
) -> ffi::SqlGateDto {
    let mut gate = gate(safety, reads_only, destructive, &STATEMENT_GATE);
    if gate.decision == "confirm" && destructive {
        gate.message = format!(
            "This statement can change or delete data in {connection}. ChoscorDB cannot undo it."
        );
    }
    if gate.decision == "confirm" && !unknown_word.is_empty() {
        gate.message = format!(
            "ChoscorDB does not know a statement that starts with {unknown_word}. Check the spelling. If you run it, it can change or delete data."
        );
    }
    gate
}

pub fn job_gate(safety: &str, job: ffi::GatedJobDto) -> ffi::SqlGateDto {
    match job {
        ffi::GatedJobDto::Backup => gate(safety, true, false, &BACKUP_GATE),
        ffi::GatedJobDto::Migration => gate(safety, false, false, &MIGRATION_GATE),
        ffi::GatedJobDto::Restore => gate(safety, false, true, &RESTORE_GATE),
        ffi::GatedJobDto::RestoreNew => gate(safety, false, true, &RESTORE_NEW_GATE),
        _ => gate(safety, false, true, &SQL_FILE_GATE),
    }
}

fn gate(safety: &str, reads_only: bool, destructive: bool, texts: &GateTexts) -> ffi::SqlGateDto {
    let level = match parsed(safety, SafetyLevel::from_code, "safety level") {
        Ok(level) => level,
        Err(message) => {
            return ffi::SqlGateDto {
                decision: "reject".into(),
                message,
                ..Default::default()
            };
        }
    };
    match level.gate(reads_only, destructive) {
        ExecutionGate::Run => ffi::SqlGateDto {
            decision: "run".into(),
            ..Default::default()
        },
        ExecutionGate::Confirm => ffi::SqlGateDto {
            decision: "confirm".into(),
            title: texts.title.into(),
            message: if destructive {
                texts.destructive
            } else {
                "This connection asks for confirmation before each statement."
            }
            .into(),
            accept: texts.accept.into(),
        },
        ExecutionGate::Reject => ffi::SqlGateDto {
            decision: "reject".into(),
            message: texts.rejected.into(),
            ..Default::default()
        },
    }
}
