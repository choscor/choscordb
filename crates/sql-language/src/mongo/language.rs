use super::layout::{layout, minify};
use super::lexer::{Lexed, Token, TokenKind, lex};
use super::parser::{MongoArgument, MongoCall, MongoStatement, MongoValue, parse_mongo};
use super::write::{document, mongo_collection};
use crate::language::QueryLanguage;
use crate::{
    Completion, CompletionKind, EditError, FormatOptions, FormatStyle, HighlightKind,
    HighlightSpan, RowLimit, Safety, TemplateKind,
};
use std::ops::Range;

pub(crate) struct MongoShell;

const READ_METHODS: &[&str] = &[
    "aggregate",
    "countDocuments",
    "distinct",
    "estimatedDocumentCount",
    "find",
    "findOne",
    "getCollectionInfos",
    "getCollectionNames",
    "getIndexes",
    "stats",
    "version",
];

const FILTERED_WRITES: &[&str] = &[
    "deleteMany",
    "deleteOne",
    "findOneAndDelete",
    "findOneAndReplace",
    "findOneAndUpdate",
    "replaceOne",
    "updateMany",
    "updateOne",
];

const ORDINARY_WRITES: &[&str] = &[
    "createCollection",
    "createIndex",
    "createView",
    "insertMany",
    "insertOne",
];

const CURSOR_METHODS: &[&str] = &[
    "allowDiskUse",
    "batchSize",
    "collation",
    "comment",
    "count",
    "explain",
    "hint",
    "limit",
    "max",
    "maxTimeMS",
    "min",
    "pretty",
    "skip",
    "sort",
    "toArray",
];

const READ_COMMANDS: &[&str] = &[
    "buildInfo",
    "collStats",
    "connectionStatus",
    "count",
    "currentOp",
    "dbStats",
    "distinct",
    "explain",
    "find",
    "getCmdLineOpts",
    "getLog",
    "getParameter",
    "hello",
    "hostInfo",
    "listCollections",
    "listDatabases",
    "listIndexes",
    "ping",
    "rolesInfo",
    "serverStatus",
    "top",
    "usersInfo",
];

const LITERALS: &[&str] = &["true", "false", "null", "new", "db", "use", "show"];

const COMPLETIONS: &[&str] = &[
    "$addFields",
    "$and",
    "$avg",
    "$count",
    "$elemMatch",
    "$eq",
    "$exists",
    "$facet",
    "$first",
    "$group",
    "$gt",
    "$gte",
    "$in",
    "$inc",
    "$last",
    "$limit",
    "$lookup",
    "$lt",
    "$lte",
    "$match",
    "$max",
    "$merge",
    "$min",
    "$ne",
    "$nin",
    "$not",
    "$or",
    "$out",
    "$project",
    "$pull",
    "$push",
    "$regex",
    "$set",
    "$skip",
    "$sort",
    "$sum",
    "$unset",
    "$unwind",
    "ISODate",
    "NumberDecimal",
    "NumberInt",
    "NumberLong",
    "ObjectId",
    "UUID",
    "adminCommand",
    "aggregate",
    "countDocuments",
    "createCollection",
    "createIndex",
    "createView",
    "db",
    "deleteMany",
    "deleteOne",
    "distinct",
    "drop",
    "dropDatabase",
    "dropIndex",
    "estimatedDocumentCount",
    "explain",
    "false",
    "find",
    "findOne",
    "findOneAndDelete",
    "findOneAndReplace",
    "findOneAndUpdate",
    "getCollection",
    "getCollectionNames",
    "getIndexes",
    "getSiblingDB",
    "insertMany",
    "insertOne",
    "limit",
    "null",
    "renameCollection",
    "replaceOne",
    "runCommand",
    "show",
    "skip",
    "sort",
    "stats",
    "true",
    "updateMany",
    "updateOne",
    "use",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Read,
    Write,
    Confirm,
}

fn entries(argument: Option<&MongoArgument>) -> &[(String, MongoValue)] {
    match argument.map(|argument| &argument.value) {
        Some(MongoValue::Document(entries)) => entries,
        _ => &[],
    }
}

