mod sql;
mod table;

pub use sql::{STATEMENT_COLUMNS, sql_statement, sql_tokens};
pub use table::{decimal, name, table_rows, text};

use proptest::test_runner::{Config, RngSeed};

const LIGHT_CASES: u32 = 1_000;
const FIXED_SEED: u64 = 0x0063_686f_7363_6f72;

fn number<T: std::str::FromStr>(name: &str, fallback: T) -> Result<T, String> {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(fallback),
        Ok(text) => text
            .parse()
            .map_err(|_| format!("{name} must be a number, not {text:?}")),
        Err(error) => Err(format!("{name}: {error}")),
    }
}

pub fn config() -> Result<Config, String> {
    Ok(Config {
        cases: number("PROPTEST_CASES", LIGHT_CASES)?,
        rng_seed: RngSeed::Fixed(number("PROPTEST_RNG_SEED", FIXED_SEED)?),
        max_shrink_iters: 20_000,
        failure_persistence: None,
        ..Config::default()
    })
}
