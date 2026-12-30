use crate::{ConnectionProfile, Result, Storage, StorageError, decode_profile, encode_profile};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

pub const MAX_PROFILE_FOLDERS: usize = 200;
const COLLAPSED_FOLDERS_SETTING: &str = "collapsed_connection_folders";
pub const MAX_PROFILE_FOLDER_NAME_BYTES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFolder {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
}

pub fn profile_folder_name_error(
    folders: &[ProfileFolder],
    id: &str,
    name: &str,
) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Enter a folder name.".into());
    }
    if name.len() > MAX_PROFILE_FOLDER_NAME_BYTES || name.chars().any(char::is_control) {
        return Some("The folder name is too long or has characters that cannot show.".into());
    }
    folders
        .iter()
        .any(|folder| folder.id != id && same_name(&folder.name, name))
        .then(|| format!("A folder with the name {name} exists."))
}

fn same_name(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn read_folders(db: &Connection) -> Result<Vec<ProfileFolder>> {
    let mut statement = db.prepare("SELECT id, name FROM profile_groups")?;
    let mut folders = statement
        .query_map([], |row| {
            Ok(ProfileFolder {
                id: row.get(0)?,
                name: row.get(1)?,
                collapsed: false,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    folders.sort_by_cached_key(|folder| (folder.name.to_lowercase(), folder.id.clone()));
    Ok(folders)
}

fn check_folder(db: &Connection, id: &str) -> Result<()> {
    db.query_row("SELECT 1 FROM profile_groups WHERE id=?1", [id], |_| Ok(()))
        .optional()?
        .ok_or(StorageError::FolderMissing)
}

fn write_folder(db: &Connection, profile: &mut ConnectionProfile, id: Option<&str>) -> Result<()> {
    profile.group_id = id.map(str::to_owned);
    db.execute(
        "UPDATE connection_profiles SET data=?2 WHERE id=?1",
        params![profile.id, encode_profile(profile)?],
    )?;
    Ok(())
}

impl Storage {
    pub fn profile_folders(&self) -> Result<Vec<ProfileFolder>> {
        let mut folders = read_folders(&self.db)?;
        let collapsed = self.collapsed_folders()?;
        for folder in &mut folders {
            folder.collapsed = collapsed.contains(&folder.id);
        }
        Ok(folders)
    }

    fn collapsed_folders(&self) -> Result<Vec<String>> {
        Ok(self.setting(COLLAPSED_FOLDERS_SETTING)?.unwrap_or_default())
    }

    pub fn set_profile_folder_collapsed(&mut self, id: &str, collapsed: bool) -> Result<()> {
        let folders = read_folders(&self.db)?;
        let mut closed = self.collapsed_folders()?;
        closed.retain(|other| other != id && folders.iter().any(|folder| folder.id == *other));
        if collapsed {
            check_folder(&self.db, id)?;
            closed.push(id.to_owned());
        }
        self.set_setting(COLLAPSED_FOLDERS_SETTING, &closed)
    }

    pub fn save_profile_folder(&mut self, id: &str, name: &str) -> Result<()> {
        crate::validate_field(id, 256)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let folders = read_folders(&tx)?;
        if let Some(message) = profile_folder_name_error(&folders, id, name) {
            return Err(StorageError::InvalidFolder(message));
        }
        if folders.len() >= MAX_PROFILE_FOLDERS && !folders.iter().any(|folder| folder.id == id) {
            return Err(StorageError::InvalidFolder(format!(
                "ChoscorDB keeps a maximum of {MAX_PROFILE_FOLDERS} connection folders."
            )));
        }
        tx.execute(
            "INSERT INTO profile_groups(id, name) VALUES (?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET name=excluded.name",
            params![id, name.trim()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_profile_folder(&mut self, id: &str) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, id)?;
        let members = {
            let mut statement = tx.prepare("SELECT id, data FROM connection_profiles")?;
            let mut rows = statement.query([])?;
            let mut members = Vec::new();
            while let Some(row) = rows.next()? {
                let profile = decode_profile(row)?;
                if profile.group_id.as_deref() == Some(id) {
                    members.push(profile);
                }
            }
            members
        };
        for mut profile in members {
            write_folder(&tx, &mut profile, None)?;
        }
        tx.execute("DELETE FROM profile_groups WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn move_profile_to_folder(&mut self, profile: &str, folder: Option<&str>) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(id) = folder {
            check_folder(&tx, id)?;
        }
        let mut moved = tx
            .query_row(
                "SELECT id, data FROM connection_profiles WHERE id=?1",
                [profile],
                |row| Ok(decode_profile(row)),
            )
            .optional()?
            .transpose()?
            .ok_or(StorageError::ProfileMissing)?;
        write_folder(&tx, &mut moved, folder)?;
        tx.commit()?;
        Ok(())
    }
}
