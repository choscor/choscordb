#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriverWorkflow {
    pub inspect_after_result: bool,
    pub sql_mode_before_execution: bool,
    pub columns_label: &'static str,
    pub table_label: &'static str,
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
        table_label: if document { "collection" } else { "table" },
        has_keys: !document,
        has_diagram: !document,
    }
}
