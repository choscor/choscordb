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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordChunk {
    pub step: String,
    pub records: u64,
    pub next: Option<String>,
}

impl BackupScript {
    pub fn unsupported<T>() -> Result<T> {
        Err(DriverError::new(
            ErrorKind::Unsupported,
            "This driver cannot write its database as a backup script.",
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escapes {
    Backslash,
    Doubled,
}

fn quoted_length(sql: &str, quote: char, escapes: Escapes) -> usize {
    let mut escaped = false;
    for (at, next) in sql.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if next == '\\' && escapes == Escapes::Backslash {
            escaped = true;
        } else if next == quote {
            return at + next.len_utf8();
        }
    }
    sql.len()
}

fn first_token(sql: &str, escapes: Escapes) -> (&str, Option<&str>) {
    let word = |next: char| next.is_alphanumeric() || next == '_';
    let Some(first) = sql.chars().next() else {
        return ("", None);
    };
    let length = match first {
        '\'' | '"' | '`' => quoted_length(sql, first, escapes),
        first if word(first) => sql.find(|next| !word(next)).unwrap_or(sql.len()),
        first => first.len_utf8(),
    };
    let token = sql.get(..length).unwrap_or(sql);
    let name = match first {
        '\'' => None,
        '"' | '`' => token
            .strip_prefix(first)
            .and_then(|name| name.strip_suffix(first)),
        first => word(first).then_some(token),
    };
    (token, name)
}

pub fn without_scope(sql: &str, scope: &str, own: &HashSet<&str>, escapes: Escapes) -> String {
    let mut written = String::with_capacity(sql.len());
    let mut rest = sql;
    while !rest.is_empty() {
        let (token, name) = first_token(rest, escapes);
        let after = rest.get(token.len()..).unwrap_or_default();
        let qualified = after.strip_prefix('.').filter(|named| {
            name == Some(scope)
                && !written.ends_with('.')
                && first_token(named, escapes)
                    .1
                    .is_some_and(|name| own.contains(name))
        });
        if let Some(named) = qualified {
            rest = named;
        } else {
            written.push_str(token);
            rest = after;
        }
    }
    written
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
    fn only_the_names_of_own_objects_lose_their_scope() {
        let own = HashSet::from(["orders", "it's"]);
        for (sql, wanted) in [
            (
                "CREATE VIEW shop.orders AS SELECT shop.orders.id FROM shop.orders",
                "CREATE VIEW orders AS SELECT orders.id FROM orders",
            ),
            ("FROM `shop`.`it's` x", "FROM `it's` x"),
            ("FROM \"shop\".\"orders\"", "FROM \"orders\""),
            (
                "'shop.orders' 'a\\' shop.orders' shop.orders",
                "'shop.orders' 'a\\' shop.orders' orders",
            ),
            ("'it''s' shop.orders", "'it''s' orders"),
            ("shop.other workshop.orders", "shop.other workshop.orders"),
            ("a.shop.orders é.shop", "a.shop.orders é.shop"),
            ("shop.", "shop."),
            ("'open shop.orders", "'open shop.orders"),
        ] {
            assert_eq!(
                without_scope(sql, "shop", &own, Escapes::Backslash),
                wanted,
                "{sql}"
            );
        }
        assert_eq!(
            without_scope("'a\\' shop.orders", "shop", &own, Escapes::Doubled),
            "'a\\' orders"
        );
    }

    #[test]
    fn each_item_follows_what_it_needs_and_a_loop_ends() {
        let needs = HashMap::from([(1, vec![3, 9]), (3, vec![2]), (4, vec![5]), (5, vec![4])]);
        assert_eq!(
            dependencies_first(&[1, 2, 3, 4, 5], &needs),
            [2, 3, 1, 5, 4]
        );
    }
}
