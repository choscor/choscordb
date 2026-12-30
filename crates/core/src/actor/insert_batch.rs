use crate::migration::literal::{RowLiterals, oracle_blob};
use choscordb_driver_api::GridEditDriver;

const INSERT_ROWS: usize = 500;
const ORACLE_BLOCK_ROWS: usize = 100;
const INSERT_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct Batch {
    text: String,
    pub(super) blobs: usize,
    declared: String,
    filled: String,
    pub(super) rows: usize,
}

impl Batch {
    pub(super) fn full(&self, driver: GridEditDriver) -> bool {
        let limit = if driver == GridEditDriver::Oracle {
            ORACLE_BLOCK_ROWS
        } else {
            INSERT_ROWS
        };
        self.rows >= limit || self.text.len() + self.filled.len() >= INSERT_BYTES
    }

    pub(super) fn add(&mut self, row: RowLiterals, insert: &str, driver: GridEditDriver) {
        let values = row.values.join(", ");
        for blob in &row.blobs {
            self.blobs += 1;
            let (declared, filled) = oracle_blob(self.blobs, blob);
            self.declared.push_str(&declared);
            self.filled.push_str(&filled);
        }
        if driver == GridEditDriver::Oracle {
            self.text.push_str(&format!("{insert}({values}); "));
        } else {
            let separator = if self.rows == 0 { insert } else { ", " };
            self.text.push_str(&format!("{separator}({values})"));
        }
        self.rows += 1;
    }

    pub(super) fn statement(&self, driver: GridEditDriver) -> String {
        if driver != GridEditDriver::Oracle {
            return self.text.clone();
        }
        let declare = if self.declared.is_empty() {
            String::new()
        } else {
            format!("DECLARE {} ", self.declared)
        };
        format!("{declare}BEGIN {} {}END;", self.filled, self.text)
    }
}
