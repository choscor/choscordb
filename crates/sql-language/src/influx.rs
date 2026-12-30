use crate::{
    SqlDialect, TemplateKind,
    format::{Kind, Token, lex},
    nosql_edit::{EditLanguage, NosqlAction},
    reads_only::code_tokens,
    templates::object_path,
};
use choscordb_driver_api::{
    GridEditColumn, GridEditError, GridEditRow, GridTemporalKind, SetValueError, Value,
};

pub(crate) const ORDINARY_STARTS: [&str; 7] = [
    "SELECT", "SHOW", "EXPLAIN", "INSERT", "CREATE", "USE", "DELETE",
];
const AFTER_LIMIT: [&str; 3] = ["SLIMIT", "SOFFSET", "TZ"];

pub(crate) struct InfluxQl;

pub(crate) fn after_limit(word: &str) -> bool {
    AFTER_LIMIT.contains(&word)
}

pub fn influx_name(name: &str) -> String {
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn influx_text(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfluxStatement {
    Use(String),
    Insert(String),
    Drop {
        database: Option<String>,
        measurement: String,
    },
    Delete {
        database: Option<String>,
        statement: String,
    },
    Query,
}

pub fn needs_influxql(statement: &str) -> bool {
    const SHOWN: [&str; 6] = [
        "DATABASES",
        "MEASUREMENTS",
        "TAG",
        "FIELD",
        "SERIES",
        "RETENTION",
    ];
    let Ok(tokens) = lex(statement, SqlDialect::InfluxQl) else {
        return false;
    };
    let code = code_tokens(&tokens);
    let shows = matches!(code.as_slice(), [show, kind, ..]
        if show.text.eq_ignore_ascii_case("SHOW")
            && SHOWN.iter().any(|known| kind.text.eq_ignore_ascii_case(known)));
    shows
        || code
            .windows(2)
            .any(|pair| pair.iter().all(|token| token.kind == Kind::Dot))
}

fn name(token: &Token<'_>) -> Option<String> {
    let inner = token
        .text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'));
    match (inner, token.kind) {
        (Some(inner), _) => {
            let mut name = String::new();
            let mut characters = inner.chars();
            while let Some(character) = characters.next() {
                name.push(match character {
                    '\\' => characters.next()?,
                    other => other,
                });
            }
            Some(name)
        }
        (None, Kind::Word) => Some(token.text.to_owned()),
        _ => None,
    }
}

struct Measurement<'a, 'b> {
    database: Option<String>,
    name: &'a Token<'b>,
}

fn measurement<'a, 'b>(tokens: &[&'a Token<'b>]) -> Option<Measurement<'a, 'b>> {
    match tokens {
        [database, first, second, table, ..]
            if first.kind == Kind::Dot && second.kind == Kind::Dot =>
        {
            Some(Measurement {
                database: Some(name(database)?),
                name: table,
            })
        }
        [table, ..] => Some(Measurement {
            database: None,
            name: table,
        }),
        [] => None,
    }
}

pub fn parse_influx(statement: &str) -> InfluxStatement {
    let text = statement.trim();
    let text = text.strip_suffix(';').unwrap_or(text);
    let first = text.split_whitespace().next().unwrap_or_default();
    if first.eq_ignore_ascii_case("INSERT") {
        let line = text.get(first.len()..).unwrap_or_default().trim();
        return InfluxStatement::Insert(line.to_owned());
    }
    let Ok(tokens) = lex(text, SqlDialect::InfluxQl) else {
        return InfluxStatement::Query;
    };
    let code = code_tokens(&tokens);
    let word = |index: usize, expected: &str| {
        code.get(index)
            .is_some_and(|token| token.text.eq_ignore_ascii_case(expected))
    };
    let rest = code.get(2..).unwrap_or_default();
    let found = if word(0, "USE") && code.len() == 2 {
        code.get(1)
            .and_then(|token| name(token))
            .map(InfluxStatement::Use)
    } else if word(0, "DROP") && word(1, "MEASUREMENT") {
        measurement(rest).and_then(|found| {
            Some(InfluxStatement::Drop {
                measurement: name(found.name)?,
                database: found.database,
            })
        })
    } else if word(0, "DELETE") && word(1, "FROM") {
        measurement(rest).and_then(|found| {
            Some(InfluxStatement::Delete {
                statement: format!("DELETE FROM {}", text.get(found.name.start..)?),
                database: found.database,
            })
        })
    } else {
        None
    };
    found.unwrap_or(InfluxStatement::Query)
}

fn qualified(target: &[String]) -> Result<String, &'static str> {
    match target {
        [database, measurement] => Ok(format!(
            "{}..{}",
            influx_name(database),
            influx_name(measurement)
        )),
        _ => Err("The measurement name is not valid."),
    }
}

impl EditLanguage for InfluxQl {
    fn edit(
        &self,
        _target: &[String],
        _columns: &[GridEditColumn],
        _row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        Err(GridEditError::UnsupportedTarget)
    }

    fn parse_value(&self, _database_type: &str, _text: &str) -> Result<Value, String> {
        Err(SetValueError::NotText.to_string())
    }

    fn date_time(&self, _database_type: &str) -> Option<GridTemporalKind> {
        None
    }

    fn text_type(&self, _database_type: &str) -> bool {
        false
    }

    fn action(
        &self,
        action: NosqlAction<'_>,
        _view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        let measurement = qualified(target)?;
        match action {
            NosqlAction::Drop => Ok(format!("DROP MEASUREMENT {measurement};")),
            NosqlAction::Empty => Ok(format!("DELETE FROM {measurement};")),
            NosqlAction::Rename(_) => Err("The server cannot rename a measurement."),
            NosqlAction::Read { limit: Some(limit) } => Ok(format!(
                "SELECT * FROM {measurement} ORDER BY time DESC LIMIT {limit};"
            )),
            NosqlAction::Read { limit: None } => Ok(format!("SELECT * FROM {measurement};")),
        }
    }
}

pub(crate) fn template(kind: TemplateKind, qualified_name: &str) -> Result<String, String> {
    let path = object_path(qualified_name).map_err(|error| error.to_string())?;
    let measurement = qualified(&path)?;
    Ok(match kind {
        TemplateKind::Select => format!("SELECT * FROM {measurement};"),
        TemplateKind::Insert => format!(
            "INSERT {},tag=value field=1",
            path.last().map_or("", String::as_str)
        ),
        TemplateKind::Update => return Err("Write the point again to change it.".into()),
        TemplateKind::Delete => format!("DELETE FROM {measurement} WHERE time < now() - 30d;"),
    })
}
