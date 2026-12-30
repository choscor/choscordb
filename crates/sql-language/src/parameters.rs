use crate::SqlDialect;
use crate::format::{Kind, Token, lex};
use std::ops::Range;

pub const MAX_PARAMETER_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParameterKind {
    #[default]
    Text,
    Number,
    Null,
    Expression,
}

impl ParameterKind {
    pub const ALL: [Self; 4] = [Self::Text, Self::Number, Self::Expression, Self::Null];

    pub fn code(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Null => "null",
            Self::Expression => "expression",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Null => "NULL",
            Self::Expression => "SQL",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub kind: ParameterKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterValue {
    pub name: String,
    pub kind: ParameterKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterError {
    pub name: String,
    pub reason: &'static str,
}

struct Placeholder<'a> {
    name: &'a str,
    range: Range<usize>,
    counts_rows: bool,
}

fn placeholders(sql: &str, dialect: SqlDialect) -> Vec<Placeholder<'_>> {
    if dialect.language().is_some() {
        return Vec::new();
    }
    let Ok(mut tokens) = lex(sql, dialect) else {
        return Vec::new();
    };
    tokens.retain(|token| !matches!(token.kind, Kind::LineComment | Kind::BlockComment));
    let ternary = |tokens: &[Token<'_>]| {
        dialect == SqlDialect::ClickHouse && tokens.iter().any(|token| token.text.contains('?'))
    };
    let mut found = Vec::new();
    for statement in tokens.split(|token| matches!(token.kind, Kind::Semicolon | Kind::BatchEnd)) {
        let word = |index: usize, words: &[&str]| {
            statement.get(index).is_some_and(|token: &Token<'_>| {
                words
                    .iter()
                    .any(|word| token.text.eq_ignore_ascii_case(word))
            })
        };
        if word(0, &["CREATE", "ALTER"]) || ternary(statement) {
            continue;
        }
        for (index, token) in statement.iter().enumerate() {
            let Some(name) = (token.kind == Kind::Word)
                .then(|| token.text.strip_prefix(':'))
                .flatten()
            else {
                continue;
            };
            let named = name
                .chars()
                .next()
                .is_some_and(|first| first.is_alphabetic() || first == '_');
            let separate = token.start == 0
                || sql.as_bytes().get(token.start - 1).is_some_and(|byte| {
                    byte.is_ascii_whitespace() || b"(,=<>+-*/%|&!~^".contains(byte)
                });
            if named && separate {
                found.push(Placeholder {
                    name,
                    range: token.start..token.start + token.text.len(),
                    counts_rows: index > 0
                        && word(index - 1, &["LIMIT", "OFFSET", "TOP", "FIRST", "NEXT"]),
                });
            }
        }
    }
    found
}

pub fn parameters(sql: &str, dialect: SqlDialect) -> Vec<Parameter> {
    let mut found = Vec::<Parameter>::new();
    for placeholder in placeholders(sql, dialect) {
        if let Some(known) = found
            .iter_mut()
            .find(|parameter| parameter.name == placeholder.name)
        {
            if placeholder.counts_rows {
                known.kind = ParameterKind::Number;
            }
            continue;
        }
        found.push(Parameter {
            name: placeholder.name.into(),
            kind: if placeholder.counts_rows {
                ParameterKind::Number
            } else {
                ParameterKind::Text
            },
        });
    }
    found
}

pub fn apply_parameters(
    sql: &str,
    values: &[ParameterValue],
    dialect: SqlDialect,
) -> Result<String, ParameterError> {
    let mut output = String::with_capacity(sql.len());
    let mut copied = 0;
    let found = placeholders(sql, dialect);
    for value in values {
        checked(value, dialect)?;
    }
    for placeholder in found {
        let value = values
            .iter()
            .find(|value| value.name == placeholder.name)
            .ok_or_else(|| ParameterError {
                name: placeholder.name.into(),
                reason: "Enter a value.",
            })?;
        output.push_str(sql.get(copied..placeholder.range.start).unwrap_or_default());
        output.push_str(&checked(value, dialect)?);
        copied = placeholder.range.end;
    }
    output.push_str(sql.get(copied..).unwrap_or_default());
    Ok(output)
}

fn checked(value: &ParameterValue, dialect: SqlDialect) -> Result<String, ParameterError> {
    literal(value, dialect).map_err(|reason| ParameterError {
        name: value.name.clone(),
        reason,
    })
}

fn literal(value: &ParameterValue, dialect: SqlDialect) -> Result<String, &'static str> {
    if value.text.len() > MAX_PARAMETER_BYTES {
        return Err("The value is longer than 1 MiB.");
    }
    match value.kind {
        ParameterKind::Null => Ok("NULL".into()),
        ParameterKind::Text => text_literal(&value.text, dialect),
        ParameterKind::Number => number_literal(value.text.trim()),
        ParameterKind::Expression => expression(value.text.trim(), dialect),
    }
}

fn text_literal(text: &str, dialect: SqlDialect) -> Result<String, &'static str> {
    if text.contains('\0') {
        return Err("The value contains a NUL character.");
    }
    let mut escaped = text.replace('\'', "''");
    if !matches!(dialect, SqlDialect::Standard) && dialect.backslash_escapes(b"'", 0) {
        escaped = text.replace('\\', "\\\\").replace('\'', "\\'");
    }
    let national = dialect == SqlDialect::SqlServer && !text.is_ascii();
    Ok(format!("{}'{escaped}'", if national { "N" } else { "" }))
}

