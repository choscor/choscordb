use choscordb_sql_language::*;
use choscordb_test_inputs::{config, sql_statement, sql_tokens};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const DIALECTS: [SqlDialect; 7] = [
    SqlDialect::Standard,
    SqlDialect::Mysql(MysqlSqlMode {
        no_backslash_escapes: false,
        ansi_quotes: false,
        mariadb: false,
    }),
    SqlDialect::Oracle,
    SqlDialect::SqlServer,
    SqlDialect::Duckdb,
    SqlDialect::ClickHouse,
    SqlDialect::MongoShell,
];
const OPTIONS: FormatOptions = FormatOptions {
    indent: 2,
    uppercase_keywords: false,
};
const STYLES: [FormatStyle; 2] = [FormatStyle::Pretty, FormatStyle::Minify];

fn visible(sql: &str, dialect: SqlDialect) -> String {
    let blank = |character: &char| match dialect {
        SqlDialect::MongoShell => character.is_whitespace(),
        _ => character.is_ascii_whitespace(),
    };
    sql.chars().filter(|character| !blank(character)).collect()
}

fn statements(sql: &str, dialect: SqlDialect) -> Vec<String> {
    statement_ranges(sql, dialect)
        .into_iter()
        .map(|range| visible(&sql[range], dialect))
        .collect()
}

fn check_meaning(before: &str, after: &str, dialect: SqlDialect) -> Result<(), TestCaseError> {
    prop_assert_eq!(
        statements(before, dialect),
        statements(after, dialect),
        "{:?}: {}",
        dialect,
        after
    );
    prop_assert_eq!(
        reads_only(before, dialect),
        reads_only(after, dialect),
        "{:?}: {}",
        dialect,
        after
    );
    prop_assert!(
        classify(before, dialect) == Safety::Ordinary
            || classify(after, dialect) == Safety::ConfirmationRequired,
        "{dialect:?} no longer asks: {after}"
    );
    Ok(())
}

fn separator(dialect: SqlDialect, slash: bool) -> &'static str {
    match dialect {
        SqlDialect::Oracle if slash => "\n/\n",
        SqlDialect::SqlServer if slash => "\nGO\n",
        _ => ";\n",
    }
}