fn writes_results(pipeline: Option<&MongoValue>) -> bool {
    match pipeline {
        Some(MongoValue::Array(stages)) => stages.iter().any(|stage| match stage {
            MongoValue::Document(stage) => stage
                .iter()
                .any(|(name, _)| matches!(name.as_str(), "$out" | "$merge")),
            _ => true,
        }),
        _ => true,
    }
}

fn command_effect(argument: Option<&MongoArgument>) -> Effect {
    let fields = entries(argument);
    let pipeline = fields.iter().find(|(name, _)| name == "pipeline");
    match fields.first().map(|(name, _)| name.as_str()) {
        Some("aggregate") if !writes_results(pipeline.map(|(_, value)| value)) => Effect::Read,
        Some(name) if READ_COMMANDS.contains(&name) => Effect::Read,
        _ => Effect::Confirm,
    }
}

fn call_effect(call: &MongoCall) -> Effect {
    let name = call.name.as_str();
    let first = call.arguments.first();
    match name {
        "aggregate" if writes_results(first.map(|argument| &argument.value)) => Effect::Confirm,
        "runCommand" | "adminCommand" => command_effect(first),
        _ if READ_METHODS.contains(&name) => Effect::Read,
        _ if ORDINARY_WRITES.contains(&name) => Effect::Write,
        _ if FILTERED_WRITES.contains(&name) && !entries(first).is_empty() => Effect::Write,
        _ => Effect::Confirm,
    }
}

fn effect(text: &str) -> Effect {
    let command = match parse_mongo(text) {
        Ok(MongoStatement::Command(command)) => command,
        Ok(MongoStatement::Use(_) | MongoStatement::Show(_)) => return Effect::Read,
        Err(_) => return Effect::Confirm,
    };
    let Some((first, rest)) = command.calls.split_first() else {
        return Effect::Confirm;
    };
    if rest
        .iter()
        .any(|call| !CURSOR_METHODS.contains(&call.name.as_str()))
    {
        return Effect::Confirm;
    }
    call_effect(first)
}

fn statement_starts(tokens: &[Token]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut depth = 0usize;
    let mut previous: Option<&Token> = None;
    let mut line_start = None;
    for (index, token) in tokens.iter().enumerate() {
        if token.newline_before {
            line_start.get_or_insert(index);
        }
        if token.comment() {
            continue;
        }
        let split = previous.is_some_and(|previous| {
            previous.is(';')
                || (line_start.is_some() && !token.is('.') && !token.is(';') && !previous.is('.'))
        });
        if depth == 0 && split {
            let ended = previous.is_some_and(|previous| previous.is(';'));
            let after = tokens
                .iter()
                .take(index)
                .rposition(|token| !token.comment())
                .map_or(index, |last| last + 1);
            starts.push(if ended {
                after
            } else {
                line_start.unwrap_or(index)
            });
        }
        match token.kind {
            TokenKind::Punctuation('(' | '[' | '{') => depth += 1,
            TokenKind::Punctuation(')' | ']' | '}') => depth = depth.saturating_sub(1),
            _ => {}
        }
        previous = Some(token);
        line_start = None;
    }
    starts
}

fn limited(text: &str, range: Range<usize>, insert: &str, limit: u32) -> RowLimit {
    let mut sql = text.to_owned();
    sql.replace_range(range, insert);
    RowLimit {
        sql,
        applied: Some(limit),
    }
}

fn find_limit(text: &str, calls: &[MongoCall], limit: u32) -> Option<RowLimit> {
    let (find, rest) = calls.split_first()?;
    let stops = |call: &MongoCall| matches!(call.name.as_str(), "count" | "explain");
    if find.arguments.len() > 2 || rest.iter().any(stops) {
        return None;
    }
    let Some(call) = rest.iter().rfind(|call| call.name == "limit") else {
        let end = find.range.end;
        return Some(limited(text, end..end, &format!(".limit({limit})"), limit));
    };
    let argument = call.arguments.first()?;
    match argument.value {
        MongoValue::Integer(count) if count == 0 || count.unsigned_abs() > u64::from(limit) => {
            let range = argument.range.clone();
            Some(limited(text, range, &limit.to_string(), limit))
        }
        _ => None,
    }
}

