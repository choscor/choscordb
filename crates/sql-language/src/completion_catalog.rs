use crate::completion::{segments, starts_with_folded};
use crate::completion_scope::{Place, Scope, TableUse, completion_scope};
use crate::format::{Kind, lex, reserved};
use crate::{
    Completion, CompletionKind, MAX_COMPLETION_RESULTS, SqlDialect, bounded_completions,
    completion_context,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const MAX_LOADS: usize = 8;
const MAX_JOINED_RELATIONS: usize = 64;
const MAX_SEARCHED_CONTAINERS: usize = 64;
const DEFAULT_SCHEMAS: &[&str] = &["public", "main", "dbo"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionRelation {
    pub item: usize,
    pub id: String,
    pub loaded: bool,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionContainer {
    pub id: String,
    pub name: String,
    pub loaded: bool,
}

#[derive(Debug, Default)]
pub struct CompletionReply {
    pub range: Range<usize>,
    pub items: Vec<Completion>,
    pub partial: bool,
    pub shown: bool,
    pub loads: Vec<String>,
}

#[derive(Debug, Default)]
struct ForeignKey {
    columns: Vec<String>,
    target: Vec<String>,
    target_columns: Vec<String>,
}

#[derive(Debug, Default)]
struct Relation {
    path: Vec<String>,
    id: String,
    loaded: bool,
    columns: Vec<String>,
    keys: Vec<ForeignKey>,
}

#[derive(Debug, Default)]
pub struct CompletionCatalog {
    dialect: SqlDialect,
    items: Vec<Completion>,
    relations: Vec<Relation>,
    by_name: HashMap<String, Vec<usize>>,
    containers: Vec<CompletionContainer>,
    partial: bool,
}

struct ScopeTable<'a> {
    name: &'a str,
    relation: Option<&'a Relation>,
    columns: &'a [String],
}

impl CompletionCatalog {
    pub fn new(
        items: Vec<Completion>,
        relations: Vec<CompletionRelation>,
        containers: Vec<CompletionContainer>,
        dialect: SqlDialect,
        partial: bool,
    ) -> Self {
        let mut catalog = Self {
            dialect,
            containers,
            partial,
            ..Self::default()
        };
        for relation in relations {
            let Some(item) = items.get(relation.item) else {
                catalog.partial = true;
                continue;
            };
            let columns = items
                .iter()
                .skip(relation.item + 1)
                .take_while(|item| item.kind == CompletionKind::Column)
                .map(|item| item.label.clone())
                .collect();
            let mut keys = relation.keys;
            keys.sort();
            keys.dedup();
            let path = names(&item.insert_text).unwrap_or_else(|| vec![item.label.clone()]);
            catalog
                .by_name
                .entry(folded(&item.label))
                .or_default()
                .push(catalog.relations.len());
            catalog.relations.push(Relation {
                path,
                id: relation.id,
                loaded: relation.loaded,
                columns,
                keys: keys
                    .iter()
                    .filter_map(|key| foreign_key(key, dialect))
                    .collect(),
            });
        }
        catalog.items = items
            .into_iter()
            .map(|item| catalog.shortest(item))
            .collect();
        catalog
    }

    fn shortest(&self, mut item: Completion) -> Completion {
        if self.dialect.language().is_none()
            && item.kind != CompletionKind::Snippet
            && let Some(path) = names(&item.insert_text)
        {
            item.insert_text = self.joined(&path);
        }
        item
    }

    fn joined(&self, path: &[String]) -> String {
        path.iter()
            .map(|part| self.identifier(part))
            .collect::<Vec<_>>()
            .join(".")
    }

    fn identifier(&self, name: &str) -> String {
        let plain = |byte: u8| match self.dialect {
            SqlDialect::Oracle => byte.is_ascii_uppercase(),
            SqlDialect::Standard => byte.is_ascii_lowercase(),
            _ => byte.is_ascii_alphabetic(),
        };
        let bytes = name.as_bytes();
        let safe = bytes
            .first()
            .is_some_and(|byte| plain(*byte) || *byte == b'_')
            && bytes
                .iter()
                .all(|byte| plain(*byte) || byte.is_ascii_digit() || *byte == b'_')
            && !reserved(name);
        if safe {
            return name.into();
        }
        let quote = if self.dialect.mysql_mode().is_some() {
            '`'
        } else {
            '"'
        };
        format!(
            "{quote}{}{quote}",
            name.replace(quote, &format!("{quote}{quote}"))
        )
    }

    fn resolve(&self, path: &[String]) -> Option<&Relation> {
        let named = self.by_name.get(&folded(path.last()?))?;
        let matching = || {
            named
                .iter()
                .filter_map(|index| self.relations.get(*index))
                .filter(|relation| ends_with(&relation.path, path))
        };
        matching()
            .find(|relation| {
                relation.path.len() == path.len()
                    || relation
                        .path
                        .iter()
                        .rev()
                        .nth(path.len())
                        .is_some_and(|schema| DEFAULT_SCHEMAS.contains(&folded(schema).as_str()))
            })
            .or_else(|| matching().next())
    }

    fn scope_table<'a>(&'a self, scope: &'a Scope, table: &'a TableUse) -> ScopeTable<'a> {
        let named = match table.path.as_slice() {
            [name] => scope
                .named_queries
                .iter()
                .find(|query| same(query.name(), name)),
            _ => None,
        };
        let listed = table
            .columns
            .as_deref()
            .or(named.and_then(|query| query.columns.as_deref()));
        let relation = if listed.is_some() {
            None
        } else {
            self.resolve(&table.path)
        };
        ScopeTable {
            name: table.name(),
            relation,
            columns: listed.unwrap_or(relation.map_or(&[], |relation| &relation.columns)),
        }
    }

    pub fn complete(&self, sql: &str, cursor: usize, requested: bool) -> Option<CompletionReply> {
        let range = completion_context(sql, cursor, self.dialect)?;
        let prefix = sql.get(range.clone())?;
        if self.dialect.language().is_some() {
            return self.listed(range.clone(), prefix, requested);
        }
        let scope = completion_scope(sql, range.start, self.dialect);
        let tables: Vec<_> = scope
            .tables
            .iter()
            .map(|table| self.scope_table(&scope, table))
            .collect();
        let mut reply = CompletionReply {
            loads: self.loads(&scope, &tables),
            partial: self.partial,
            range,
            ..CompletionReply::default()
        };
        if let Some(items) = self.qualified(prefix, &tables) {
            reply.shown = true;
            reply.items = items;
            return Some(reply);
        }
        let joins = self.joins(&scope, &tables, prefix);
        let started = prefix.chars().count() >= 2;
        let offers_join = scope.place == Place::JoinCondition && !joins.is_empty();
        if !requested && !started && !offers_join {
            return Some(reply);
        }
        reply.items = joins;
        reply.items.extend(self.columns(&scope, &tables, prefix));
        let page =
            bounded_completions(prefix, &self.items, MAX_COMPLETION_RESULTS, self.dialect).ok()?;
        reply.partial |= page.partial;
        let listed = ranked(&scope, &tables, page.items);
        reply.items.extend(listed.into_iter().map(|mut item| {
            if item.kind == CompletionKind::Table
                && !prefix.contains('.')
                && let Some(path) = names(&item.insert_text)
            {
                item.insert_text = self.short_name(&path);
            }
            item
        }));
        let mut seen = HashSet::new();
        reply
            .items
            .retain(|item| seen.insert((item.label.clone(), item.insert_text.clone())));
        reply.items.truncate(MAX_COMPLETION_RESULTS);
        reply.shown = true;
        Some(reply)
    }

    fn listed(
        &self,
        range: Range<usize>,
        prefix: &str,
        requested: bool,
    ) -> Option<CompletionReply> {
        let mut reply = CompletionReply {
            range,
            partial: self.partial,
            shown: requested || prefix.chars().count() >= 2,
            ..CompletionReply::default()
        };
        if reply.shown {
            let page =
                bounded_completions(prefix, &self.items, MAX_COMPLETION_RESULTS, self.dialect)
                    .ok()?;
            reply.partial |= page.partial;
            reply.items = page.items;
        }
        Some(reply)
    }

    fn qualified(&self, prefix: &str, tables: &[ScopeTable<'_>]) -> Option<Vec<Completion>> {
        let parts = segments(prefix, true)?;
        let [qualifier, column] = parts.as_slice() else {
            return None;
        };
        let name: String = qualifier.chars().collect();
        let table = tables.iter().find(|table| same(table.name, &name))?;
        if table.columns.is_empty() {
            return None;
        }
        let typed = prefix.get(..qualifier_end(prefix)?)?;
        let items = table
            .columns
            .iter()
            .filter(|name| starts_with_folded(name.chars(), column.chars()))
            .take(MAX_COMPLETION_RESULTS)
            .map(|name| Completion {
                label: name.clone(),
                insert_text: format!("{typed}{}", self.identifier(name)),
                kind: CompletionKind::Column,
            })
            .collect();
        Some(items)
    }

    fn columns(&self, scope: &Scope, tables: &[ScopeTable<'_>], prefix: &str) -> Vec<Completion> {
        if !matches!(scope.place, Place::Column | Place::JoinCondition) || prefix.contains('.') {
            return Vec::new();
        }
        let matches = |name: &str| {
            starts_with_folded(
                name.chars(),
                prefix.trim_start_matches(['"', '`', '[']).chars(),
            )
        };
        let mut uses = HashMap::<String, usize>::new();
        for name in tables.iter().flat_map(|table| table.columns) {
            *uses.entry(folded(name)).or_default() += 1;
        }
        let columns = tables.iter().flat_map(|table| {
            table
                .columns
                .iter()
                .filter(|name| matches(name))
                .map(|name| {
                    let column = self.identifier(name);
                    let shared = uses.get(&folded(name)).is_some_and(|count| *count > 1);
                    Completion {
                        label: name.clone(),
                        insert_text: if shared {
                            format!("{}.{column}", self.identifier(table.name))
                        } else {
                            column
                        },
                        kind: CompletionKind::Column,
                    }
                })
        });
        let aliases = tables
            .iter()
            .filter(|table| tables.len() > 1 && matches(table.name))
            .map(|table| Completion {
                label: table.name.into(),
                insert_text: self.identifier(table.name),
                kind: CompletionKind::Table,
            });
        columns.chain(aliases).collect()
    }

    fn joins(&self, scope: &Scope, tables: &[ScopeTable<'_>], prefix: &str) -> Vec<Completion> {
        if prefix.contains('.') {
            return Vec::new();
        }
        let texts = match scope.place {
            Place::JoinCondition => self.join_conditions(scope, tables),
            Place::Relation => self.join_targets(tables),
            _ => return Vec::new(),
        };
        texts
            .into_iter()
            .filter(|text| starts_with_folded(text.chars(), prefix.chars()))
            .map(|text| Completion {
                label: text.clone(),
                insert_text: text,
                kind: CompletionKind::Join,
            })
            .collect()
    }

    fn join_conditions(&self, scope: &Scope, tables: &[ScopeTable<'_>]) -> Vec<String> {
        let Some((joined, before)) = scope
            .joined
            .and_then(|joined| Some((tables.get(joined)?, tables.get(..joined)?)))
        else {
            return Vec::new();
        };
        let mut conditions = Vec::new();
        for other in before {
            for (source, target) in [(joined, other), (other, joined)] {
                let (Some(from), Some(to)) = (source.relation, target.relation) else {
                    continue;
                };
                conditions.extend(
                    from.keys
                        .iter()
                        .filter(|key| ends_with(&to.path, &key.target))
                        .map(|key| self.condition(key, source.name, target.name)),
                );
            }
        }
        conditions
    }

    fn join_targets(&self, tables: &[ScopeTable<'_>]) -> Vec<String> {
        let free = |relation: &Relation| {
            let name = relation.path.last().map_or("", String::as_str);
            !tables.iter().any(|table| {
                same(table.name, name)
                    || table
                        .relation
                        .is_some_and(|used| used.path == relation.path)
            })
        };
        let mut joins = Vec::new();
        for table in tables {
            let Some(relation) = table.relation else {
                continue;
            };
            for key in &relation.keys {
                if let Some(target) = self.resolve(&key.target).filter(|target| free(target)) {
                    let name = target.path.last().map_or("", String::as_str);
                    joins.push(self.join(target, &self.condition(key, table.name, name)));
                }
            }
            for source in self.relations.iter().filter(|source| free(source)) {
                let name = source.path.last().map_or("", String::as_str);
                for key in &source.keys {
                    if ends_with(&relation.path, &key.target) {
                        joins.push(self.join(source, &self.condition(key, name, table.name)));
                    }
                }
            }
        }
        joins
    }

    fn join(&self, relation: &Relation, condition: &str) -> String {
        format!("{} ON {condition}", self.short_name(&relation.path))
    }

    fn short_name(&self, path: &[String]) -> String {
        if let [.., schema, name] = path
            && DEFAULT_SCHEMAS.contains(&folded(schema).as_str())
            && self
                .by_name
                .get(&folded(name))
                .is_some_and(|named| named.len() == 1)
        {
            return self.identifier(name);
        }
        self.joined(path)
    }

    fn condition(&self, key: &ForeignKey, source: &str, target: &str) -> String {
        key.columns
            .iter()
            .zip(&key.target_columns)
            .map(|(from, to)| {
                format!(
                    "{}.{} = {}.{}",
                    self.identifier(source),
                    self.identifier(from),
                    self.identifier(target),
                    self.identifier(to)
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    fn loads(&self, scope: &Scope, tables: &[ScopeTable<'_>]) -> Vec<String> {
        let mut loads: Vec<String> = tables
            .iter()
            .filter_map(|table| table.relation)
            .filter(|relation| !relation.loaded)
            .map(|relation| relation.id.clone())
            .collect();
        let unresolved = scope
            .tables
            .iter()
            .zip(tables)
            .filter(|(used, table)| {
                table.relation.is_none() && table.columns.is_empty() && !used.path.is_empty()
            })
            .map(|(used, _)| used);
        let mut schemas = Vec::new();
        for used in unresolved {
            let [.., schema, _] = used.path.as_slice() else {
                schemas.push(None);
                continue;
            };
            schemas.push(Some(schema.as_str()));
        }
        if scope.place == Place::Relation {
            schemas.push(None);
        }
        let searched = self.containers.iter().take(MAX_SEARCHED_CONTAINERS);
        for container in searched.filter(|container| !container.loaded) {
            let wanted = schemas
                .iter()
                .any(|schema| schema.is_none_or(|schema| same(schema, &container.name)));
            if wanted {
                loads.push(container.id.clone());
            }
        }
        if scope.place == Place::Relation
            && !tables.is_empty()
            && self.relations.len() <= MAX_JOINED_RELATIONS
        {
            let unread = self.relations.iter().filter(|relation| !relation.loaded);
            loads.extend(unread.map(|relation| relation.id.clone()));
        }
        let mut seen = HashSet::new();
        loads.retain(|id| seen.insert(id.clone()));
        loads.truncate(MAX_LOADS);
        loads
    }
}

fn ranked(scope: &Scope, tables: &[ScopeTable<'_>], items: Vec<Completion>) -> Vec<Completion> {
    let known = tables.iter().any(|table| !table.columns.is_empty());
    let rank = |item: &Completion| match (scope.place, item.kind) {
        (Place::Relation, CompletionKind::Table) => Some(0),
        (Place::Relation, CompletionKind::Schema) => Some(1),
        (Place::Relation, CompletionKind::Column) => None,
        (Place::Column | Place::JoinCondition, CompletionKind::Column) if known => None,
        (Place::Other, CompletionKind::Keyword) => Some(0),
        _ => Some(2),
    };
    let mut ranked: Vec<_> = items
        .into_iter()
        .filter_map(|item| rank(&item).map(|rank| (rank, item)))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, item)| item).collect()
}

fn folded(name: &str) -> String {
    name.to_lowercase()
}

fn same(left: &str, right: &str) -> bool {
    folded(left) == folded(right)
}

fn ends_with(path: &[String], tail: &[String]) -> bool {
    path.len() >= tail.len()
        && path
            .iter()
            .rev()
            .zip(tail.iter().rev())
            .all(|(left, right)| same(left, right))
}

fn names(qualified: &str) -> Option<Vec<String>> {
    let parts = segments(qualified, false)?;
    Some(parts.iter().map(|part| part.chars().collect()).collect())
}

fn qualifier_end(prefix: &str) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in prefix.char_indices() {
        match (quote, ch) {
            (Some(close), _) if ch == close => quote = None,
            (Some(_), _) => {}
            (None, '"' | '`') => quote = Some(ch),
            (None, '[') => quote = Some(']'),
            (None, '.') => return Some(index + 1),
            _ => {}
        }
    }
    None
}

fn foreign_key(definition: &str, dialect: SqlDialect) -> Option<ForeignKey> {
    let tokens = lex(definition, dialect).ok()?;
    let mut key = ForeignKey::default();
    let mut list = &mut key.columns;
    let mut inside = false;
    let mut referenced = false;
    for token in &tokens {
        let name = match token.kind {
            Kind::Open => {
                inside = true;
                continue;
            }
            Kind::Close if referenced => break,
            Kind::Close => {
                inside = false;
                continue;
            }
            Kind::Word => token.text.to_owned(),
            Kind::Literal => names(token.text)?.pop()?,
            _ => continue,
        };
        if inside {
            list.push(name);
        } else if token.text.eq_ignore_ascii_case("REFERENCES") {
            referenced = true;
            list = &mut key.target_columns;
        } else if referenced {
            key.target.push(name);
        }
    }
    let complete = !key.target.is_empty()
        && !key.columns.is_empty()
        && key.columns.len() == key.target_columns.len();
    complete.then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, path: &str, kind: CompletionKind) -> Completion {
        Completion {
            label: label.into(),
            insert_text: path.into(),
            kind,
        }
    }

    fn table(items: &mut Vec<Completion>, name: &str, columns: &[&str]) -> usize {
        let path = format!("\"public\".\"{name}\"");
        items.push(item(name, &path, CompletionKind::Table));
        for column in columns {
            let column_path = format!("{path}.\"{column}\"");
            items.push(item(column, &column_path, CompletionKind::Column));
        }
        items.len() - columns.len() - 1
    }

    fn catalog() -> CompletionCatalog {
        let mut items = vec![item("public", "\"public\"", CompletionKind::Schema)];
        let customers = table(&mut items, "customers", &["id", "name", "Email"]);
        let orders = table(&mut items, "orders", &["id", "customer_id", "total"]);
        let lines = table(&mut items, "lines", &[]);
        let relation = |item, id: &str, loaded, keys: &[&str]| CompletionRelation {
            item,
            id: id.into(),
            loaded,
            keys: keys.iter().map(|key| (*key).into()).collect(),
        };
        let key = "FOREIGN KEY (customer_id) REFERENCES customers(id) ON DELETE CASCADE";
        CompletionCatalog::new(
            items,
            vec![
                relation(customers, "c", true, &[]),
                relation(orders, "o", true, &[key]),
                relation(lines, "l", false, &[]),
            ],
            vec![CompletionContainer {
                id: "s2".into(),
                name: "archive".into(),
                loaded: false,
            }],
            SqlDialect::Standard,
            false,
        )
    }

    fn reply(marked: &str, requested: bool) -> CompletionReply {
        let cursor = marked.find('|').unwrap();
        catalog()
            .complete(&marked.replacen('|', "", 1), cursor, requested)
            .unwrap()
    }

    fn inserts(marked: &str) -> Vec<String> {
        reply(marked, true)
            .items
            .into_iter()
            .map(|item| item.insert_text)
            .collect()
    }

    #[test]
    fn an_alias_offers_only_the_columns_of_its_table() {
        let expected = ["c.id", "c.name", "c.\"Email\""];
        assert_eq!(inserts("SELECT c.| FROM customers c"), expected);
        assert_eq!(inserts("SELECT c.| FROM public.customers AS c"), expected);
        assert_eq!(
            inserts("SELECT 1; SELECT * FROM customers c WHERE c.|"),
            expected
        );
        assert_eq!(inserts("UPDATE customers c SET name = c.n|"), ["c.name"]);
        assert_eq!(inserts("SELECT C.N| FROM customers c"), ["C.name"]);
        assert!(reply("SELECT c.| FROM customers c", false).shown);
    }

    #[test]
    fn columns_in_scope_come_first_and_shared_names_get_their_table() {
        let found = inserts("SELECT | FROM orders o JOIN customers c ON o.customer_id = c.id");
        assert_eq!(
            found[..6],
            ["o.id", "customer_id", "total", "c.id", "name", "\"Email\""]
        );
        assert!(!found.iter().any(|text| text.starts_with("public.orders.")));
        assert_eq!(inserts("SELECT * FROM orders WHERE tot|"), ["total"]);
    }

    #[test]
    fn subqueries_see_their_own_tables_and_the_outer_ones() {
        let sql = "SELECT * FROM customers c WHERE EXISTS (SELECT 1 FROM orders o WHERE o.customer_id = c.|)";
        assert_eq!(inserts(sql), ["c.id", "c.name", "c.\"Email\""]);
        let outside = "SELECT o.| FROM customers c WHERE c.id IN (SELECT o.id FROM orders o)";
        assert!(!inserts(outside).iter().any(|text| text == "o.total"));
        let other = "SELECT o.| FROM customers c UNION SELECT 1 FROM orders o";
        assert!(!inserts(other).iter().any(|text| text == "o.total"));
    }

    #[test]
    fn named_queries_and_derived_tables_offer_their_output_columns() {
        let named =
            "WITH big AS (SELECT o.id, sum(o.total) AS amount FROM orders o) SELECT b.| FROM big b";
        assert_eq!(inserts(named), ["b.id", "b.amount"]);
        let derived = "SELECT d.| FROM (SELECT id, total AS amount FROM orders) d";
        assert_eq!(inserts(derived), ["d.id", "d.amount"]);
    }

    #[test]
    fn joins_follow_foreign_keys_in_both_directions() {
        let on = reply("SELECT * FROM customers c JOIN orders o ON |", false);
        assert!(on.shown);
        assert_eq!(on.items[0].insert_text, "o.customer_id = c.id");
        let reverse = inserts("SELECT * FROM orders o JOIN customers c ON |");
        assert_eq!(reverse[0], "o.customer_id = c.id");
        let target = inserts("SELECT * FROM orders o JOIN |");
        assert_eq!(
            target[..2],
            ["customers ON o.customer_id = customers.id", "customers"]
        );
        let source = inserts("SELECT * FROM customers c JOIN |");
        assert_eq!(source[0], "orders ON orders.customer_id = c.id");
        let used = inserts("SELECT * FROM orders o JOIN customers c ON true JOIN |");
        assert!(!used.iter().any(|text| text.contains(" ON ")));
        assert_eq!(
            reply("SELECT * FROM orders o JOIN |", true).loads,
            ["s2", "l"]
        );
    }

    #[test]
    fn tables_come_first_after_from_without_columns() {
        let found = reply("SELECT * FROM |", true).items;
        assert_eq!(found[0].insert_text, "customers");
        assert!(found.iter().all(|item| item.kind != CompletionKind::Column));
        assert!(!reply("SELECT * FROM |", false).shown);
    }

    #[test]
    fn loads_name_the_missing_tables_and_schemas() {
        assert_eq!(reply("SELECT * FROM lines l WHERE l.|", false).loads, ["l"]);
        assert!(
            reply("SELECT * FROM customers c WHERE |", true)
                .loads
                .is_empty()
        );
        assert_eq!(reply("SELECT * FROM unknown u|", true).loads, ["s2"]);
        assert_eq!(reply("SELECT * FROM archive.old o|", true).loads, ["s2"]);
        assert!(reply("SELECT * FROM other.old o|", true).loads.is_empty());
        assert_eq!(reply("SELECT * FROM |", true).loads, ["s2"]);
    }

    #[test]
    fn unfinished_and_unusual_sql_does_not_fail() {
        for sql in [
            "|",
            "SELECT|",
            "(|",
            ")|",
            "SELECT (((|",
            "FROM |",
            "WITH a AS (SELECT |",
            "SELECT 'open| ",
            "SELECT c.| FROM customers c WHERE name = 'open",
            "JOIN ON |",
            "SELECT * FROM a, | b",
            "INSERT INTO customers (|) VALUES (1)",
            "é.|",
        ] {
            let cursor = sql.find('|').unwrap();
            drop(catalog().complete(&sql.replacen('|', "", 1), cursor, true));
        }
        assert_eq!(inserts("INSERT INTO customers (na|) VALUES (1)")[0], "name");
        assert_eq!(
            inserts("SELECT c.| FROM customers c WHERE name = 'open").len(),
            0
        );
    }

    #[test]
    fn foreign_keys_read_the_definitions_of_each_driver() {
        let mysql =
            "FOREIGN KEY (`x`, `y`) REFERENCES `shop`.`people` (`a`, `b`) ON DELETE CASCADE";
        let key = foreign_key(mysql, SqlDialect::mysql()).unwrap();
        assert_eq!(key.columns, ["x", "y"]);
        assert_eq!(key.target, ["shop", "people"]);
        assert_eq!(key.target_columns, ["a", "b"]);
        assert!(foreign_key("PRIMARY KEY (id)", SqlDialect::Standard).is_none());
        assert!(foreign_key("FOREIGN KEY (a)", SqlDialect::Standard).is_none());
    }
}
