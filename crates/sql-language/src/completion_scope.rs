use crate::SqlDialect;
use crate::format::{Kind, Token, lex, reserved};
use crate::scanner::statement_ranges;
use std::ops::Range;

pub(crate) const MAX_SCOPE_TABLES: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    Other,
    Relation,
    Column,
    JoinCondition,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TableUse {
    pub(crate) path: Vec<String>,
    pub(crate) alias: Option<String>,
    pub(crate) columns: Option<Vec<String>>,
}

impl TableUse {
    pub(crate) fn name(&self) -> &str {
        self.alias
            .as_deref()
            .or(self.path.last().map(String::as_str))
            .unwrap_or_default()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Scope {
    pub(crate) place: Place,
    pub(crate) tables: Vec<TableUse>,
    pub(crate) joined: Option<usize>,
    pub(crate) named_queries: Vec<TableUse>,
}

const SOURCE_STARTS: &[&str] = &["FROM", "JOIN", "UPDATE", "INTO", "USING"];
const SOURCE_PREFIXES: &[&str] = &["LATERAL", "ONLY", "TABLE"];
const COLUMN_CLAUSES: &[&str] = &[
    "SELECT",
    "WHERE",
    "SET",
    "BY",
    "HAVING",
    "ON",
    "RETURNING",
    "QUALIFY",
    "PREWHERE",
    "VALUES",
];
const SOURCE_ENDS: &[&str] = &[
    "SELECT",
    "WHERE",
    "SET",
    "GROUP",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "FETCH",
    "WINDOW",
    "RETURNING",
    "VALUES",
    "QUALIFY",
    "PREWHERE",
    "SETTINGS",
];
const SET_OPERATORS: &[&str] = &["UNION", "EXCEPT", "INTERSECT", "MINUS"];
const NOT_AN_ALIAS: &[&str] = &[
    "ANTI",
    "ANY",
    "APPLY",
    "ASOF",
    "CROSS",
    "EXCEPT",
    "FETCH",
    "FINAL",
    "FOR",
    "FORCE",
    "FULL",
    "GLOBAL",
    "IGNORE",
    "INNER",
    "INTERSECT",
    "JOIN",
    "LEFT",
    "MINUS",
    "NATURAL",
    "OFFSET",
    "ON",
    "OPTION",
    "OUTER",
    "POSITIONAL",
    "QUALIFY",
    "PREWHERE",
    "RIGHT",
    "SAMPLE",
    "SEMI",
    "SET",
    "SETTINGS",
    "STRAIGHT_JOIN",
    "TABLESAMPLE",
    "UNION",
    "USE",
    "USING",
    "WINDOW",
    "WITH",
];

#[derive(Clone, Copy)]
enum Part {
    Token(usize),
    Group(usize, usize),
}

struct Statement<'a> {
    tokens: Vec<Token<'a>>,
    closes: Vec<usize>,
}

impl<'a> Statement<'a> {
    fn new(tokens: Vec<Token<'a>>) -> Self {
        let mut closes = vec![tokens.len(); tokens.len()];
        let mut open = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            match token.kind {
                Kind::Open => open.push(index),
                Kind::Close => {
                    if let Some(close) = open.pop().and_then(|start| closes.get_mut(start)) {
                        *close = index;
                    }
                }
                _ => {}
            }
        }
        Self { tokens, closes }
    }

