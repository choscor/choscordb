use crate::GridEditError;
use crate::row_import::ImportColumn;

const SKIP_START: &str = "DECLARE @added int = 0; BEGIN TRY INSERT";
const EDIT_STARTS: [&str; 5] = ["INSERT", "UPDATE", "DELETE", "MERGE", SKIP_START];

pub fn tsql_edit_statement(sql: &str) -> bool {
    EDIT_STARTS.iter().any(|start| {
        sql.strip_prefix(start)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

const DUPLICATE_KEY_ERRORS: &str = "2601, 2627";
const TEXT_COMPARED: [&str; 9] = [
    "xml",
    "text",
    "ntext",
    "json",
    "image",
    "geography",
    "geometry",
    "hierarchyid",
    "sql_variant",
];

fn declared(database_type: &str) -> Result<String, GridEditError> {
    let kind = database_type.trim().to_ascii_lowercase();
    let valid = !kind.is_empty()
        && kind.len() <= 128
        && kind
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')' | ','));
    if valid {
        Ok(kind)
    } else {
        Err(GridEditError::InvalidIdentifier)
    }
}

pub(crate) fn matches(
    name: &str,
    database_type: &str,
    parameter: &str,
) -> Result<String, GridEditError> {
    let kind = declared(database_type)?;
    Ok(if kind == "rowversion" {
        format!("{name} = CONVERT(binary(8), {parameter}, 1)")
    } else if TEXT_COMPARED.contains(&kind.as_str()) {
        format!("CONVERT(nvarchar(max), {name}) = {parameter}")
    } else {
        format!("{name} = CONVERT({kind}, {parameter})")
    })
}

pub(crate) fn imported(column: &ImportColumn, parameter: String) -> String {
    if crate::grid_binary_column(&column.database_type) {
        format!("CONVERT(varbinary(max), REPLACE({parameter}, '\\x', '0x'), 1)")
    } else {
        parameter
    }
}

pub(crate) fn skip_duplicates(row: &str) -> String {
    format!(
        "{SKIP_START} {row}; SET @added = @@ROWCOUNT; END TRY BEGIN CATCH IF ERROR_NUMBER() NOT IN ({DUPLICATE_KEY_ERRORS}) THROW; END CATCH; SELECT @added = 1 WHERE @added = 1"
    )
}

pub(crate) fn merge(
    qualified_name: &str,
    columns: &[ImportColumn],
    names: &[String],
    values: &[String],
    key_columns: &[String],
) -> Result<String, GridEditError> {
    let named = || columns.iter().zip(names);
    let source: Vec<String> = values
        .iter()
        .zip(names)
        .map(|(value, name)| format!("{value} AS {name}"))
        .collect();
    let keys = named()
        .filter(|(column, _)| key_columns.contains(&column.name))
        .map(|(column, name)| {
            let (target, source) = (format!("target.{name}"), format!("source.{name}"));
            let converted = matches(&target, &column.database_type, &source)?;
            Ok(format!("{converted} AND {target} = {source}"))
        })
        .collect::<Result<Vec<_>, GridEditError>>()?;
    let updates: Vec<String> = named()
        .filter(|(column, _)| !key_columns.contains(&column.name))
        .map(|(_, name)| format!("{name} = source.{name}"))
        .collect();
    let inserted: Vec<String> = names.iter().map(|name| format!("source.{name}")).collect();
    let update = if updates.is_empty() {
        String::new()
    } else {
        format!(" WHEN MATCHED THEN UPDATE SET {}", updates.join(", "))
    };
    Ok(format!(
        "MERGE INTO {qualified_name} WITH (HOLDLOCK) AS target USING (SELECT {}) AS source ON {}{update} WHEN NOT MATCHED THEN INSERT ({}) VALUES ({})",
        source.join(", "),
        keys.join(" AND "),
        names.join(", "),
        inserted.join(", ")
    ))
}

fn copy_quoted(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    close: char,
    out: &mut String,
) -> Option<()> {
    let written = if close == ']' { '"' } else { close };
    out.push(written);
    loop {
        match chars.next()? {
            c if c == close && chars.peek() == Some(&close) => {
                chars.next();
                out.push(c);
                if c == written {
                    out.push(c);
                }
            }
            c if c == close => break,
            '"' if close == ']' => out.push_str("\"\""),
            c => out.push(c),
        }
    }
    out.push(written);
    Some(())
}

fn without_top(sql: &str) -> Option<&str> {
    let rest = sql.trim_start();
    let word = rest.get(..3)?;
    if !word.eq_ignore_ascii_case("top") {
        return None;
    }
    let rest = rest[3..].trim_start();
    let (digits, tail) = match rest.strip_prefix('(') {
        Some(inner) => inner.split_once(')')?,
        None => rest.split_at(rest.find(|c: char| !c.is_ascii_digit())?),
    };
    let digits = digits.trim();
    let counted = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    let percent = tail
        .trim_start()
        .get(..7)
        .is_some_and(|word| word.eq_ignore_ascii_case("percent"));
    (counted && !percent).then_some(tail)
}

pub fn tsql_simple_select(sql: &str) -> Option<String> {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => copy_quoted(&mut chars, c, &mut out)?,
            '[' => copy_quoted(&mut chars, ']', &mut out)?,
            '-' if chars.peek() == Some(&'-') => return None,
            '/' if chars.peek() == Some(&'*') => return None,
            c => out.push(c),
        }
    }
    let head = out.trim_start();
    if let Some(select) = head
        .get(..6)
        .filter(|word| word.eq_ignore_ascii_case("select"))
        && let Some(tail) = without_top(&head[6..])
    {
        return Some(format!("{select} {tail}"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_limits_and_brackets_become_standard_select_text() {
        for (sql, expected) in [
            (
                "SELECT TOP 10 * FROM [dbo].[t]",
                "SELECT  * FROM \"dbo\".\"t\"",
            ),
            ("select top (5) a from t", "select  a from t"),
            ("SELECT [a]]b\"c] FROM t", "SELECT \"a]b\"\"c\" FROM t"),
            ("SELECT 'it''s [x]' FROM t", "SELECT 'it''s [x]' FROM t"),
            (
                "SELECT TOP 5 PERCENT a FROM t",
                "SELECT TOP 5 PERCENT a FROM t",
            ),
        ] {
            assert_eq!(tsql_simple_select(sql).as_deref(), Some(expected));
        }
        assert_eq!(tsql_simple_select("SELECT 1 -- x"), None);
        assert_eq!(tsql_simple_select("SELECT [open"), None);
    }

    #[test]
    fn comparisons_convert_to_the_declared_type() {
        for (kind, expected) in [
            ("int", "\"c\" = CONVERT(int, @P1)"),
            ("decimal(10,2)", "\"c\" = CONVERT(decimal(10,2), @P1)"),
            ("rowversion", "\"c\" = CONVERT(binary(8), @P1, 1)"),
            ("xml", "CONVERT(nvarchar(max), \"c\") = @P1"),
        ] {
            assert_eq!(matches("\"c\"", kind, "@P1").unwrap(), expected);
        }
        assert_eq!(
            matches("\"c\"", "int, 1); DROP TABLE t --", "@P1"),
            Err(GridEditError::InvalidIdentifier)
        );
    }
}
