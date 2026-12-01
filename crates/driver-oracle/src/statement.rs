const PLSQL_UNITS: [&str; 6] = [
    "PROCEDURE",
    "FUNCTION",
    "PACKAGE",
    "TRIGGER",
    "TYPE",
    "LIBRARY",
];
const CREATE_MODIFIERS: [&str; 4] = ["OR", "REPLACE", "EDITIONABLE", "NONEDITIONABLE"];

fn skip_trivia(mut text: &str) -> &str {
    loop {
        let trimmed = text.trim_start();
        if let Some(rest) = trimmed.strip_prefix("--") {
            text = rest.split_once('\n').map_or("", |(_, rest)| rest);
        } else if let Some(rest) = trimmed.strip_prefix("/*") {
            text = rest.split_once("*/").map_or("", |(_, rest)| rest);
        } else {
            return trimmed;
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

pub(crate) fn is_plsql(sql: &str) -> bool {
    let mut words = words(skip_trivia(sql));
    match words.next() {
        Some(word)
            if word.eq_ignore_ascii_case("BEGIN") || word.eq_ignore_ascii_case("DECLARE") =>
        {
            true
        }
        Some(word) if word.eq_ignore_ascii_case("CREATE") => words
            .find(|word| {
                !CREATE_MODIFIERS
                    .iter()
                    .any(|modifier| word.eq_ignore_ascii_case(modifier))
            })
            .is_some_and(|unit| {
                PLSQL_UNITS
                    .iter()
                    .any(|kind| unit.eq_ignore_ascii_case(kind))
            }),
        _ => false,
    }
}

pub(crate) fn server_text(sql: &str) -> &str {
    let mut text = sql.trim_end();
    if let Some((body, last)) = text.rsplit_once('\n')
        && last.trim() == "/"
    {
        text = body.trim_end();
    }
    if is_plsql(text) {
        text
    } else {
        text.strip_suffix(';').map_or(text, str::trim_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_statements_lose_the_client_terminator() {
        assert_eq!(server_text("SELECT 1 FROM dual;"), "SELECT 1 FROM dual");
        assert_eq!(server_text("SELECT 1 FROM dual ;\n"), "SELECT 1 FROM dual");
        assert_eq!(server_text("select ';' from dual"), "select ';' from dual");
        assert_eq!(server_text("DELETE FROM t\n/\n"), "DELETE FROM t");
    }

    #[test]
    fn plsql_units_keep_their_final_semicolon() {
        assert_eq!(server_text("BEGIN NULL; END;"), "BEGIN NULL; END;");
        assert_eq!(
            server_text("-- note\ndeclare x number; begin null; end;\n/\n"),
            "-- note\ndeclare x number; begin null; end;"
        );
        assert_eq!(
            server_text("/* c */ CREATE OR REPLACE EDITIONABLE PROCEDURE p AS BEGIN NULL; END;"),
            "/* c */ CREATE OR REPLACE EDITIONABLE PROCEDURE p AS BEGIN NULL; END;"
        );
        assert!(is_plsql("create package body pk as end;"));
        assert!(is_plsql(
            "CREATE OR REPLACE TRIGGER t BEFORE INSERT ON x BEGIN NULL; END;"
        ));
        assert!(!is_plsql("CREATE TABLE begin_t (id NUMBER)"));
        assert!(!is_plsql(
            "CREATE OR REPLACE VIEW v AS SELECT 1 x FROM dual"
        ));
        assert!(!is_plsql("SELECT 'BEGIN' FROM dual"));
    }
}
