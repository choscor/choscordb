use crate::{DriverError, ErrorKind, Result};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupColumn {
    pub name: String,
    pub database_type: String,
    pub read: Option<String>,
    pub write: Option<(String, String)>,
}

impl BackupColumn {
    pub fn plain(name: impl Into<String>, database_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            database_type: database_type.into(),
            read: None,
            write: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackupInsert {
    #[default]
    Direct,
    OwnBatch {
        before: &'static str,
        after: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupRows {
    pub source: String,
    pub columns: Vec<BackupColumn>,
    pub insert: String,
    pub batch: BackupInsert,
    pub count: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupObject {
    pub label: String,
    pub taken: Option<String>,
    pub create: Vec<String>,
    pub drop: Option<String>,
    pub rows: Option<BackupRows>,
    pub after_rows: bool,
    pub belongs_to_table: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupScript {
    pub scope: String,
    pub names_scope: bool,
    pub objects: Vec<BackupObject>,
    pub left_out: Vec<String>,
}

impl BackupScript {
    pub fn unsupported() -> Result<Self> {
        Err(DriverError::new(
            ErrorKind::Unsupported,
            "This driver cannot write its database as a backup script.",
        ))
    }
}

pub fn dependencies_first<K: Copy + Eq + Hash>(items: &[K], needs: &HashMap<K, Vec<K>>) -> Vec<K> {
    let known: HashSet<K> = items.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut ordered = Vec::with_capacity(items.len());
    for item in items {
        let mut open = vec![(*item, false)];
        while let Some((next, expanded)) = open.pop() {
            if expanded {
                ordered.push(next);
                continue;
            }
            if !known.contains(&next) || !seen.insert(next) {
                continue;
            }
            open.push((next, true));
            let parents = needs.get(&next).into_iter().flatten();
            open.extend(parents.rev().map(|parent| (*parent, false)));
        }
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_item_follows_what_it_needs_and_a_loop_ends() {
        let needs = HashMap::from([(1, vec![3, 9]), (3, vec![2]), (4, vec![5]), (5, vec![4])]);
        assert_eq!(
            dependencies_first(&[1, 2, 3, 4, 5], &needs),
            [2, 3, 1, 5, 4]
        );
    }
}
