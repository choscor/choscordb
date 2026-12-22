use choscordb_driver_mssql::SqlServerDriver;
#[path = "../../driver-api/tests/support/driver_contract.rs"]
mod contract;
#[path = "support/server.rs"]
mod server;

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn bounded_results() {
    contract::bounded_results(&SqlServerDriver, server::options).await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn close_rolls_back() {
    contract::close_rolls_back(&SqlServerDriver, server::options).await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn cancellation_generation() {
    contract::cancellation_generation(&SqlServerDriver, server::options).await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn schema_preflight_preserves_session() {
    contract::schema_preflight_preserves_session(&SqlServerDriver, server::options).await;
}
