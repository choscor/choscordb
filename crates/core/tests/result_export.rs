use choscordb_core::{
    ExportFormat, RESULT_EXPORT_DESTINATION_REQUIRED, RESULT_EXPORT_DIALECT_UNSUPPORTED,
    RESULT_EXPORT_FORMAT_UNSUPPORTED, SqlDialect, plan_result_export, result_export_dialect,
    result_export_dialects,
};

#[test]
fn each_dialect_code_makes_sql_and_matches_its_driver() {
    for (code, _) in result_export_dialects() {
        assert_eq!(result_export_dialect(code), Some(*code));
        assert!(matches!(
            plan_result_export("/rows.sql", "sql", vec!["items".into()], code),
            Ok(ExportFormat::SqlInsert { .. })
        ));
    }
    assert_eq!(result_export_dialect("mariadb"), Some("mysql"));
    assert_eq!(result_export_dialect("unknown"), None);
    assert!(matches!(
        plan_result_export("/rows.sql", "sql", vec!["items".into()], "oracle"),
        Ok(ExportFormat::SqlInsert {
            dialect: SqlDialect::Oracle,
            ..
        })
    ));
}

#[test]
fn each_wrong_field_has_its_own_error() {
    let errors = plan_result_export("", "sql", vec![], "unknown").unwrap_err();
    assert_eq!(errors.destination, Some(RESULT_EXPORT_DESTINATION_REQUIRED));
    assert_eq!(errors.dialect, Some(RESULT_EXPORT_DIALECT_UNSUPPORTED));
    assert_eq!(errors.table, Some("Enter a table for SQL export."));
    assert_eq!(errors.format, None);
    assert_eq!(errors.first(), Some(RESULT_EXPORT_DESTINATION_REQUIRED));

    let errors = plan_result_export("/rows", "pdf", vec![], "").unwrap_err();
    assert_eq!(errors.format, Some(RESULT_EXPORT_FORMAT_UNSUPPORTED));
    assert_eq!(errors.first(), Some(RESULT_EXPORT_FORMAT_UNSUPPORTED));
}

#[test]
fn only_sql_needs_a_table_and_a_dialect() {
    for format in ["csv", "json", "jsonl", "xlsx"] {
        assert!(plan_result_export("/rows", format, vec![], "").is_ok());
    }
}
