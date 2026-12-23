mod driver;
mod files;
mod panics;
pub mod server;
mod sql;
mod text;
mod values;

pub use panics::check;

pub type Run = fn(&[u8]) -> std::io::Result<()>;

pub struct Target {
    pub name: &'static str,
    pub run: Run,
    pub contained_faults: Option<&'static str>,
}

const fn target(name: &'static str, run: Run) -> Target {
    Target {
        name,
        run,
        contained_faults: None,
    }
}

pub const TARGETS: &[Target] = &[
    target("sql_text", sql::sql_text),
    target("sql_edit", sql::sql_edit),
    target("sql_script", sql::sql_script),
    target("postgres_value", values::postgres_value),
    target("value_preview", values::value_preview),
    Target {
        name: "pdf_preview",
        run: values::pdf_preview,
        contained_faults: Some("/hayro"),
    },
    target("explain_plan", values::explain_plan),
    target("result_values", values::result_values),
    target("grid_paste", values::grid_paste),
    target("import_file", files::import_file),
    target("pin_file", files::pin_file),
    target("profile_store", files::profile_store),
    Target {
        name: "sqlite_file",
        run: files::sqlite_file,
        contained_faults: Some("/rusqlite-"),
    },
    target("certificate_file", files::certificate_file),
    target("postgres_server", server::postgres_server),
    Target {
        name: "mysql_server",
        run: server::mysql_server,
        contained_faults: Some("/mysql_async-"),
    },
    target("sql_server", server::sql_server),
];

pub fn find(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|target| target.name == name)
}
