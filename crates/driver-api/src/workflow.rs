#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriverWorkflow {
    pub inspect_after_result: bool,
    pub sql_mode_before_execution: bool,
    pub columns_label: &'static str,
    pub has_keys: bool,
    pub has_diagram: bool,
}

pub fn driver_workflow(driver: &str) -> DriverWorkflow {
    let document = crate::NosqlEngine::from_id(driver).is_some();
    let mysql = driver.eq_ignore_ascii_case("mysql") || driver.eq_ignore_ascii_case("mariadb");
    DriverWorkflow {
        inspect_after_result: mysql,
        sql_mode_before_execution: mysql,
        columns_label: if document { "Fields" } else { "Columns" },
        has_keys: !document,
        has_diagram: !document,
    }
}

pub fn relation_phrase(driver: &str, kind: &str, subtype: &str) -> String {
    let dataset = crate::NosqlEngine::from_id(driver).map(|engine| engine.traits().dataset());
    match (subtype, kind) {
        ("materialized_view", _) => "materialized view",
        ("foreign_table", _) => "foreign table",
        ("dictionary", _) => "dictionary",
        (_, "table") => dataset.unwrap_or(kind),
        _ => kind,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::relation_phrase;

    #[test]
    fn a_relation_has_the_name_that_its_database_uses() {
        for (driver, kind, subtype, phrase) in [
            ("postgres", "table", "", "table"),
            ("postgres", "table", "foreign_table", "foreign table"),
            ("postgres", "view", "materialized_view", "materialized view"),
            ("clickhouse", "table", "dictionary", "dictionary"),
            ("mongodb", "table", "", "collection"),
            ("mongodb", "view", "", "view"),
            ("valkey", "table", "", "key group"),
        ] {
            assert_eq!(relation_phrase(driver, kind, subtype), phrase);
        }
    }
}