    fn is(&self, index: usize, kind: Kind) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| token.kind == kind)
    }

    fn start_of(&self, index: usize) -> usize {
        self.tokens
            .get(index)
            .map_or(usize::MAX, |token| token.start)
    }

    fn close_of(&self, index: usize) -> usize {
        self.closes.get(index).copied().unwrap_or(self.tokens.len())
    }

    fn word(&self, index: usize, words: &[&str]) -> bool {
        self.tokens.get(index).is_some_and(|token| {
            token.kind == Kind::Word
                && words
                    .iter()
                    .any(|word| token.text.eq_ignore_ascii_case(word))
        })
    }

    fn parts(&self, range: Range<usize>) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut at = range.start;
        while at < range.end {
            if self.is(at, Kind::Open) {
                let close = self.close_of(at).min(range.end);
                parts.push(Part::Group(at + 1, close));
                at = close + 1;
            } else {
                parts.push(Part::Token(at));
                at += 1;
            }
        }
        parts
    }

    fn part_word(&self, part: Option<&Part>, words: &[&str]) -> bool {
        matches!(part, Some(Part::Token(index)) if self.word(*index, words))
    }

    fn is_query(&self, start: usize) -> bool {
        self.word(start, &["SELECT", "WITH", "FROM"])
    }

    fn enclosing(&self, cursor: usize) -> Vec<Range<usize>> {
        let whole = 0..self.tokens.len();
        let mut levels = Vec::from([whole]);
        for (index, token) in self.tokens.iter().enumerate() {
            if token.start >= cursor {
                break;
            }
            let close = self.close_of(index);
            let inside = token.kind == Kind::Open
                && self
                    .tokens
                    .get(close)
                    .is_none_or(|close| close.start >= cursor);
            if inside {
                levels.push(index + 1..close);
            }
        }
        levels.reverse();
        levels
    }

    fn segment(&self, level: Range<usize>, cursor: usize) -> Range<usize> {
        let mut segment = level.clone();
        for part in self.parts(level) {
            let Part::Token(index) = part else { continue };
            if !self.word(index, SET_OPERATORS) {
                continue;
            }
            if self.start_of(index) < cursor {
                segment.start = index + 1;
            } else {
                segment.end = index;
                break;
            }
        }
        segment
    }

    fn name(&self, part: Option<&Part>) -> Option<String> {
        let Some(Part::Token(index)) = part else {
            return None;
        };
        let token = self.tokens.get(*index)?;
        match token.kind {
            Kind::Word if !token.text.starts_with([':', '@', '?']) => Some(token.text.to_owned()),
            Kind::Literal => unquote(token.text),
            _ => None,
        }
    }

    fn path(&self, parts: &[Part], at: &mut usize) -> Vec<String> {
        let mut path = Vec::new();
        while let Some(name) = self.name(parts.get(*at)) {
            path.push(name);
            *at += 1;
            let dot = matches!(parts.get(*at), Some(Part::Token(index))
                if self.is(*index, Kind::Dot));
            if !dot {
                break;
            }
            *at += 1;
        }
        path
    }

    fn alias(&self, parts: &[Part], at: &mut usize) -> Option<String> {
        let explicit = self.part_word(parts.get(*at), &["AS"]);
        if explicit {
            *at += 1;
        }
        let Some(Part::Token(index)) = parts.get(*at) else {
            return None;
        };
        let token = self.tokens.get(*index)?;
        let keyword =
            token.kind == Kind::Word && (reserved(token.text) || self.word(*index, NOT_AN_ALIAS));
        if keyword {
            return None;
        }
        let alias = self.name(parts.get(*at))?;
        *at += 1;
        Some(alias)
    }

    fn source(&self, parts: &[Part], at: &mut usize) -> Option<TableUse> {
        while self.part_word(parts.get(*at), SOURCE_PREFIXES) {
            *at += 1;
        }
        let mut table = TableUse::default();
        if let Some(Part::Group(start, end)) = parts.get(*at) {
            *at += 1;
            table.columns = Some(self.output_names(*start..*end));
        } else {
            let keyword = matches!(parts.get(*at), Some(Part::Token(index))
                if self.tokens.get(*index).is_some_and(|token| token.kind == Kind::Word && reserved(token.text)));
            if keyword {
                return None;
            }
            table.path = self.path(parts, at);
            if table.path.is_empty() {
                return None;
            }
            if matches!(parts.get(*at), Some(Part::Group(..))) {
                *at += 1;
            }
        }
        table.alias = self.alias(parts, at);
        (!table.name().is_empty()).then_some(table)
    }

    fn sources(&self, range: Range<usize>) -> Vec<(usize, TableUse)> {
        let parts = self.parts(range);
        let mut found = Vec::new();
        let mut at = 0;
        let mut listing = false;
        while let Some(part) = parts.get(at).copied() {
            if found.len() == MAX_SCOPE_TABLES {
                break;
            }
            at += 1;
            let Part::Token(index) = part else { continue };
            let starts = self.word(index, SOURCE_STARTS);
            if self.word(index, SOURCE_ENDS) {
                listing = false;
            }
            if starts || (listing && self.is(index, Kind::Comma)) {
                let position = match parts.get(at) {
                    Some(Part::Token(index) | Part::Group(index, _)) => self.start_of(*index),
                    None => break,
                };
                if starts {
                    listing = self.word(index, &["FROM", "JOIN"]);
                }
                if let Some(table) = self.source(&parts, &mut at) {
                    found.push((position, table));
                }
            }
        }
        found
    }

    fn output_names(&self, range: Range<usize>) -> Vec<String> {
        let parts = self.parts(range);
        let Some(select) = parts
            .iter()
            .position(|part| self.part_word(Some(part), &["SELECT"]))
        else {
            return Vec::new();
        };
        let mut names = Vec::new();
        let mut last = None;
        for part in parts.iter().skip(select + 1) {
            let ends = self.part_word(Some(part), &["FROM"])
                || self.part_word(Some(part), SET_OPERATORS)
                || self.part_word(Some(part), SOURCE_ENDS);
            let comma = matches!(part, Part::Token(index)
                if self.is(*index, Kind::Comma));
            if ends || comma {
                names.extend(last.take());
                if ends {
                    break;
                }
            } else {
                last = self.name(Some(part));
            }
        }
        names.extend(last);
        names
    }

    fn named_queries(&self, range: Range<usize>) -> Vec<TableUse> {
        let parts = self.parts(range);
        let mut queries = Vec::new();
        if !self.part_word(parts.first(), &["WITH"]) {
            return queries;
        }
        let mut at = 1;
        if self.part_word(parts.get(at), &["RECURSIVE"]) {
            at += 1;
        }
        while let Some(name) = self.name(parts.get(at)) {
            at += 1;
            let mut columns = None;
            if let Some(Part::Group(start, end)) = parts.get(at) {
                let listed = (*start..*end)
                    .filter_map(|index| self.name(Some(&Part::Token(index))))
                    .collect();
                columns = Some(listed);
                at += 1;
            }
            while self.part_word(parts.get(at), &["AS", "NOT", "MATERIALIZED"]) {
                at += 1;
            }
            let Some(Part::Group(start, end)) = parts.get(at) else {
                break;
            };
            queries.push(TableUse {
                path: vec![name],
                alias: None,
                columns: columns.or_else(|| Some(self.output_names(*start..*end))),
            });
            at += 1;
            let comma = matches!(parts.get(at), Some(Part::Token(index))
                if self.is(*index, Kind::Comma));
            if !comma || queries.len() == MAX_SCOPE_TABLES {
                break;
            }
            at += 1;
        }
        queries
    }

    fn place(&self, level: Range<usize>, cursor: usize) -> Place {
        let end = self
            .tokens
            .partition_point(|token| token.start < cursor)
            .clamp(level.start, level.end);
        let parts = self.parts(level.start..end);
        let Some(last) = parts.last() else {
            return if level.start > 0 {
                Place::Column
            } else {
                Place::Other
            };
        };
        if self.part_word(Some(last), SOURCE_STARTS) || self.part_word(Some(last), SOURCE_PREFIXES)
        {
            return Place::Relation;
        }
        if self.part_word(Some(last), &["ON"]) {
            return Place::JoinCondition;
        }
        let clause = parts.iter().rev().find(|part| {
            self.part_word(Some(part), SOURCE_STARTS)
                || self.part_word(Some(part), COLUMN_CLAUSES)
                || self.part_word(Some(part), &["LIMIT", "OFFSET"])
        });
        let comma = matches!(last, Part::Token(index)
            if self.is(*index, Kind::Comma));
        match clause {
            Some(_) if self.part_word(clause, &["FROM", "JOIN"]) && comma => Place::Relation,
            Some(_) if self.part_word(clause, COLUMN_CLAUSES) => Place::Column,
            Some(_) => Place::Other,
            None if level.start > 0 => Place::Column,
            None => Place::Other,
        }
    }
}

