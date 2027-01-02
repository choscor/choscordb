use super::request::{
    Block, ElasticRequest, Line, blocks, body, elastic_path, parse_elastic, read,
};
use crate::{
    Completion, CompletionKind, EditError, FormatOptions, FormatStyle, HighlightKind,
    HighlightSpan, RowLimit, Safety, TemplateKind, language::QueryLanguage,
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::ops::Range;

pub(crate) struct ElasticConsole;

const READ_ENDPOINTS: &[&str] = &[
    "_analyze",
    "_cat",
    "_count",
    "_eql",
    "_explain",
    "_field_caps",
    "_mget",
    "_msearch",
    "_pit",
    "_query",
    "_rank_eval",
    "_search",
    "_sql",
    "_termvectors",
    "_validate",
];

const WRITE_ENDPOINTS: &[&str] = &[
    "_bulk", "_create", "_doc", "_flush", "_mapping", "_refresh", "_update",
];

const KEYWORDS: &[&str] = &[
    "DELETE",
    "GET",
    "HEAD",
    "POST",
    "PUT",
    "_aliases",
    "_analyze",
    "_bulk",
    "_cat/indices",
    "_cluster/health",
    "_count",
    "_create",
    "_delete_by_query",
    "_doc",
    "_mapping",
    "_query",
    "_refresh",
    "_reindex",
    "_search",
    "_settings",
    "_sql",
    "_update",
    "_update_by_query",
    "aggs",
    "avg",
    "bool",
    "cardinality",
    "date_histogram",
    "exists",
    "field",
    "filter",
    "from",
    "fuzzy",
    "histogram",
    "ids",
    "lt",
    "lte",
    "gt",
    "gte",
    "match",
    "match_all",
    "match_phrase",
    "max",
    "min",
    "multi_match",
    "must",
    "must_not",
    "order",
    "prefix",
    "query",
    "query_string",
    "range",
    "regexp",
    "should",
    "size",
    "sort",
    "sum",
    "term",
    "terms",
    "wildcard",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Read,
    Write,
    Confirm,
    Refused,
}

fn effect(request: &ElasticRequest) -> Effect {
    let endpoint = request.endpoint();
    match request.method {
        "GET" | "HEAD" => Effect::Read,
        "POST" if READ_ENDPOINTS.contains(&endpoint) => Effect::Read,
        "POST" | "PUT" if WRITE_ENDPOINTS.contains(&endpoint) => Effect::Write,
        "PUT" if endpoint.is_empty() => Effect::Write,
        "DELETE" if endpoint == "_doc" => Effect::Write,
        _ => Effect::Confirm,
    }
}

fn effects(text: &str) -> Vec<Effect> {
    blocks(text)
        .iter()
        .filter_map(|block| text.get(block.range.clone()))
        .map(|text| parse_elastic(text).map_or(Effect::Refused, |request| effect(&request)))
        .collect()
}

fn json_spans(text: &str, range: Range<usize>, spans: &mut Vec<HighlightSpan>) {
    let Some(source) = text.get(range.clone()) else {
        return;
    };
    let mut characters = source.char_indices().peekable();
    while let Some((start, character)) = characters.next() {
        let mut end = start + character.len_utf8();
        let kind = if character == '"' {
            let mut escaped = false;
            for (at, next) in characters.by_ref() {
                end = at + next.len_utf8();
                match next {
                    '"' if !escaped => break,
                    '\\' => escaped = !escaped,
                    _ => escaped = false,
                }
            }
            HighlightKind::String
        } else if character.is_ascii_alphanumeric() || character == '-' {
            while let Some((at, next)) = characters
                .next_if(|(_, next)| next.is_ascii_alphanumeric() || "+-.".contains(*next))
            {
                end = at + next.len_utf8();
            }
            if source
                .get(start..end)
                .is_some_and(|word| matches!(word, "true" | "false" | "null"))
            {
                HighlightKind::Keyword
            } else if character.is_ascii_digit() || character == '-' {
                HighlightKind::Number
            } else {
                continue;
            }
        } else {
            continue;
        };
        spans.push(HighlightSpan {
            kind,
            range: range.start + start..range.start + end,
        });
    }
}

fn documents(body: &str) -> Option<Vec<Value>> {
    serde_json::Deserializer::from_str(body)
        .into_iter()
        .collect::<Result<_, _>>()
        .ok()
}

fn pretty(value: &Value, options: FormatOptions) -> Option<String> {
    let indent = " ".repeat(usize::from(options.indent));
    let mut output = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut serializer = serde_json::Serializer::with_formatter(&mut output, formatter);
    value.serialize(&mut serializer).ok()?;
    String::from_utf8(output).ok()
}

fn formatted(
    text: &str,
    block: &Block,
    options: FormatOptions,
    style: FormatStyle,
) -> Result<String, EditError> {
    let written = |range: &Range<usize>| text.get(range.clone()).unwrap_or_default();
    let mut output = format!(
        "{} {}",
        written(&block.method).to_ascii_uppercase(),
        written(&block.path)
    );
    let found = documents(&body(text, block)).ok_or(EditError::Unterminated)?;
    let single = found.len() == 1;
    for value in &found {
        output.push('\n');
        if single && style == FormatStyle::Pretty {
            output.push_str(&pretty(value, options).ok_or(EditError::Unterminated)?);
        } else {
            output.push_str(&value.to_string());
        }
    }
    Ok(output)
}

fn word(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '*' | '@')
}

