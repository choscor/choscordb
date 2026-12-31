use crate::text::{boundary, pick, range, rest, structured};
use arbitrary::{Result, Unstructured};
use choscordb_core::SqlFileSplitter;
use choscordb_sql_language::*;

const MYSQL: MysqlSqlMode = MysqlSqlMode {
    no_backslash_escapes: false,
    ansi_quotes: false,
    mariadb: false,
};

const DIALECTS: &[SqlDialect] = &[
    SqlDialect::Standard,
    SqlDialect::Mysql(MYSQL),
    SqlDialect::Mysql(MysqlSqlMode {
        no_backslash_escapes: true,
        ansi_quotes: true,
        ..MYSQL
    }),
    SqlDialect::Mysql(MysqlSqlMode {
        mariadb: true,
        ..MYSQL
    }),
    SqlDialect::Oracle,
    SqlDialect::SqlServer,
    SqlDialect::Duckdb,
    SqlDialect::ClickHouse,
    SqlDialect::MongoShell,
    SqlDialect::RedisCli,
];

const OPTIONS: FormatOptions = FormatOptions {
    indent: 4,
    uppercase_keywords: true,
};

fn dialect(input: &mut Unstructured<'_>) -> Result<SqlDialect> {
    pick(input, DIALECTS)
}

pub(crate) fn sql_text(data: &[u8]) -> std::io::Result<()> {
    let text = String::from_utf8_lossy(data);
    let sql = &*text;
    history_sql_preview(sql, 80);
    drop(parse(sql));
    drop(tsql_batches(sql));
    drop(quote_identifier(sql));
    drop(template_from_qualified(TemplateKind::Select, sql, &[sql]));
    for dialect in DIALECTS.iter().copied() {
        for span in highlight(sql, dialect) {
            assert!(sql.get(span.range).is_some());
        }
        for range in statement_ranges(sql, dialect) {
            assert!(sql.get(range).is_some());
        }
        leading_word(sql, dialect);
        classify(sql, dialect);
        reads_only(sql, dialect);
        apply_row_limit(sql, 500, dialect);
        drop(statement_plan(sql, 0..sql.len(), dialect));
        for style in [FormatStyle::Pretty, FormatStyle::Minify] {
            drop(format_sql(sql, dialect, OPTIONS, style));
        }
    }
    Ok(())
}

fn edited(sql: &str, edit: std::result::Result<TextEdit, EditError>) {
    if let Ok(edit) = edit {
        assert!(sql.get(edit.range).is_some());
    }
}

fn edit(input: &mut Unstructured<'_>) -> Result<()> {
    let dialect = dialect(input)?;
    let options = FormatOptions {
        indent: input.int_in_range(0..=9)?,
        uppercase_keywords: input.arbitrary()?,
    };
    let search = SearchOptions {
        case_sensitive: input.arbitrary()?,
        whole_word: input.arbitrary()?,
    };
    let (backwards, cursor, needle): (bool, u16, String) = input.arbitrary()?;
    let ends: [u8; 4] = input.arbitrary()?;
    let sql = &*rest(input);
    let selection = range(&mut Unstructured::new(&ends), sql)?;
    let cursor = boundary(sql, usize::from(cursor));
    edited(sql, toggle_line_comment(sql, selection.clone(), dialect));
    edited(sql, toggle_block_comment(sql, selection.clone()));
    for style in [FormatStyle::Pretty, FormatStyle::Minify] {
        let edit = format_edit(sql, cursor, selection.clone(), dialect, options, style);
        edited(sql, edit);
    }
    for scope in [ExecutionScope::Current, ExecutionScope::All] {
        for selection in [None, Some(selection.clone())] {
            if let Some(range) = execution_range(sql, cursor, selection, scope, dialect) {
                assert!(sql.get(range).is_some());
            }
        }
    }
    let catalog = CompletionCatalog::new(Vec::new(), Vec::new(), Vec::new(), dialect, false);
    if let Some(reply) = catalog.complete(sql, cursor, true) {
        assert!(sql.get(reply.range).is_some());
    }
    let asked: Vec<_> = parameters(sql, dialect)
        .into_iter()
        .map(|parameter| ParameterValue {
            name: parameter.name,
            kind: ParameterKind::Text,
            text: needle.clone(),
        })
        .collect();
    if let Ok(applied) = apply_parameters(sql, &asked, dialect) {
        assert!(asked.is_empty() || applied != sql);
    }
    if let Some(range) = completion_context(sql, cursor, dialect) {
        drop(bounded_completions(
            sql.get(range).unwrap_or_default(),
            &[],
            20,
            dialect,
        ));
    }
    drop(statement_plan(sql, selection, dialect));
    if let Ok(Some(found)) = find(sql, &needle, cursor, backwards, search) {
        assert!(sql.get(found.start..found.end).is_some());
    }
    drop(find_all(sql, &needle, search, 100));
    drop(replace_all(sql, &needle, "$0", search));
    Ok(())
}

pub(crate) fn sql_edit(data: &[u8]) -> std::io::Result<()> {
    structured(data, edit)
}

const MAX_SCRIPT_PARTS: usize = 64;

pub(crate) fn sql_script(data: &[u8]) -> std::io::Result<()> {
    let Some((&header, script)) = data.split_first() else {
        return Ok(());
    };
    let dialect = DIALECTS
        .get(usize::from(header) % DIALECTS.len())
        .copied()
        .unwrap_or_default();
    let size = (1 + usize::from(header) / DIALECTS.len()).max(script.len() / MAX_SCRIPT_PARTS);
    let mut splitter = SqlFileSplitter::new(dialect);
    let mut parts = script.chunks(size).peekable();
    while let Some(part) = parts.next() {
        if splitter.push(part, parts.peek().is_none()).is_err() {
            break;
        }
    }
    Ok(())
}
