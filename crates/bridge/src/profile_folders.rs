use crate::{BridgeEngine, ffi, submit};
use choscordb_core::{FolderChange, ProfileFolder};

pub fn profile_folder_name_error(
    folders: Vec<ffi::ProfileFolderDto>,
    id: &str,
    name: &str,
) -> String {
    let folders: Vec<_> = folders
        .into_iter()
        .map(|folder| ProfileFolder {
            id: folder.id,
            name: folder.name,
            collapsed: folder.collapsed,
        })
        .collect();
    choscordb_core::profile_folder_name_error(&folders, id, name).unwrap_or_default()
}

fn given(id: &str) -> Option<String> {
    (!id.is_empty()).then(|| id.into())
}

fn change(engine: &mut BridgeEngine, change: FolderChange, token: u64) -> ffi::Submit {
    submit(engine, |engine| {
        engine
            .profile_change_folder(change, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

pub fn profile_folder_save(
    engine: &mut BridgeEngine,
    id: &str,
    name: &str,
    profile: &str,
    token: u64,
) -> ffi::Submit {
    let save = FolderChange::Save {
        id: given(id),
        name: name.into(),
        profile: given(profile),
    };
    change(engine, save, token)
}

pub fn profile_folder_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> ffi::Submit {
    change(engine, FolderChange::Delete(id.into()), token)
}

pub fn profile_folder_collapse(
    engine: &mut BridgeEngine,
    id: &str,
    collapsed: bool,
    token: u64,
) -> ffi::Submit {
    let collapse = FolderChange::Collapse {
        id: id.into(),
        collapsed,
    };
    change(engine, collapse, token)
}

pub fn profile_folder_move(
    engine: &mut BridgeEngine,
    profile: &str,
    folder: &str,
    token: u64,
) -> ffi::Submit {
    let moved = FolderChange::Move {
        profile: profile.into(),
        folder: given(folder),
    };
    change(engine, moved, token)
}