fn unquote(text: &str) -> Option<String> {
    let open = text.chars().next()?;
    let close = match open {
        '"' | '`' => open,
        '[' => ']',
        _ => return None,
    };
    let inner = text.get(1..text.len().checked_sub(1)?)?;
    let doubled = [close, close].iter().collect::<String>();
    Some(inner.replace(&doubled, &close.to_string()))
}

fn statement_tokens(sql: &str, cursor: usize, dialect: SqlDialect) -> Vec<Token<'_>> {
    let Some(range) = statement_ranges(sql, dialect)
        .into_iter()
        .rfind(|range| range.start <= cursor)
        .filter(|range| {
            cursor < range.end || !sql.get(range.clone()).unwrap_or_default().ends_with(';')
        })
    else {
        return Vec::new();
    };
    let mut tokens = lex(sql.get(range.clone()).unwrap_or_default(), dialect)
        .or_else(|_| lex(sql.get(range.start..cursor).unwrap_or_default(), dialect))
        .unwrap_or_default();
    tokens.retain(|token| !matches!(token.kind, Kind::LineComment | Kind::BlockComment));
    for token in &mut tokens {
        token.start += range.start;
    }
    tokens
}

pub(crate) fn completion_scope(sql: &str, start: usize, dialect: SqlDialect) -> Scope {
    let statement = Statement::new(statement_tokens(sql, start, dialect));
    if statement.tokens.is_empty() {
        return Scope::default();
    }
    let levels = statement.enclosing(start);
    let mut scope = Scope::default();
    if let Some(level) = levels.first() {
        scope.place = statement.place(level.clone(), start);
    }
    let outermost = levels.len().saturating_sub(1);
    for (depth, level) in levels.into_iter().enumerate() {
        if depth != outermost && !statement.is_query(level.start) {
            continue;
        }
        scope
            .named_queries
            .extend(statement.named_queries(level.clone()));
        let sources = statement.sources(statement.segment(level, start));
        if scope.tables.is_empty() {
            scope.joined = sources.iter().rposition(|(position, _)| *position < start);
        }
        scope
            .tables
            .extend(sources.into_iter().map(|(_, table)| table));
    }
    scope.tables.truncate(MAX_SCOPE_TABLES);
    scope
}