fn aggregate_limit(text: &str, calls: &[MongoCall], limit: u32) -> Option<RowLimit> {
    let [aggregate, rest @ ..] = calls else {
        return None;
    };
    let pipeline = aggregate.arguments.first()?;
    if writes_results(Some(&pipeline.value)) || rest.iter().any(|call| call.name == "explain") {
        return None;
    }
    let MongoValue::Array(stages) = &pipeline.value else {
        return None;
    };
    let small = |stage: &MongoValue| match stage {
        MongoValue::Document(stage) => matches!(
            stage.first(),
            Some((name, MongoValue::Integer(count)))
                if name == "$limit" && *count <= i64::from(limit)
        ),
        _ => false,
    };
    if stages.last().is_some_and(small) {
        return None;
    }
    let close = pipeline.range.end - 1;
    let tokens = lex(text).tokens;
    let last = tokens
        .iter()
        .rfind(|token| !token.comment() && token.range.end <= close)?;
    let comma = if last.is('[') && stages.is_empty() || last.is(',') {
        ""
    } else {
        ","
    };
    let at = last.range.end;
    Some(limited(
        text,
        at..at,
        &format!("{comma} {{ $limit: {limit} }}"),
        limit,
    ))
}

fn token_highlight(text: &str, token: &Token) -> Option<HighlightKind> {
    match token.kind {
        TokenKind::LineComment | TokenKind::BlockComment => Some(HighlightKind::Comment),
        TokenKind::Text(_) | TokenKind::Regex { .. } => Some(HighlightKind::String),
        TokenKind::Number => Some(HighlightKind::Number),
        TokenKind::Word => {
            let word = text.get(token.range.clone())?;
            let keyword = word.starts_with('$')
                || LITERALS.contains(&word)
                || COMPLETIONS.binary_search(&word).is_ok();
            keyword.then_some(HighlightKind::Keyword)
        }
        TokenKind::Punctuation(_) => None,
    }
}

impl QueryLanguage for MongoShell {
    fn statement_ranges(&self, text: &str) -> Vec<Range<usize>> {
        let Lexed { tokens, error } = lex(text);
        let starts = statement_starts(&tokens);
        let mut edges = vec![0];
        edges.extend(starts);
        edges.push(tokens.len());
        let broken = error.is_some();
        let mut ranges: Vec<_> = edges
            .windows(2)
            .filter_map(|edge| {
                let tokens = tokens.get(*edge.first()?..*edge.last()?)?;
                let code = |token: &Token| !token.comment() && !token.is(';');
                let last = tokens.last()?;
                let first = tokens.first()?;
                tokens
                    .iter()
                    .any(code)
                    .then_some(first.range.start..last.range.end)
            })
            .collect();
        if broken {
            let end = text.trim_end().len();
            match ranges.last_mut() {
                Some(last) => last.end = end,
                None => ranges.push(text.len() - text.trim_start().len()..end),
            }
        }
        ranges
    }

    fn classify(&self, text: &str) -> Safety {
        let confirm = self
            .statement_ranges(text)
            .into_iter()
            .filter_map(|range| text.get(range))
            .any(|statement| effect(statement) == Effect::Confirm);
        if confirm {
            Safety::ConfirmationRequired
        } else {
            Safety::Ordinary
        }
    }

    fn reads_only(&self, text: &str) -> bool {
        let ranges = self.statement_ranges(text);
        !ranges.is_empty()
            && ranges
                .into_iter()
                .filter_map(|range| text.get(range))
                .all(|statement| effect(statement) == Effect::Read)
    }

