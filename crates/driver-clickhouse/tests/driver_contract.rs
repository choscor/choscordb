use choscordb_driver_clickhouse::ClickHouseDriver;
#[path = "../../driver-api/tests/support/driver_contract.rs"]
#[allow(
    dead_code,
    reason = "ClickHouse has no transactions and no plain UPDATE, so it runs a part of the suite"
)]
mod contract;
#[path = "support/server.rs"]
mod server;

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn cancellation_generation() {
    contract::cancellation_generation(&ClickHouseDriver, server::options).await;
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn schema_preflight_preserves_session() {
    contract::schema_preflight_preserves_session(&ClickHouseDriver, server::options).await;
}