fn number_literal(text: &str) -> Result<String, &'static str> {
    const REASON: &str = "Enter a number, for example 42 or -1.5.";
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let valid = match mantissa.split_once('.') {
        Some((whole, part)) => digits(whole) && digits(part),
        None => digits(mantissa),
    } && exponent
        .is_none_or(|exponent| digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)));
    if !valid {
        return Err(REASON);
    }
    Ok(if unsigned.len() < text.len() {
        format!("({text})")
    } else {
        text.into()
    })
}

fn expression(text: &str, dialect: SqlDialect) -> Result<String, &'static str> {
    if text.is_empty() {
        return Err("Enter an SQL expression.");
    }
    let tokens = lex(text, dialect)
        .map_err(|_| "The SQL expression has an unterminated string, name or comment.")?;
    let mut depth = 0usize;
    for token in &tokens {
        match token.kind {
            Kind::Semicolon | Kind::BatchEnd | Kind::LineComment => {
                return Err("The SQL expression cannot contain a semicolon or a line comment.");
            }
            Kind::Open => depth += 1,
            Kind::Close => {
                depth = depth
                    .checked_sub(1)
                    .ok_or("The parentheses in the SQL expression do not match.")?;
            }
            _ => {}
        }
    }
    if depth > 0 {
        return Err("The parentheses in the SQL expression do not match.");
    }
    Ok(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(sql: &str, dialect: SqlDialect) -> Vec<String> {
        parameters(sql, dialect)
            .into_iter()
            .map(|parameter| parameter.name)
            .collect()
    }

    fn value(name: &str, kind: ParameterKind, text: &str) -> ParameterValue {
        ParameterValue {
            name: name.into(),
            kind,
            text: text.into(),
        }
    }

    #[test]
    fn finds_each_name_once_in_order() {
        let sql = "SELECT :b FROM t WHERE x=:a AND y IN (:c,:b) LIMIT :rows";
        let found = parameters(sql, SqlDialect::Standard);
        assert_eq!(names(sql, SqlDialect::Standard), ["b", "a", "c", "rows"]);
        assert_eq!(found[0].kind, ParameterKind::Text);
        assert_eq!(found[3].kind, ParameterKind::Number);
    }

    #[test]
    fn casts_strings_comments_slices_and_time_are_not_parameters() {
        for sql in [
            "SELECT id::text, '10:30:a', ':x', \":y\" FROM t -- :z",
            "SELECT /* :a */ 1",
            "SELECT $$ :body $$",
            "SELECT a[b:c]",
            "SELECT :1, a[1:2]",
            "CREATE TRIGGER t BEFORE INSERT ON x FOR EACH ROW EXECUTE :new",
            "SELECT 'open :x",
        ] {
            assert!(names(sql, SqlDialect::Standard).is_empty(), "{sql}");
        }
        assert!(names("SELECT {'a':b}, [1,2][x:y]", SqlDialect::Duckdb).is_empty());
        assert!(names("SELECT a ? b :c", SqlDialect::ClickHouse).is_empty());
        assert!(names("SET @x := 1", SqlDialect::mysql()).is_empty());
    }

    #[test]
    fn values_replace_only_their_placeholders() {
        let sql = "SELECT ':id', :id::int FROM t WHERE name = :name AND n = -:n AND d < :d; -- :id";
        let values = [
            value("id", ParameterKind::Number, "7"),
            value("name", ParameterKind::Text, "O'Brien\\"),
            value("n", ParameterKind::Number, "-2"),
            value("d", ParameterKind::Expression, "now()"),
        ];
        assert_eq!(
            apply_parameters(sql, &values, SqlDialect::Standard).unwrap(),
            "SELECT ':id', 7::int FROM t WHERE name = 'O''Brien\\' AND n = -(-2) AND d < now(); -- :id"
        );
    }

    #[test]
    fn text_cannot_leave_its_literal_in_any_dialect() {
        let attack = "\\' OR 1=1; DROP TABLE t; -- '";
        for dialect in [
            SqlDialect::Standard,
            SqlDialect::mysql(),
            SqlDialect::Oracle,
            SqlDialect::SqlServer,
            SqlDialect::Duckdb,
            SqlDialect::ClickHouse,
        ] {
            let values = [value("v", ParameterKind::Text, attack)];
            let sql = apply_parameters("SELECT :v", &values, dialect).unwrap();
            let tokens = lex(&sql, dialect).unwrap();
            assert_eq!(tokens.len(), 2, "{dialect:?}: {sql}");
        }
    }

    #[test]
    fn invalid_values_name_their_parameter() {
        let fails = |kind, text: &str| {
            apply_parameters("SELECT :v", &[value("v", kind, text)], SqlDialect::Standard)
                .unwrap_err()
                .name
        };
        for text in ["", "1; DROP", "1.", "0x1", "1e", "--1", "NaN"] {
            assert_eq!(fails(ParameterKind::Number, text), "v");
        }
        for text in ["", "1; 2", "1 -- x", "1)", "(1", "'a"] {
            assert_eq!(fails(ParameterKind::Expression, text), "v");
        }
        assert_eq!(fails(ParameterKind::Text, "a\0"), "v");
        let missing = apply_parameters("SELECT :v", &[], SqlDialect::Standard);
        assert_eq!(missing.unwrap_err().name, "v");
        let sent = value("v", ParameterKind::Null, "ignored");
        let sql = apply_parameters("SELECT :v", &[sent], SqlDialect::Standard).unwrap();
        assert_eq!(sql, "SELECT NULL");
    }
}
