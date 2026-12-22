use crate::format::{Kind, Token, clamp_limit, lex};
use crate::reads_only::{code_tokens, ends_statement};
use crate::{RowLimit, Safety, SqlDialect};

const READ_STARTS: &[&str] = &[
    "SELECT", "WITH", "FROM", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "EXISTS",
];

const ORDINARY_STARTS: &[&str] = &[
    "WITH", "INSERT", "CREATE", "ALTER", "DELETE", "UPDATE", "SET", "USE",
];

const REPLACED_WITHOUT_DATA_LOSS: &[&str] = &["VIEW", "FUNCTION"];

const CONFIRMED_ALTER_WORDS: &[&str] = &[
    "CLEAR", "DETACH", "FORGET", "FREEZE", "MOVE", "REPLACE", "TTL", "UNFREEZE",
];

const LIMIT_TAIL: &[&str] = &["SETTINGS", "FORMAT", "INTO"];

pub(crate) fn hash_comment(b: &[u8], i: usize) -> bool {
    matches!(b.get(i..), Some([b'#', b' ' | b'!', ..]))
}

fn is(token: Option<&&Token<'_>>, word: &str) -> bool {
    token.is_some_and(|token| token.kind == Kind::Word && token.text.eq_ignore_ascii_case(word))
}

fn one_of(token: Option<&&Token<'_>>, words: &[&str]) -> bool {
    words.iter().any(|word| is(token, word))
}

