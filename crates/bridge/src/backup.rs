use crate::{BridgeEngine, ffi, pack, submit, unpack};
use choscordb_core::{BackupDirection, BackupFamily, BackupRequest};

fn direction(restore: bool) -> BackupDirection {
    if restore {
        BackupDirection::Restore
    } else {
        BackupDirection::Backup
    }
}

pub fn backup_form(driver: &str, restore: bool) -> ffi::BackupFormDto {
    let direction = direction(restore);
    let Some(family) = BackupFamily::from_driver(driver) else {
        return ffi::BackupFormDto {
            options: Vec::new(),
            unavailable: "This driver does not support backup and restore.".into(),
            uses_tool: false,
            only_adds: false,
            notes: Vec::new(),
        };
    };
    ffi::BackupFormDto {
        options: family
            .options(direction)
            .iter()
            .map(|option| ffi::BackupOptionDto {
                code: option.code.into(),
                label: option.label.into(),
                default_on: option.default,
            })
            .collect(),
        unavailable: String::new(),
        uses_tool: family.uses_tool(),
        only_adds: family.only_adds(),
        notes: family
            .notes(direction)
            .into_iter()
            .map(Into::into)
            .collect(),
    }
}

pub fn start_backup(
    engine: &mut BridgeEngine,
    connection: u64,
    request: &ffi::BackupRequestDto,
) -> ffi::Submit {
    let planned = BackupRequest::new(
        direction(request.restore),
        &request.file,
        &request.tool_folder,
        &request.options,
    );
    submit(engine, |e| {
        e.start_backup(unpack(connection), planned?)
            .map(pack)
            .map_err(|error| error.to_string())
    })
}

pub fn backup_presentation(
    state: ffi::ExportStateDto,
    detail: &str,
    restore: bool,
) -> ffi::PresentationDto {
    crate::screen_state::transfer_presentation(state, |state| {
        choscordb_core::export_machine::present_backup(state, detail, direction(restore))
    })
}
