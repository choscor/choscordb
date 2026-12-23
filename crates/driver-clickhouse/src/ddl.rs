use crate::catalog::{of_table, required};
use crate::error::{stale, unsupported};
use crate::object::{ClickHouseObject, Relation, qualified, quote};
use crate::session::Client;
use choscordb_driver_api::{
    DriverError, ErrorKind, ObjectId, Result, TableRef, clickhouse_literal as literal,
};

const MAX_DDL: usize = 8 * 1024 * 1024;

pub(crate) async fn object_ddl(client: &mut Client, object: &ObjectId) -> Result<String> {
    let (sql, missing) = match ClickHouseObject::parse(object)? {
        ClickHouseObject::Schema(name) => {
            (format!("SHOW CREATE DATABASE {}", quote(&name)), "database")
        }
        ClickHouseObject::Relation(name, Relation::Dictionary) => (
            format!("SHOW CREATE DICTIONARY {}", qualified(&name)),
            "dictionary",
        ),
        ClickHouseObject::Relation(name, _) => (
            format!("SHOW CREATE TABLE {}", qualified(&name)),
            "table or view",
        ),
        ClickHouseObject::Function(name) => (
            format!(
                "SELECT formatQuery(create_query) FROM system.functions WHERE name = {} AND create_query != ''",
                literal(&name)
            ),
            "function definition",
        ),
        ClickHouseObject::Index(table, name) => {
            return index_ddl(client, &table, &name).await;
        }
        ClickHouseObject::Group(..)
        | ClickHouseObject::Column(..)
        | ClickHouseObject::PrimaryKey(_) => {
            return Err(unsupported("DDL is unavailable for this ClickHouse object"));
        }
    };
    let ddl = required(
        client
            .first(sql)
            .await?
            .ok_or_else(|| stale(missing))?
            .into_iter()
            .next(),
    )?;
    if ddl.len() > MAX_DDL {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "The object DDL exceeds the display limit",
        ));
    }
    Ok(ddl)
}

async fn index_ddl(client: &mut Client, table: &TableRef, name: &str) -> Result<String> {
    let row = client
                .first(format!(
                    "SELECT expr, type_full, toString(granularity) FROM system.data_skipping_indices WHERE {} AND name = {}",
                    of_table(table),
                    literal(name)
                ))
                .await?
                .ok_or_else(|| stale("index"))?;
    let mut values = row.into_iter();
    let mut next = || required(values.next());
    Ok(format!(
        "ALTER TABLE {}\n    ADD INDEX {} ({}) TYPE {} GRANULARITY {}",
        qualified(table),
        quote(name),
        next()?,
        next()?,
        next()?
    ))
}
