use crate::{EditQueryTarget, EditTarget};

impl EditQueryTarget {
    pub fn read_only(reason: &str) -> Self {
        Self {
            reason: reason.into(),
            ..Default::default()
        }
    }
    pub fn unproven() -> Self {
        Self::read_only("Query shape cannot be proven editable")
    }
    pub fn resolve(target: EditTarget, sources: Vec<String>, result_columns: usize) -> Self {
        let known = |source: &String| target.columns.iter().any(|column| column.name == *source);
        let named = || sources.iter().filter(|source| !source.is_empty());
        if target.columns.is_empty() || sources.len() != result_columns || !named().all(known) {
            return Self::unproven();
        }
        if named().any(|source| sources.iter().filter(|other| *other == source).count() > 1) {
            return Self::read_only("Duplicate source columns are ambiguous");
        }
        if target.key_columns.is_empty()
            || target.key_columns.iter().any(|key| !sources.contains(key))
        {
            return Self::read_only("All stable key columns must be present");
        }
        Self {
            target,
            source_columns: sources,
            reason: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    text: String,
    quoted: bool,
}
fn lex(sql: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == '-' && chars.peek() == Some(&'-') || c == '/' && chars.peek() == Some(&'*') {
            return None;
        }
        if c == '"' {
            let mut value = String::new();
            loop {
                match chars.next()? {
                    '"' if chars.peek() == Some(&'"') => {
                        chars.next();
                        value.push('"');
                    }
                    '"' => break,
                    ch => value.push(ch),
                }
            }
            out.push(Token {
                text: value,
                quoted: true,
            });
        } else if c == '\'' {
            loop {
                match chars.next()? {
                    '\'' if chars.peek() == Some(&'\'') => {
                        chars.next();
                    }
                    '\'' => break,
                    _ => {}
                }
            }
            out.push(Token {
                text: "<literal>".into(),
                quoted: true,
            });
        } else if c.is_alphanumeric() || c == '_' {
            let mut value = c.to_string();
            while chars
                .peek()
                .is_some_and(|ch| ch.is_alphanumeric() || *ch == '_' || *ch == '$')
            {
                value.push(chars.next()?);
            }
            out.push(Token {
                text: value,
                quoted: false,
            });
        } else if ".,*();=<>+-/!?$".contains(c) {
            out.push(Token {
                text: c.to_string(),
                quoted: false,
            });
        } else {
            return None;
        }
    }
    Some(out)
}
fn keyword(token: &Token, value: &str) -> bool {
    !token.quoted && token.text.eq_ignore_ascii_case(value)
}
fn identifier(token: &Token) -> bool {
    token.quoted
        || token
            .text
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
            && token
                .text
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

#[derive(Clone, Debug)]
pub struct SimpleSelect {
    pub schema: Option<String>,
    pub table: String,
    pub source_columns: Vec<String>,
    pub wildcard: bool,
}

fn select_groups(tokens: &[Token]) -> Option<Vec<&[Token]>> {
    let mut depth = 0i32;
    for token in tokens {
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    if depth != 0 {
        return None;
    }
    let groups: Vec<_> = tokens
        .split(|token| {
            match token.text.as_str() {
                "(" => depth += 1,
                ")" => depth -= 1,
                _ => {}
            }
            depth == 0 && token.text == ","
        })
        .collect();
    groups
        .iter()
        .all(|group| !group.is_empty())
        .then_some(groups)
}

pub fn simple_select(sql: &str, result_columns: &[String]) -> Option<SimpleSelect> {
    let tokens = lex(sql)?;
    let (select, body) = tokens.split_first()?;
    if tokens.len() < 4 || !keyword(select, "SELECT") {
        return None;
    }
    if body.iter().any(|token| keyword(token, "SELECT")) {
        return None;
    }
    let from = tokens.iter().position(|t| keyword(t, "FROM"))?;
    if from < 2 {
        return None;
    }
    let table_start = from + 1;
    let first_name = tokens.get(table_start).filter(|token| identifier(token))?;
    let (schema, table, mut tail) = if tokens.get(table_start + 1).is_some_and(|t| t.text == ".") {
        let table = tokens.get(table_start + 2)?;
        if !identifier(table) {
            return None;
        }
        (
            Some(first_name.text.clone()),
            table.text.clone(),
            table_start + 3,
        )
    } else {
        (None, first_name.text.clone(), table_start + 1)
    };
    let mut alias = table.clone();
    if tokens.get(tail).is_some_and(|t| keyword(t, "AS")) {
        tail += 1;
        let name = tokens.get(tail).filter(|token| identifier(token))?;
        alias = name.text.clone();
        tail += 1;
    } else if let Some(name) = tokens.get(tail).filter(|t| {
        identifier(t)
            && !["WHERE", "ORDER", "LIMIT", "OFFSET", "FETCH"]
                .iter()
                .any(|k| keyword(t, k))
    }) {
        alias = name.text.clone();
        tail += 1;
    }
    let clauses = tokens.get(tail..)?;
    if clauses.iter().any(|t| {
        [
            "JOIN",
            "FROM",
            "SELECT",
            "UNION",
            "INTERSECT",
            "EXCEPT",
            "GROUP",
            "HAVING",
            "WINDOW",
            "INTO",
        ]
        .iter()
        .any(|k| keyword(t, k))
    }) {
        return None;
    }
    if clauses.iter().filter(|t| t.text == ";").count() > 1
        || clauses
            .iter()
            .position(|t| t.text == ";")
            .is_some_and(|i| i + 1 != clauses.len())
    {
        return None;
    }
    if tokens.get(tail).is_some_and(|t| {
        !["WHERE", "ORDER", "LIMIT", "OFFSET", "FETCH"]
            .iter()
            .any(|k| keyword(t, k))
            && t.text != ";"
    }) {
        return None;
    }
    let names = [alias.as_str(), table.as_str()];
    let groups = select_groups(tokens.get(1..from)?)?;
    let wildcard = match groups.as_slice() {
        [[star]] => star.text == "*",
        [[owner, dot, star]] => {
            dot.text == "." && star.text == "*" && names.contains(&owner.text.as_str())
        }
        _ => false,
    };
    if wildcard {
        return Some(SimpleSelect {
            schema,
            table,
            source_columns: result_columns.to_vec(),
            wildcard: true,
        });
    }
    if groups.len() != result_columns.len() {
        return None;
    }
    let mut source_columns = Vec::new();
    for (group, output) in groups.into_iter().zip(result_columns) {
        let (expression, explicit_alias) = match group {
            [expression @ .., word, name]
                if !expression.is_empty() && keyword(word, "AS") && identifier(name) =>
            {
                (expression, Some(&name.text))
            }
            [expression @ .., name] if matches!(group.len(), 2 | 4) && identifier(name) => {
                (expression, Some(&name.text))
            }
            _ => (group, None),
        };
        let direct = match expression {
            [name] if identifier(name) => Some(name.text.as_str()),
            [owner, dot, name]
                if identifier(owner)
                    && dot.text == "."
                    && identifier(name)
                    && names.contains(&owner.text.as_str()) =>
            {
                Some(name.text.as_str())
            }
            _ => None,
        };
        if let Some(name) = direct {
            if explicit_alias.map_or(output == name, |a| output == a) {
                source_columns.push(name.into());
            } else {
                return None;
            }
        } else {
            source_columns.push(String::new());
        }
    }
    Some(SimpleSelect {
        schema,
        table,
        source_columns,
        wildcard: false,
    })
}
