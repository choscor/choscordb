use super::{
    commands::{Effect, effect, known, names},
    words::{Line, Script, Word, read, redis_word},
};
use crate::{
    Completion, CompletionKind, EditError, FormatOptions, FormatStyle, HighlightKind,
    HighlightSpan, RowLimit, Safety, TemplateKind, language::QueryLanguage,
};
use std::ops::Range;

pub(crate) struct RedisCli;

fn range(line: &Line) -> Option<Range<usize>> {
    Some(line.words.first()?.range.start..line.words.last()?.range.end)
}

fn command(line: &Line) -> Vec<Vec<u8>> {
    line.words.iter().map(|word| word.bytes.clone()).collect()
}

fn effects(text: &str) -> Vec<Effect> {
    let Script { lines, error } = read(text);
    let mut effects: Vec<_> = lines
        .iter()
        .filter(|line| !line.words.is_empty())
        .map(|line| effect(&command(line)))
        .collect();
    if error.is_some() {
        effects.push(Effect::Confirm);
    }
    effects
}

fn number(word: &Word) -> bool {
    std::str::from_utf8(&word.bytes).is_ok_and(|text| text.parse::<f64>().is_ok())
}

fn line_spans(line: Line) -> Vec<HighlightSpan> {
    let mut spans: Vec<_> = line
        .words
        .into_iter()
        .enumerate()
        .filter_map(|(index, word)| {
            let kind = if word.quoted {
                HighlightKind::String
            } else if index == 0 && known(&String::from_utf8_lossy(&word.bytes)) {
                HighlightKind::Keyword
            } else if number(&word) {
                HighlightKind::Number
            } else {
                return None;
            };
            Some(HighlightSpan {
                kind,
                range: word.range,
            })
        })
        .collect();
    spans.extend(line.comment.map(|range| HighlightSpan {
        kind: HighlightKind::Comment,
        range,
    }));
    spans
}

fn pattern(path: &[String]) -> &str {
    path.last().map_or("*", String::as_str)
}

pub(crate) fn scan(path: &[String], count: u32) -> String {
    format!(
        "SCAN 0 MATCH {} COUNT {count}",
        redis_word(pattern(path).as_bytes())
    )
}

impl QueryLanguage for RedisCli {
    fn statement_ranges(&self, text: &str) -> Vec<Range<usize>> {
        let Script { lines, error } = read(text);
        let mut ranges: Vec<_> = lines.iter().filter_map(range).collect();
        if let Some(error) = error {
            let start = lines
                .last()
                .and_then(range)
                .map_or(error.offset, |range| range.start);
            ranges.retain(|range| range.start < start);
            ranges.push(start..text.trim_end().len());
        }
        ranges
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

    fn apply_row_limit(&self, text: &str, _limit: u32) -> RowLimit {
        RowLimit {
            sql: text.to_owned(),
            applied: None,
        }
    }

    fn format(
        &self,
        text: &str,
        _options: FormatOptions,
        style: FormatStyle,
    ) -> Result<String, EditError> {
        let Script { lines, error } = read(text);
        if error.is_some() {
            return Err(EditError::Unterminated);
        }
        let mut output = Vec::new();
        for line in lines {
            if let Some(comment) = line.comment {
                output.push(text.get(comment).unwrap_or_default().trim_end().to_owned());
                continue;
            }
            let words: Vec<_> = line
                .words
                .iter()
                .enumerate()
                .map(|(index, word)| {
                    let written = text.get(word.range.clone()).unwrap_or_default();
                    if index == 0 && known(written) {
                        written.to_ascii_uppercase()
                    } else {
                        written.to_owned()
                    }
                })
                .collect();
            if !words.is_empty() || style == FormatStyle::Pretty {
                output.push(words.join(" "));
            }
        }
        Ok(output.join("\n"))
    }

    fn highlight(&self, text: &str) -> Vec<HighlightSpan> {
        let Script { lines, error } = read(text);
        let mut spans: Vec<_> = lines.into_iter().flat_map(line_spans).collect();
        spans.extend(error.map(|error| HighlightSpan {
            kind: HighlightKind::String,
            range: error.offset..text.len(),
        }));
        spans
    }

    fn completion_context(&self, text: &str) -> Option<Range<usize>> {
        let Script { lines, error } = read(text);
        let line = lines.last()?;
        if error.is_some() || line.comment.is_some() {
            return None;
        }
        let end = text.len();
        match line.words.last() {
            Some(word) if word.range.end == end => (!word.quoted).then(|| word.range.clone()),
            _ => Some(end..end),
        }
    }

    fn line_comment(&self) -> &'static str {
        "#"
    }

    fn keywords(&self) -> &'static [&'static str] {
        names()
    }

    fn object_text(&self, item: &Completion) -> String {
        match item.kind {
            CompletionKind::Schema | CompletionKind::Table | CompletionKind::Column => {
                redis_word(item.label.as_bytes())
            }
            CompletionKind::Keyword | CompletionKind::Snippet | CompletionKind::Join => {
                item.insert_text.clone()
            }
        }
    }

    fn template(&self, kind: TemplateKind, path: &[String], _columns: &[&str]) -> String {
        match kind {
            TemplateKind::Select => scan(path, 100),
            TemplateKind::Insert => {
                "# Replace key and value before running.\nSET key value NX".into()
            }
            TemplateKind::Update => {
                "# Replace key and value before running.\nSET key value XX KEEPTTL".into()
            }
            TemplateKind::Delete => "# Replace key before running.\nDEL key".into(),
        }
    }
}
