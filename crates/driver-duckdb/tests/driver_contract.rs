#[path = "../../driver-api/tests/support/driver_contract.rs"]
mod contract;
#[path = "support/engine.rs"]
mod engine;

macro_rules! contract_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test]
            #[ignore = "requires the DuckDB engine"]
            async fn $name() {
                let folder = tempfile::tempdir().unwrap();
                let path = folder.path().join("contract.duckdb");
                contract::$name(&engine::driver(), || engine::options(&path, false)).await;
            }
        )*
    };
}

contract_tests!(
    bounded_results,
    close_rolls_back,
    cancellation_generation,
    schema_preflight_preserves_session,
);