fn parallel(tokens: &[&Token<'_>]) -> bool {
    tokens
        .windows(2)
        .any(|pair| is(pair.first(), "PARALLEL") && is(pair.get(1), "WITH"))
}

fn inserts(tokens: &[&Token<'_>]) -> bool {
    tokens
        .windows(2)
        .any(|pair| is(pair.first(), "INSERT") && is(pair.get(1), "INTO"))
}

pub(crate) fn statement_reads_only(tokens: &[&Token<'_>]) -> bool {
    tokens.is_empty()
        || (one_of(tokens.first(), READ_STARTS)
            && !parallel(tokens)
            && !inserts(tokens)
            && !tokens
                .windows(2)
                .any(|pair| is(pair.first(), "INTO") && is(pair.get(1), "OUTFILE")))
}

fn command_word(tokens: &[&Token<'_>], index: usize) -> bool {
    tokens
        .get(index + 1)
        .is_none_or(|next| next.kind != Kind::Open)
        && !index
            .checked_sub(1)
            .and_then(|previous| tokens.get(previous))
            .is_some_and(|previous| previous.kind == Kind::Dot)
}

fn constant(token: &Token<'_>) -> bool {
    match token.kind {
        Kind::Word => ["TRUE", "FALSE", "AND", "OR", "NOT", "NULL"]
            .iter()
            .any(|word| token.text.eq_ignore_ascii_case(word)),
        Kind::Literal => token.text.starts_with('\''),
        _ => true,
    }
}

fn changes_every_row(tokens: &[&Token<'_>]) -> bool {
    let mut condition = tokens.iter().skip_while(|token| !is(Some(token), "WHERE"));
    condition.next();
    condition
        .take_while(|token| !token.text.eq_ignore_ascii_case("SETTINGS"))
        .all(|token| constant(token))
}

fn row_change_unconfined(tokens: &[&Token<'_>]) -> bool {
    let changes: Vec<usize> = (0..tokens.len())
        .filter(|index| one_of(tokens.get(*index), &["DELETE", "UPDATE"]))
        .filter(|index| command_word(tokens, *index))
        .collect();
    changes.iter().enumerate().any(|(order, start)| {
        let end = changes.get(order + 1).copied().unwrap_or(tokens.len());
        tokens.get(start + 1..end).is_some_and(changes_every_row)
    })
}

fn confirmation_required(tokens: &[&Token<'_>]) -> bool {
    if statement_reads_only(tokens) {
        return false;
    }
    let first = tokens.first();
    if !one_of(first, ORDINARY_STARTS) || parallel(tokens) {
        return true;
    }
    let commands = |words: &[&str]| {
        (0..tokens.len())
            .any(|index| one_of(tokens.get(index), words) && command_word(tokens, index))
    };
    if commands(&["DROP", "TRUNCATE"]) {
        return true;
    }
    if is(first, "CREATE") {
        return is(tokens.get(1), "OR")
            && is(tokens.get(2), "REPLACE")
            && !one_of(tokens.get(3), REPLACED_WITHOUT_DATA_LOSS);
    }
    if is(first, "ALTER") && commands(CONFIRMED_ALTER_WORDS) {
        return true;
    }
    one_of(first, &["ALTER", "DELETE", "UPDATE"]) && row_change_unconfined(tokens)
}

pub(crate) fn classify(sql: &str) -> Safety {
    let confirmed = lex(sql, SqlDialect::ClickHouse).map_or(true, |tokens| {
        code_tokens(&tokens)
            .split(ends_statement)
            .any(confirmation_required)
    });
    if confirmed {
        Safety::ConfirmationRequired
    } else {
        Safety::Ordinary
    }
}

fn set_operation(tokens: &[Token<'_>], index: usize, word: &str) -> bool {
    let next = tokens
        .iter()
        .skip(index + 1)
        .filter(|token| !matches!(token.kind, Kind::LineComment | Kind::BlockComment))
        .find(|token| {
            token.kind != Kind::Open
                && !["ALL", "DISTINCT"]
                    .iter()
                    .any(|word| token.text.eq_ignore_ascii_case(word))
        });
    match word {
        "UNION" => true,
        "EXCEPT" | "INTERSECT" => one_of(next.as_ref(), &["SELECT", "WITH", "FROM"]),
        "PARALLEL" => is(next.as_ref(), "WITH"),
        _ => false,
    }
}

fn starts_tail(tokens: &[Token<'_>], statement: &[(usize, String)], position: usize) -> bool {
    let word = |offset: usize| {
        statement
            .get(position + offset)
            .map(|(_, word)| word.as_str())
    };
    let kind = |offset: usize| {
        statement
            .get(position + offset)
            .and_then(|(index, _)| tokens.get(*index))
            .map(|token| token.kind)
    };
    match word(0) {
        Some("INTO") => word(1) == Some("OUTFILE"),
        Some("SETTINGS") => {
            kind(1) == Some(Kind::Word) && word(2).is_some_and(|word| word.starts_with('='))
        }
        Some("FORMAT") => {
            kind(1) == Some(Kind::Word) && word(2).is_none_or(|word| word == "SETTINGS")
        }
        _ => false,
    }
}

pub(crate) fn row_limit(
    sql: &str,
    limit: u32,
    tokens: &[Token<'_>],
    statement: &[(usize, String)],
) -> RowLimit {
    let unchanged = RowLimit {
        sql: sql.to_string(),
        applied: None,
    };
    if statement
        .iter()
        .any(|(index, word)| set_operation(tokens, *index, word))
    {
        return unchanged;
    }
    let tail = statement
        .iter()
        .enumerate()
        .position(|(position, (_, word))| {
            LIMIT_TAIL.contains(&word.as_str()) && starts_tail(tokens, statement, position)
        })
        .unwrap_or(statement.len());
    let body = statement.get(..tail).unwrap_or(statement);
    if body.iter().any(|(_, word)| word == "INTO") {
        return unchanged;
    }
    let after_groups = match final_limit(body) {
        FinalLimit::Written(position) => return clamp_limit(sql, limit, tokens, body, position),
        FinalLimit::Absent { searched } => searched,
    };
    let Some((at, before)) = limit_place(tokens, body, after_groups) else {
        return unchanged;
    };
    let Some((head, rest)) = sql.split_at_checked(at) else {
        return unchanged;
    };
    RowLimit {
        sql: if before {
            format!("{head}LIMIT {limit} {rest}")
        } else {
            format!("{head} LIMIT {limit}{rest}")
        },
        applied: Some(limit),
    }
}

enum FinalLimit {
    Written(usize),
    Absent { searched: usize },
}

fn final_limit(body: &[(usize, String)]) -> FinalLimit {
    let mut searched = 0;
    let mut open = None;
    for (position, (_, word)) in body.iter().enumerate() {
        match word.as_str() {
            "LIMIT" if open.is_some() => break,
            "LIMIT" => open = Some(position),
            "BY" if open.is_some() => {
                open = None;
                searched = position + 1;
            }
            _ => {}
        }
    }
    open.map_or(FinalLimit::Absent { searched }, FinalLimit::Written)
}

fn limit_place(
    tokens: &[Token<'_>],
    body: &[(usize, String)],
    searched: usize,
) -> Option<(usize, bool)> {
    let offset = body.windows(2).skip(searched).find_map(|pair| match pair {
        [(offset, word), (count, value)]
            if word == "OFFSET"
                && (value.starts_with('{')
                    || tokens
                        .get(*count)
                        .is_some_and(|token| token.kind == Kind::Number)) =>
        {
            tokens.get(*offset)
        }
        _ => None,
    });
    if let Some(token) = offset {
        return Some((token.start, true));
    }
    let last = body.last().and_then(|(last, _)| tokens.get(*last))?;
    Some((last.start + last.text.len(), false))
}