    fn apply_row_limit(&self, text: &str, limit: u32) -> RowLimit {
        let applied = match parse_mongo(text) {
            Ok(MongoStatement::Command(command)) if limit > 0 => {
                match command.calls.first().map(|call| call.name.as_str()) {
                    Some("find") => find_limit(text, &command.calls, limit),
                    Some("aggregate") => aggregate_limit(text, &command.calls, limit),
                    _ => None,
                }
            }
            _ => None,
        };
        applied.unwrap_or_else(|| RowLimit {
            sql: text.to_owned(),
            applied: None,
        })
    }

    fn format(
        &self,
        text: &str,
        options: FormatOptions,
        style: FormatStyle,
    ) -> Result<String, EditError> {
        let Lexed { tokens, error } = lex(text);
        if error.is_some() {
            return Err(EditError::Unterminated);
        }
        let formatted = match style {
            FormatStyle::Pretty => layout(text, &tokens, options.indent),
            FormatStyle::Minify => minify(text, &tokens),
        };
        let after = lex(&formatted);
        let same = after.error.is_none()
            && after
                .tokens
                .iter()
                .map(|token| formatted.get(token.range.clone()).map(str::trim_end))
                .eq(tokens
                    .iter()
                    .map(|token| text.get(token.range.clone()).map(str::trim_end)))
            && self.statement_ranges(&formatted).len() == self.statement_ranges(text).len();
        if same {
            Ok(formatted)
        } else {
            Err(EditError::ChangedMeaning)
        }
    }

    fn highlight(&self, text: &str) -> Vec<HighlightSpan> {
        let Lexed { tokens, error } = lex(text);
        let mut spans: Vec<_> = tokens
            .into_iter()
            .filter_map(|token| {
                Some(HighlightSpan {
                    kind: token_highlight(text, &token)?,
                    range: token.range,
                })
            })
            .collect();
        if let Some(error) = error {
            let comment = text
                .get(error.offset..)
                .is_some_and(|rest| rest.starts_with("/*"));
            spans.push(HighlightSpan {
                range: error.offset..text.len(),
                kind: if comment {
                    HighlightKind::Comment
                } else {
                    HighlightKind::String
                },
            });
        }
        spans
    }

    fn completion_context(&self, text: &str) -> Option<Range<usize>> {
        let Lexed { tokens, error } = lex(text);
        if error.is_some() {
            return None;
        }
        let end = text.len();
        match tokens.last() {
            Some(token) if token.kind == TokenKind::LineComment => None,
            Some(token) if token.kind == TokenKind::Word && token.range.end == end => {
                Some(token.range.clone())
            }
            _ => Some(end..end),
        }
    }

    fn line_comment(&self) -> &'static str {
        "//"
    }

    fn keywords(&self) -> &'static [&'static str] {
        COMPLETIONS
    }

    fn object_text(&self, item: &Completion) -> String {
        match item.kind {
            CompletionKind::Schema | CompletionKind::Table | CompletionKind::Column => {
                item.label.clone()
            }
            CompletionKind::Keyword | CompletionKind::Snippet | CompletionKind::Join => {
                item.insert_text.clone()
            }
        }
    }

    fn template(&self, kind: TemplateKind, path: &[String], columns: &[&str]) -> String {
        const GUIDANCE: &str = "// Replace each null with a value before running.\n";
        let target = mongo_collection(path);
        let fields = |names: &[&str]| document(names.iter().map(|name| (*name, "null".to_owned())));
        match kind {
            TemplateKind::Select => format!("{target}.find({{}});"),
            TemplateKind::Insert => {
                format!("{GUIDANCE}{target}.insertOne({});", fields(columns))
            }
            TemplateKind::Update => {
                let changed: Vec<_> = columns
                    .iter()
                    .copied()
                    .filter(|name| *name != "_id")
                    .collect();
                format!(
                    "{GUIDANCE}{target}.updateOne({{ _id: /* value */ }}, {{ $set: {} }});",
                    fields(&changed)
                )
            }
            TemplateKind::Delete => format!("{target}.deleteOne({{ _id: /* value */ }});"),
        }
    }
}
