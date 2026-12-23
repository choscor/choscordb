use crate::normalize;
use choscordb_driver_api::{DriverError, ErrorKind, Result};
use mysql_async::prelude::FromRow;
use mysql_async::{FromRowError, Row};

pub(crate) struct Checked<T>(std::result::Result<T, FromRowError>);

impl<T: FromRow> FromRow for Checked<T> {
    fn from_row_opt(row: Row) -> std::result::Result<Self, FromRowError> {
        Ok(Self(T::from_row_opt(row)))
    }
}

impl<T> Checked<T> {
    fn read(self) -> Result<T> {
        self.0.map_err(|_| {
            DriverError::new(
                ErrorKind::Query,
                "The server returned catalog data that ChoscorDB cannot read.",
            )
        })
    }
}

pub(crate) fn rows<T>(rows: mysql_async::Result<Vec<Checked<T>>>) -> Result<Vec<T>> {
    rows.map_err(normalize)?
        .into_iter()
        .map(Checked::read)
        .collect()
}

pub(crate) fn row<T>(row: mysql_async::Result<Option<Checked<T>>>) -> Result<Option<T>> {
    row.map_err(normalize)?.map(Checked::read).transpose()
}
