use crate::ffi;
use crate::sql_edit::sql_dialect;
use choscordb_sql_language as language;
use std::collections::HashMap;

#[derive(Default)]
pub struct CompletionCatalog(language::CompletionCatalog);

pub fn completion_limits() -> ffi::CompletionLimitsDto {
    ffi::CompletionLimitsDto {
        max_metadata_entries: language::MAX_COMPLETION_METADATA_ENTRIES as u64,
        max_metadata_bytes: language::MAX_COMPLETION_METADATA_BYTES as u64,
        max_metadata_visits: language::MAX_COMPLETION_METADATA_VISITS as u64,
    }
}
pub fn completion_source_supported(bytes: u64) -> bool {
    usize::try_from(bytes).is_ok_and(language::completion_source_supported)
}
pub fn completion_catalog(
    items: Vec<ffi::SqlCompletionDto>,
    structure: ffi::CompletionStructureDto,
    partial: bool,
) -> Box<CompletionCatalog> {
    let mut partial = partial || items.len() > language::MAX_COMPLETION_METADATA_ENTRIES;
    let mut used = 0usize;
    let mut bounded = Vec::new();
    let mut kept = HashMap::new();
    for (index, mut item) in items
        .into_iter()
        .enumerate()
        .take(language::MAX_COMPLETION_METADATA_ENTRIES)
    {
        let bytes = item.label.len().saturating_add(item.insert_text.len());
        if bytes > language::MAX_COMPLETION_METADATA_BYTES - used {
            partial = true;
            continue;
        }
        let kind = match item.kind.as_str() {
            "schema" | "database" => language::CompletionKind::Schema,
            "table" | "view" => language::CompletionKind::Table,
            "column" => language::CompletionKind::Column,
            "snippet" => language::CompletionKind::Snippet,
            _ => {
                partial = true;
                continue;
            }
        };
        if item.label.contains('\0') || item.insert_text.contains('\0') {
            partial = true;
            continue;
        }
        used += bytes;
        item.label.shrink_to_fit();
        item.insert_text.shrink_to_fit();
        kept.insert(index as u64, bounded.len());
        bounded.push(language::Completion {
            label: item.label,
            insert_text: item.insert_text,
            kind,
        });
    }
    let dialect = sql_dialect(&structure.driver, &structure.sql_mode);
    let relations = structure
        .relations
        .into_iter()
        .filter_map(|relation| known_relation(relation, &kept))
        .collect();
    let containers = structure
        .containers
        .into_iter()
        .filter_map(relation_container)
        .collect();
    Box::new(CompletionCatalog(language::CompletionCatalog::new(
        bounded, relations, containers, dialect, partial,
    )))
}

fn known_relation(
    relation: ffi::CompletionRelationDto,
    kept: &HashMap<u64, usize>,
) -> Option<language::CompletionRelation> {
    Some(language::CompletionRelation {
        item: *kept.get(&relation.item)?,
        id: relation.id,
        loaded: relation.loaded,
        keys: relation.keys,
    })
}

fn relation_container(
    container: ffi::CompletionContainerDto,
) -> Option<language::CompletionContainer> {
    lists_relations(&container.group).then_some(language::CompletionContainer {
        id: container.id,
        name: container.name,
        loaded: container.loaded,
    })
}

pub fn complete_sql(
    catalog: &CompletionCatalog,
    sql: &str,
    cursor: u64,
    requested: bool,
) -> ffi::CompletionReplyDto {
    let Some(reply) = usize::try_from(cursor)
        .ok()
        .and_then(|cursor| catalog.0.complete(sql, cursor, requested))
    else {
        return ffi::CompletionReplyDto::default();
    };
    ffi::CompletionReplyDto {
        valid: reply.shown,
        partial: reply.partial,
        start: reply.range.start as u64,
        end: reply.range.end as u64,
        items: reply
            .items
            .into_iter()
            .map(|item| ffi::SqlCompletionDto {
                label: item.label,
                insert_text: item.insert_text,
                kind: kind_code(item.kind).into(),
            })
            .collect(),
        loads: reply.loads,
    }
}

fn lists_relations(group: &str) -> bool {
    let group = group.to_lowercase();
    group.is_empty() || group.contains("table") || group.contains("view")
}

fn kind_code(kind: language::CompletionKind) -> &'static str {
    match kind {
        language::CompletionKind::Keyword => "keyword",
        language::CompletionKind::Schema => "schema",
        language::CompletionKind::Table => "table",
        language::CompletionKind::Column => "column",
        language::CompletionKind::Snippet => "snippet",
        language::CompletionKind::Join => "join",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, insert_text: &str, kind: &str) -> ffi::SqlCompletionDto {
        ffi::SqlCompletionDto {
            label: label.into(),
            insert_text: insert_text.into(),
            kind: kind.into(),
        }
    }

    #[test]
    fn schema_completion_quotes_only_when_needed_and_keeps_the_exact_range() {
        let items = vec![item("é name", "\"main\".\"é name\"", "table")];
        let catalog = completion_catalog(items, ffi::CompletionStructureDto::default(), false);
        let sql = "SELECT * FROM main.é";
        let result = complete_sql(&catalog, sql, sql.len() as u64, false);
        assert!(result.valid);
        assert_eq!(&sql[result.start as usize..result.end as usize], "main.é");
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].insert_text, "main.\"é name\"");
        let comment = "-- main.é";
        assert!(!complete_sql(&catalog, comment, comment.len() as u64, true).valid);
        assert!(!complete_sql(&catalog, "s", 1, false).valid);
        assert!(complete_sql(&catalog, "s", 1, true).valid);
    }

    #[test]
    fn relations_follow_their_item_when_an_earlier_item_is_dropped() {
        let items = vec![
            item("unknown", "unknown", ""),
            item("users", "\"main\".\"users\"", "table"),
        ];
        let structure = ffi::CompletionStructureDto {
            relations: vec![ffi::CompletionRelationDto {
                item: 1,
                id: "users-id".into(),
                loaded: false,
                keys: Vec::new(),
            }],
            driver: "sqlite".into(),
            ..ffi::CompletionStructureDto::default()
        };
        let catalog = completion_catalog(items, structure, false);
        let sql = "SELECT u. FROM users u";
        let reply = complete_sql(&catalog, sql, 9, false);
        assert_eq!(reply.loads, ["users-id"]);
        assert!(reply.partial);
    }
}
