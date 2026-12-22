use choscordb_driver_api::{DriverError, ErrorKind, Result};
use tokio_postgres::Row;
use tokio_postgres::row::RowIndex;
use tokio_postgres::types::FromSql;

pub(crate) fn field<'a, T: FromSql<'a>>(
    row: &'a Row,
    index: impl RowIndex + std::fmt::Display,
) -> Result<T> {
    row.try_get(&index).map_err(|error| {
        DriverError::new(
            ErrorKind::Query,
            format!("The server returned catalog data that ChoscorDB cannot read ({error})."),
        )
    })
}