fn sample(columns: &[&str]) -> Value {
    let fields: Map<_, _> = columns
        .iter()
        .filter(|name| **name != "_id")
        .map(|name| ((*name).to_owned(), Value::Null))
        .collect();
    if fields.is_empty() {
        serde_json::json!({ "field": "value" })
    } else {
        Value::Object(fields)
    }
}

pub(super) fn search(index: &str, limit: Option<u32>) -> String {
    match limit {
        Some(limit) => format!(
            "GET /{}/_search\n{{\"size\": {limit}}}",
            elastic_path(index)
        ),
        None => format!(
            "GET /{}/_search?scroll=5m\n{{\"size\": 1000}}",
            elastic_path(index)
        ),
    }
}

impl QueryLanguage for ElasticConsole {
    fn statement_ranges(&self, text: &str) -> Vec<Range<usize>> {
        blocks(text).into_iter().map(|block| block.range).collect()
    }

    fn classify(&self, text: &str) -> Safety {
        if effects(text).contains(&Effect::Confirm) {
            Safety::ConfirmationRequired
        } else {
            Safety::Ordinary
        }
    }

    fn reads_only(&self, text: &str) -> bool {
        let effects = effects(text);
        !effects.is_empty() && effects.iter().all(|effect| *effect == Effect::Read)
    }

    fn apply_row_limit(&self, text: &str, limit: u32) -> RowLimit {
        let unchanged = || RowLimit {
            sql: text.to_owned(),
            applied: None,
        };
        let Ok(request) = parse_elastic(text) else {
            return unchanged();
        };
        let Ok(Value::Object(mut body)) = serde_json::from_str(&request.body) else {
            return unchanged();
        };
        let larger = body
            .get("size")
            .and_then(Value::as_u64)
            .is_some_and(|size| size > u64::from(limit));
        if request.endpoint() != "_search" || request.parameter("scroll").is_some() || !larger {
            return unchanged();
        }
        body.insert("size".into(), limit.into());
        RowLimit {
            sql: format!(
                "{} {}\n{}",
                request.method,
                request.path,
                Value::Object(body)
            ),
            applied: Some(limit),
        }
    }

    fn format(
        &self,
        text: &str,
        options: FormatOptions,
        style: FormatStyle,
    ) -> Result<String, EditError> {
        let written = read(text)
            .iter()
            .map(|line| match line {
                Line::Request(block) => formatted(text, block, options, style),
                Line::Comment(range) => Ok(text.get(range.clone()).unwrap_or_default().to_owned()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(written.join(if style == FormatStyle::Pretty {
            "\n\n"
        } else {
            "\n"
        }))
    }

    fn highlight(&self, text: &str) -> Vec<HighlightSpan> {
        let mut spans = Vec::new();
        for line in read(text) {
            match line {
                Line::Comment(range) => spans.push(HighlightSpan {
                    kind: HighlightKind::Comment,
                    range,
                }),
                Line::Request(block) => {
                    if !block.method.is_empty() {
                        spans.push(HighlightSpan {
                            kind: HighlightKind::Keyword,
                            range: block.method,
                        });
                    }
                    json_spans(text, block.body, &mut spans);
                }
            }
        }
        spans.sort_by_key(|span| span.range.start);
        spans
    }

    fn completion_context(&self, text: &str) -> Option<Range<usize>> {
        let line = text.rsplit('\n').next().unwrap_or_default().trim_start();
        if line.starts_with('#') || line.starts_with("//") {
            return None;
        }
        let start = text
            .char_indices()
            .rev()
            .take_while(|(_, character)| word(*character))
            .last()
            .map_or(text.len(), |(start, _)| start);
        Some(start..text.len())
    }

    fn line_comment(&self) -> &'static str {
        "#"
    }

    fn keywords(&self) -> &'static [&'static str] {
        KEYWORDS
    }

    fn object_text(&self, item: &Completion) -> String {
        match item.kind {
            CompletionKind::Schema | CompletionKind::Table => elastic_path(&item.label),
            CompletionKind::Column => item.label.clone(),
            CompletionKind::Keyword | CompletionKind::Snippet | CompletionKind::Join => {
                item.insert_text.clone()
            }
        }
    }

    fn template(&self, kind: TemplateKind, path: &[String], columns: &[&str]) -> String {
        let index = path.last().map_or("", String::as_str);
        let written = elastic_path(index);
        match kind {
            TemplateKind::Select => search(index, Some(100)),
            TemplateKind::Insert => format!("POST /{written}/_doc\n{:#}", sample(columns)),
            TemplateKind::Update => format!(
                "POST /{written}/_update/id\n{:#}",
                serde_json::json!({ "doc": sample(columns) })
            ),
            TemplateKind::Delete => format!("DELETE /{written}/_doc/id"),
        }
    }
}