proptest! {
    #![proptest_config(config().unwrap())]

    #[test]
    fn statements_are_in_order_and_inside_the_text(sql in sql_tokens()) {
        for dialect in DIALECTS {
            let mut previous = 0;
            for range in statement_ranges(&sql, dialect) {
                prop_assert!(previous <= range.start && range.start < range.end, "{dialect:?}");
                prop_assert!(sql.get(range.clone()).is_some(), "{dialect:?}");
                previous = range.end;
            }
        }
    }

    #[test]
    fn each_statement_of_a_script_is_found(
        statements in prop::collection::vec(sql_statement(), 1..4),
        slash in any::<bool>(),
    ) {
        for dialect in DIALECTS {
            if dialect == SqlDialect::MongoShell {
                continue;
            }
            let script = statements.join(separator(dialect, slash));
            prop_assert_eq!(
                statement_ranges(&script, dialect).len(),
                statements.len(),
                "{:?}: {}",
                dialect,
                script
            );
        }
    }

    #[test]
    fn each_shell_statement_is_found_and_keeps_its_meaning(
        text in "[a-z;/*' \\n]{0,8}",
        choices in prop::collection::vec(0..5_usize, 1..5),
        separator in prop::sample::select(vec!["\n", ";", " ;\n// a; b\n", "\n/* c; */\n"]),
    ) {
        let text = mongo_text(&text);
        let commands = [
            format!("db.a.find({{ v: {text} }})\n  .limit(1)"),
            format!("db.a.deleteMany({{\n  v: [{text}, /;a/i]\n}})"),
            "show dbs".into(),
            "use shop".into(),
            format!("db.a.updateOne({{}}, {{ $set: {{ v: {text} }} }})"),
        ];
        let script = choices
            .iter()
            .map(|choice| commands[*choice].as_str())
            .collect::<Vec<_>>()
            .join(separator);
        let dialect = SqlDialect::MongoShell;
        prop_assert_eq!(statement_ranges(&script, dialect).len(), choices.len(), "{}", script);
        for style in STYLES {
            let formatted = format_sql(&script, dialect, OPTIONS, style);
            prop_assert!(formatted.is_ok(), "{style:?}: {script}");
            check_meaning(&script, &formatted.unwrap(), dialect)?;
        }
    }

    #[test]
    fn formatting_a_valid_script_works_and_keeps_its_meaning(
        statements in prop::collection::vec(sql_statement(), 1..4),
        slash in any::<bool>(),
    ) {
        for dialect in DIALECTS {
            let script = statements.join(separator(dialect, slash));
            for style in STYLES {
                let formatted = format_sql(&script, dialect, OPTIONS, style);
                prop_assert!(formatted.is_ok(), "{dialect:?} {style:?}: {script}");
                let formatted = formatted.unwrap();
                check_meaning(&script, &formatted, dialect)?;
                prop_assert_eq!(
                    format_sql(&formatted, dialect, OPTIONS, style),
                    Ok(formatted.clone())
                );
            }
        }
    }

    #[test]
    fn formatting_any_text_fails_or_keeps_its_meaning(sql in sql_tokens()) {
        for dialect in DIALECTS {
            for style in STYLES {
                if let Ok(formatted) = format_sql(&sql, dialect, OPTIONS, style) {
                    prop_assert_eq!(visible(&sql, dialect), visible(&formatted, dialect));
                    check_meaning(&sql, &formatted, dialect)?;
                }
            }
        }
    }

    #[test]
    fn a_row_limit_keeps_the_kind_of_the_statement(sql in sql_tokens(), limit in 1..1_000_u32) {
        for dialect in DIALECTS {
            let limited = apply_row_limit(&sql, limit, dialect);
            if limited.applied.is_none() {
                prop_assert_eq!(&limited.sql, &sql);
                continue;
            }
            prop_assert_eq!(
                statement_ranges(&sql, dialect).len(),
                statement_ranges(&limited.sql, dialect).len(),
                "{:?}: {}",
                dialect,
                limited.sql
            );
            prop_assert_eq!(reads_only(&sql, dialect), reads_only(&limited.sql, dialect));
        }
    }

    #[test]
    fn commenting_lines_and_removing_the_comments_restores_them(
        sql in sql_tokens(),
        start in any::<prop::sample::Index>(),
        end in any::<prop::sample::Index>(),
    ) {
        let offsets: Vec<_> = (0..=sql.len()).filter(|at| sql.is_char_boundary(*at)).collect();
        let (start, end) = (*start.get(&offsets), *end.get(&offsets));
        let edit = toggle_line_comment(&sql, start.min(end)..start.max(end), SqlDialect::Standard).unwrap();
        let lines = &sql[edit.range.clone()];
        if edit.text.len() > lines.len() {
            let restored = toggle_line_comment(&edit.text, 0..edit.text.len(), SqlDialect::Standard).unwrap();
            prop_assert_eq!(&restored.text, &lines[restored.range.start..]);
        }
    }

    #[test]
    fn a_block_comment_can_be_removed_again(
        sql in sql_tokens(),
        at in any::<prop::sample::Index>(),
    ) {
        let offsets: Vec<_> = (0..=sql.len()).filter(|at| sql.is_char_boundary(*at)).collect();
        let at = *at.get(&offsets);
        if let Ok(edit) = toggle_block_comment(&sql, at..at) {
            let before = &sql[edit.range.clone()];
            if edit.text.len() > before.len() {
                let removed = toggle_block_comment(&edit.text, 0..edit.text.len()).unwrap();
                prop_assert_eq!(removed.text, before);
            }
        }
    }
}
