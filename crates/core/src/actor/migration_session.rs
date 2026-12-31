use super::*;
use crate::migration::plan::Product;
use crate::operation::Stops;

const MYSQL_SAVED: &str =
    "SELECT @@SESSION.time_zone, @@SESSION.sql_mode, @@SESSION.foreign_key_checks";
const MYSQL_COPY: &str = "SET SESSION time_zone = '+00:00', sql_mode = 'STRICT_ALL_TABLES,NO_AUTO_VALUE_ON_ZERO,ALLOW_INVALID_DATES,NO_ENGINE_SUBSTITUTION'";

pub(super) async fn find_row(
    connection: &mut dyn Connection,
    sql: &str,
    stops: &Stops,
) -> Result<Option<Row>> {
    let handle = connection.cancellation_handle();
    let read = async {
        let mut cursor = connection.execute(sql, QueryOptions::default()).await?;
        let page = cursor.fetch_page(PageSize::new(MIN_PAGE_SIZE)?).await;
        let closed = cursor.close().await;
        let page = page?;
        closed?;
        Ok(page.rows)
    };
    let rows = stops.interruptible(handle, read).await?;
    Ok(rows.into_iter().next())
}

pub(super) async fn first_row(
    connection: &mut dyn Connection,
    sql: &str,
    stops: &Stops,
) -> Result<Row> {
    find_row(connection, sql, stops)
        .await?
        .ok_or_else(|| DriverError::new(ErrorKind::Query, "The database returned no row."))
}

pub(super) fn cell_text(value: Option<&Value>) -> Result<String> {
    match value {
        Some(Value::Integer(number)) => Ok(number.to_string()),
        Some(Value::Decimal(text) | Value::Text(text)) => Ok(text.clone()),
        _ => Err(DriverError::new(
            ErrorKind::Query,
            "The database returned an unexpected value.",
        )),
    }
}

fn mysql_text(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

pub(super) struct SavedSession(Option<String>);

impl SavedSession {
    pub(super) async fn prepare(
        connection: &mut dyn Connection,
        product: Product,
        stops: &Stops,
    ) -> Result<Self> {
        if product.driver != GridEditDriver::Mysql {
            return Ok(Self(None));
        }
        let row = first_row(connection, MYSQL_SAVED, stops).await?;
        let mut values = row.iter();
        let restore = format!(
            "SET SESSION time_zone = {}, sql_mode = {}, foreign_key_checks = {}",
            mysql_text(&cell_text(values.next())?),
            mysql_text(&cell_text(values.next())?),
            cell_text(values.next())?
        );
        super::sql_file::execute(connection, MYSQL_COPY, stops).await?;
        Ok(Self(Some(restore)))
    }

    pub(super) async fn restore(self, connection: &mut dyn Connection) -> Result<()> {
        match self.0 {
            Some(sql) => execute_ddl(connection, &sql).await,
            None => Ok(()),
        }
    }
}

pub(super) async fn check_no_transaction(
    connection: &mut dyn Connection,
    (side, work): (&str, &str),
    stops: &Stops,
) -> Result<()> {
    match stops.until_closed(connection.transaction_state()).await? {
        Some(true) => Err(DriverError::new(
            ErrorKind::InvalidInput,
            format!("Commit or roll back the open transaction of the {side} before you {work}."),
        )),
        _ => Ok(()),
    }
}

pub(super) async fn check_character_set(
    connection: &mut dyn Connection,
    driver: GridEditDriver,
    stops: &Stops,
) -> Result<()> {
    if driver != GridEditDriver::Oracle {
        return Ok(());
    }
    let sql = "SELECT value FROM nls_database_parameters WHERE parameter = 'NLS_CHARACTERSET'";
    let row = first_row(connection, sql, stops).await?;
    let name = cell_text(row.first())?;
    if name.contains("UTF8") {
        Ok(())
    } else {
        Err(DriverError::new(
            ErrorKind::InvalidInput,
            format!(
                "The target Oracle database uses the character set {name}, which cannot store each character. Use a database with AL32UTF8."
            ),
        ))
    }
}
