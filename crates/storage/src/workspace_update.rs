use crate::{
    EditorDocument, MAX_COLLECTION_BYTES, MAX_RECORD_BYTES, MAX_WORKSPACE_DOCUMENTS, Result,
    Storage, StorageError, WorkspaceSnapshot, WorkspaceTab, document_field, encoded_size,
    validate_active_tab, validate_workspace_tabs,
};
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::HashSet;

#[derive(Clone, PartialEq, Eq)]
pub enum WorkspaceTabUpdate {
    Tab(WorkspaceTab),
    StoredSql(EditorDocument),
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceUpdate {
    pub tabs: Vec<WorkspaceTabUpdate>,
    pub active_index: usize,
}

impl std::fmt::Debug for WorkspaceUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorkspaceUpdate([REDACTED])")
    }
}

pub fn validate_workspace_update(update: &WorkspaceUpdate) -> Result<usize> {
    if update.tabs.len() > MAX_WORKSPACE_DOCUMENTS {
        return Err(StorageError::ResourceLimit);
    }
    validate_active_tab(update.tabs.len(), update.active_index)?;
    let mut total = 0usize;
    for tab in &update.tabs {
        let size = match tab {
            WorkspaceTabUpdate::Tab(tab) => {
                tab.validate()?;
                encoded_size(tab, MAX_RECORD_BYTES)?
            }
            WorkspaceTabUpdate::StoredSql(document) => {
                document_field(&document.id, 256)?;
                if !document.sql.is_empty() {
                    return Err(StorageError::InvalidDocument);
                }
                encoded_size(document, MAX_RECORD_BYTES)?
            }
        };
        total = total.saturating_add(size);
        if total > MAX_COLLECTION_BYTES {
            return Err(StorageError::ResourceLimit);
        }
    }
    Ok(total)
}

impl Storage {
    pub fn update_workspace_tabs(&mut self, update: WorkspaceUpdate) -> Result<()> {
        validate_workspace_update(&update)?;
        let tx = self.db.transaction()?;
        let tabs = update
            .tabs
            .into_iter()
            .map(|tab| match tab {
                WorkspaceTabUpdate::Tab(tab) => Ok(tab),
                WorkspaceTabUpdate::StoredSql(document) => {
                    let sql = stored_sql(&tx, &document.id)?;
                    Ok(WorkspaceTab::Sql(EditorDocument { sql, ..document }))
                }
            })
            .collect::<Result<_>>()?;
        let snapshot = WorkspaceSnapshot {
            tabs,
            active_index: update.active_index,
        };
        validate_workspace_tabs(&snapshot)?;
        write_changed_tabs(&tx, &snapshot)?;
        tx.commit()?;
        Ok(())
    }
}

fn stored_sql(tx: &Transaction<'_>, id: &str) -> Result<String> {
    let data: Option<String> = tx
        .prepare_cached("SELECT data FROM editor_documents WHERE id=?1")?
        .query_row([format!("sql:{id}")], |row| row.get(0))
        .optional()?;
    match data.map(|data| serde_json::from_str(&data)) {
        Some(Ok(WorkspaceTab::Sql(document))) => Ok(document.sql),
        Some(_) => Err(StorageError::InvalidDocument),
        None => Err(StorageError::DocumentMissing),
    }
}

pub(crate) fn write_changed_tabs(tx: &Transaction<'_>, snapshot: &WorkspaceSnapshot) -> Result<()> {
    let mut kept = HashSet::new();
    let mut changed = Vec::new();
    for (position, tab) in snapshot.tabs.iter().enumerate() {
        let (id, position) = (tab.storage_row_id(position), position as i64);
        let data = serde_json::to_string(tab)?;
        let same = tx
            .prepare_cached("SELECT position=?2 AND data=?3 FROM editor_documents WHERE id=?1")?
            .query_row(params![id, position, data], |row| row.get(0))
            .optional()?
            .unwrap_or(false);
        if same {
            kept.insert(id);
        } else {
            changed.push((id, position, data));
        }
    }
    let stored: Vec<String> = tx
        .prepare("SELECT id FROM editor_documents")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in stored.iter().filter(|id| !kept.contains(*id)) {
        tx.prepare_cached("DELETE FROM editor_documents WHERE id=?1")?
            .execute([id])?;
    }
    for (id, position, data) in changed {
        tx.prepare_cached("INSERT INTO editor_documents(id,position,data) VALUES (?1,?2,?3)")?
            .execute(params![id, position, data])?;
    }
    tx.execute(
        "INSERT INTO settings(key,value) VALUES ('workspace_active_tab',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [snapshot.active_index.to_string()],
    )?;
    Ok(())
}
