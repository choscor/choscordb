use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, PageSize, QueryOptions, Result, ResultCursor,
    Row,
};
use choscordb_driver_duckdb::DuckDbDriver;
use std::path::Path;

pub const LIBRARY_VARIABLE: &str = "CHOSCORDB_TEST_DUCKDB_LIBRARY";

pub fn driver() -> DuckDbDriver {
    let library = std::env::var_os(LIBRARY_VARIABLE)
        .unwrap_or_else(|| panic!("set {LIBRARY_VARIABLE} to the pinned DuckDB library"));
    DuckDbDriver::new(Some(library.into()))
}

pub fn options(path: &Path, read_only: bool) -> ConnectionOptions {
    ConnectionOptions::Duckdb {
        path: path.to_path_buf(),
        read_only,
    }
}

#[allow(dead_code, reason = "each test binary uses a subset of the helpers")]
pub async fn memory() -> Box<dyn Connection> {
    driver()
        .connect(options(Path::new(":memory:"), false))
        .await
        .unwrap()
}

#[allow(dead_code, reason = "each test binary uses a subset of the helpers")]
pub async fn drain(cursor: &mut dyn ResultCursor) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    loop {
        let page = cursor.fetch_page(PageSize::default()).await?;
        rows.extend(page.rows);
        if !page.has_more {
            return Ok(rows);
        }
    }
}

#[allow(dead_code, reason = "each test binary uses a subset of the helpers")]
pub async fn query(connection: &mut dyn Connection, sql: &str) -> Result<Vec<Row>> {
    let mut cursor = connection.execute(sql, QueryOptions::default()).await?;
    let rows = drain(&mut *cursor).await?;
    cursor.close().await?;
    Ok(rows)
}
