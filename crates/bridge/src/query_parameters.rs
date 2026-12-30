use crate::ffi;
use crate::sql_edit::sql_dialect;
use choscordb_sql_language as language;

pub fn sql_parameter_kinds() -> Vec<ffi::SqlParameterKindDto> {
    language::ParameterKind::ALL
        .into_iter()
        .map(|kind| ffi::SqlParameterKindDto {
            code: kind.code().into(),
            label: kind.label().into(),
            takes_value: kind != language::ParameterKind::Null,
        })
        .collect()
}

pub fn sql_parameters(sql: &str, driver: &str, sql_mode: &str) -> Vec<ffi::SqlParameterDto> {
    language::parameters(sql, sql_dialect(driver, sql_mode))
        .into_iter()
        .map(|parameter| ffi::SqlParameterDto {
            name: parameter.name,
            kind: parameter.kind.code().into(),
            text: String::new(),
        })
        .collect()
}

pub fn sql_apply_parameters(
    sql: &str,
    values: Vec<ffi::SqlParameterDto>,
    driver: &str,
    sql_mode: &str,
) -> ffi::SqlParameterResultDto {
    let failed = |parameter: String, reason: &str| ffi::SqlParameterResultDto {
        sql: String::new(),
        parameter,
        error: reason.into(),
    };
    let mut typed = Vec::with_capacity(values.len());
    for value in values {
        let Some(kind) = language::ParameterKind::from_code(&value.kind) else {
            return failed(value.name, "Choose a type for the value.");
        };
        typed.push(language::ParameterValue {
            name: value.name,
            kind,
            text: value.text,
        });
    }
    match language::apply_parameters(sql, &typed, sql_dialect(driver, sql_mode)) {
        Ok(sql) => ffi::SqlParameterResultDto {
            sql,
            parameter: String::new(),
            error: String::new(),
        },
        Err(error) => failed(error.name, error.reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_reach_the_statement_and_errors_name_the_parameter() {
        let sql = "SELECT * FROM t WHERE id = :id LIMIT :rows";
        let mut values = sql_parameters(sql, "postgres", "");
        assert_eq!(values[1].kind, "number");
        values[0].text = "it's".into();
        values[1].text = "5".into();
        let result = sql_apply_parameters(sql, values, "postgres", "");
        assert_eq!(result.sql, "SELECT * FROM t WHERE id = 'it''s' LIMIT 5");
        assert_eq!(result.error, "");
        let mut unknown = sql_parameters(sql, "postgres", "");
        unknown[0].kind = "blob".into();
        let result = sql_apply_parameters(sql, unknown, "postgres", "");
        assert_eq!(result.parameter, "id");
        assert!(!result.error.is_empty() && result.sql.is_empty());
    }
}
