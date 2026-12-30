use super::column_kind::{ColumnKind, DecimalSize};
use choscordb_driver_api::GridEditDriver;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TargetType {
    pub(crate) sql: String,
    pub(crate) stored: ColumnKind,
}

const KEY_CHARACTERS: u32 = 255;
const KEY_BYTES: u32 = 255;

fn kept(sql: impl Into<String>, stored: ColumnKind) -> TargetType {
    TargetType {
        sql: sql.into(),
        stored,
    }
}

fn text(sql: impl Into<String>) -> TargetType {
    kept(sql, ColumnKind::Text { characters: None })
}

fn sized_text(name: &str, characters: u32, suffix: &str) -> TargetType {
    kept(
        format!("{name}({characters}{suffix})"),
        ColumnKind::Text {
            characters: Some(characters),
        },
    )
}

fn sized_binary(name: &str, bytes: u32) -> TargetType {
    kept(
        format!("{name}({bytes})"),
        ColumnKind::Binary { bytes: Some(bytes) },
    )
}

fn decimal_type(name: &str, size: DecimalSize) -> TargetType {
    kept(
        format!("{name}({},{})", size.precision, size.scale),
        ColumnKind::Decimal(Some(size)),
    )
}

fn integer_digits(bits: u32) -> u32 {
    match bits {
        ..=8 => 3,
        9..=16 => 5,
        17..=32 => 10,
        33..=64 => 20,
        65..=128 => 39,
        129..=256 => 78,
        _ => 155,
    }
}

fn whole(bits: u32) -> DecimalSize {
    DecimalSize {
        precision: integer_digits(bits),
        scale: 0,
    }
}

#[derive(Clone, Copy)]
struct DecimalLimit {
    precision: u32,
    scale: u32,
    usual_scale: u32,
}

impl DecimalLimit {
    fn fitted(self, size: Option<DecimalSize>) -> DecimalSize {
        let scale = size.map_or(self.usual_scale, |size| size.scale.min(self.scale));
        match size {
            Some(size) if size.precision <= self.precision && size.scale == scale => size,
            _ => DecimalSize {
                precision: self.precision,
                scale,
            },
        }
    }
}

const DECIMAL_38: DecimalLimit = DecimalLimit {
    precision: 38,
    scale: 38,
    usual_scale: 10,
};
const MYSQL_DECIMAL: DecimalLimit = DecimalLimit {
    precision: 65,
    scale: 30,
    usual_scale: 30,
};
const CLICKHOUSE_DECIMAL: DecimalLimit = DecimalLimit {
    precision: 76,
    scale: 76,
    usual_scale: 20,
};

fn postgres(kind: ColumnKind) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("boolean", kind),
        ColumnKind::Integer { bits, signed } => match bits + u32::from(!signed) {
            ..=16 => kept("smallint", kind),
            17..=32 => kept("integer", kind),
            33..=64 => kept("bigint", kind),
            _ => decimal_type("numeric", whole(bits)),
        },
        ColumnKind::Decimal(None) => kept("numeric", kind),
        ColumnKind::Decimal(Some(size)) => decimal_type("numeric", size),
        ColumnKind::Real { double: true } => kept("double precision", kind),
        ColumnKind::Real { double: false } => kept("real", kind),
        ColumnKind::Text {
            characters: Some(characters @ 1..=10_485_760),
        } => sized_text("varchar", characters, ""),
        ColumnKind::Binary { .. } => kept("bytea", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("date", kind),
        ColumnKind::Time { .. } => kept("time", ColumnKind::Time { digits: 6 }),
        ColumnKind::Timestamp { zone, .. } => kept(
            if zone { "timestamptz" } else { "timestamp" },
            ColumnKind::Timestamp { digits: 6, zone },
        ),
        ColumnKind::Uuid => kept("uuid", kind),
        ColumnKind::Json => kept("json", kind),
        ColumnKind::Text { .. } | ColumnKind::Other | ColumnKind::Unreadable => text("text"),
    }
}

fn mysql_integer(bits: u32, signed: bool) -> TargetType {
    let name = match bits {
        ..=8 => "tinyint",
        9..=16 => "smallint",
        17..=32 => "int",
        33..=64 => "bigint",
        65..=128 => return decimal_type("decimal", whole(bits)),
        _ => return text("longtext"),
    };
    let suffix = if signed { "" } else { " unsigned" };
    kept(
        format!("{name}{suffix}"),
        ColumnKind::Integer { bits, signed },
    )
}

fn mysql_text(characters: Option<u32>, key: bool) -> TargetType {
    match characters {
        _ if key => {
            let mut keyed = sized_text("varchar", characters.unwrap_or(KEY_CHARACTERS), "");
            keyed
                .sql
                .push_str(" CHARACTER SET utf8mb4 COLLATE utf8mb4_bin");
            keyed
        }
        Some(characters @ 1..=1000) => sized_text("varchar", characters, ""),
        _ => text("longtext"),
    }
}

fn mysql(kind: ColumnKind, key: bool) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("tinyint(1)", kind),
        ColumnKind::Integer { bits, signed } => mysql_integer(bits, signed),
        ColumnKind::Decimal(size) => decimal_type("decimal", MYSQL_DECIMAL.fitted(size)),
        ColumnKind::Real { double: true } => kept("double", kind),
        ColumnKind::Real { double: false } => kept("float", kind),
        ColumnKind::Text { characters } => mysql_text(characters, key),
        ColumnKind::Binary { bytes } if key => {
            sized_binary("varbinary", bytes.unwrap_or(KEY_BYTES))
        }
        ColumnKind::Binary {
            bytes: Some(bytes @ 1..=1000),
        } => sized_binary("varbinary", bytes),
        ColumnKind::Binary { .. } => kept("longblob", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("date", kind),
        ColumnKind::Time { .. } => kept("time(6)", ColumnKind::Time { digits: 6 }),
        ColumnKind::Timestamp { .. } => kept(
            "datetime(6)",
            ColumnKind::Timestamp {
                digits: 6,
                zone: false,
            },
        ),
        ColumnKind::Uuid => kept(
            "char(36) CHARACTER SET ascii COLLATE ascii_general_ci",
            kind,
        ),
        ColumnKind::Json => kept("json", kind),
        ColumnKind::Other | ColumnKind::Unreadable => mysql_text(None, key),
    }
}

fn sqlite(kind: ColumnKind) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("BOOLEAN", kind),
        ColumnKind::Integer { bits, signed } if bits < 64 || (bits == 64 && signed) => {
            kept("INTEGER", kind)
        }
        ColumnKind::Decimal(Some(size)) if size.precision <= 15 => decimal_type("DECIMAL", size),
        ColumnKind::Integer { .. } | ColumnKind::Decimal(_) => text("TEXT"),
        ColumnKind::Real { .. } => kept("REAL", kind),
        ColumnKind::Text {
            characters: Some(characters),
        } => kept(
            format!("VARCHAR({characters})"),
            ColumnKind::Text { characters: None },
        ),
        ColumnKind::Binary { .. } => kept("BLOB", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("DATE", kind),
        ColumnKind::Time { .. } => kept("TIME", ColumnKind::Time { digits: 9 }),
        ColumnKind::Timestamp { zone, .. } => {
            kept("DATETIME", ColumnKind::Timestamp { digits: 9, zone })
        }
        ColumnKind::Uuid => kept("UUID", kind),
        ColumnKind::Json => kept("JSON TEXT", kind),
        ColumnKind::Text { .. } | ColumnKind::Other | ColumnKind::Unreadable => text("TEXT"),
    }
}

fn duckdb_integer(bits: u32, signed: bool) -> TargetType {
    let name = match (bits, signed) {
        (..=8, true) => "TINYINT",
        (..=8, false) => "UTINYINT",
        (9..=16, true) => "SMALLINT",
        (9..=16, false) => "USMALLINT",
        (17..=32, true) => "INTEGER",
        (17..=32, false) => "UINTEGER",
        (33..=64, true) => "BIGINT",
        (33..=64, false) => "UBIGINT",
        (65..=128, true) => "HUGEINT",
        (65..=128, false) => "UHUGEINT",
        _ => return text("VARCHAR"),
    };
    kept(name, ColumnKind::Integer { bits, signed })
}

fn duckdb_timestamp(digits: u32, zone: bool) -> TargetType {
    match (zone, digits) {
        (true, _) => kept(
            "TIMESTAMP WITH TIME ZONE",
            ColumnKind::Timestamp { digits: 6, zone },
        ),
        (false, ..=6) => kept("TIMESTAMP", ColumnKind::Timestamp { digits: 6, zone }),
        (false, _) => kept("TIMESTAMP_NS", ColumnKind::Timestamp { digits: 9, zone }),
    }
}

fn duckdb(kind: ColumnKind) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("BOOLEAN", kind),
        ColumnKind::Integer { bits, signed } => duckdb_integer(bits, signed),
        ColumnKind::Decimal(size) => decimal_type("DECIMAL", DECIMAL_38.fitted(size)),
        ColumnKind::Real { double: true } => kept("DOUBLE", kind),
        ColumnKind::Real { double: false } => kept("FLOAT", kind),
        ColumnKind::Binary { .. } => kept("BLOB", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("DATE", kind),
        ColumnKind::Time { .. } => kept("TIME", ColumnKind::Time { digits: 6 }),
        ColumnKind::Timestamp { digits, zone } => duckdb_timestamp(digits, zone),
        ColumnKind::Uuid => kept("UUID", kind),
        ColumnKind::Json => kept("JSON", kind),
        ColumnKind::Text { .. } | ColumnKind::Other | ColumnKind::Unreadable => text("VARCHAR"),
    }
}

fn sql_server_integer(bits: u32, signed: bool) -> TargetType {
    let name = match (bits, signed) {
        (..=8, false) => "tinyint",
        (..=8, true) | (9..=16, true) => "smallint",
        (9..=16, false) | (17..=32, true) => "int",
        (17..=32, false) | (33..=64, true) => "bigint",
        (33..=64, false) => return decimal_type("decimal", whole(bits)),
        _ => return decimal_type("decimal", DECIMAL_38.fitted(Some(whole(bits)))),
    };
    kept(name, ColumnKind::Integer { bits, signed })
}

fn sql_server_text(characters: Option<u32>, key: bool) -> TargetType {
    match characters {
        _ if key => {
            let mut keyed = sized_text("nvarchar", characters.unwrap_or(KEY_CHARACTERS), "");
            keyed.sql.push_str(" COLLATE Latin1_General_100_BIN2");
            keyed
        }
        Some(characters @ 1..=4000) => sized_text("nvarchar", characters, ""),
        _ => text("nvarchar(max)"),
    }
}

fn sql_server(kind: ColumnKind, key: bool) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("bit", kind),
        ColumnKind::Integer { bits, signed } => sql_server_integer(bits, signed),
        ColumnKind::Decimal(size) => decimal_type("decimal", DECIMAL_38.fitted(size)),
        ColumnKind::Real { double: true } => kept("float", kind),
        ColumnKind::Real { double: false } => kept("real", kind),
        ColumnKind::Text { characters } => sql_server_text(characters, key),
        ColumnKind::Binary { bytes } if key => {
            sized_binary("varbinary", bytes.unwrap_or(KEY_BYTES))
        }
        ColumnKind::Binary {
            bytes: Some(bytes @ 1..=8000),
        } => sized_binary("varbinary", bytes),
        ColumnKind::Binary { .. } => kept("varbinary(max)", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("date", kind),
        ColumnKind::Time { .. } => kept("time(7)", ColumnKind::Time { digits: 7 }),
        ColumnKind::Timestamp { zone, .. } => kept(
            if zone {
                "datetimeoffset(7)"
            } else {
                "datetime2(7)"
            },
            ColumnKind::Timestamp { digits: 7, zone },
        ),
        ColumnKind::Uuid => kept("uniqueidentifier", kind),
        ColumnKind::Json => kept("nvarchar(max)", kind),
        ColumnKind::Other | ColumnKind::Unreadable => sql_server_text(None, key),
    }
}

fn oracle_text(characters: Option<u32>, key: bool) -> TargetType {
    match characters {
        _ if key => sized_text("VARCHAR2", characters.unwrap_or(KEY_CHARACTERS), " CHAR"),
        Some(characters @ 1..=1000) => sized_text("VARCHAR2", characters, " CHAR"),
        _ => text("CLOB"),
    }
}

fn oracle(kind: ColumnKind, key: bool) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept(
            "NUMBER(1)",
            ColumnKind::Integer {
                bits: 8,
                signed: false,
            },
        ),
        ColumnKind::Integer { bits, .. } if bits <= 64 => {
            kept(format!("NUMBER({})", integer_digits(bits)), kind)
        }
        ColumnKind::Decimal(Some(size)) if size.precision <= 38 => decimal_type("NUMBER", size),
        ColumnKind::Integer { .. } | ColumnKind::Decimal(_) => {
            kept("NUMBER", ColumnKind::Decimal(None))
        }
        ColumnKind::Real { double: true } => kept("BINARY_DOUBLE", kind),
        ColumnKind::Real { double: false } => kept("BINARY_FLOAT", kind),
        ColumnKind::Text { characters } => oracle_text(characters, key),
        ColumnKind::Binary { bytes } if key => sized_binary("RAW", bytes.unwrap_or(KEY_BYTES)),
        ColumnKind::Binary {
            bytes: Some(bytes @ 1..=2000),
        } => sized_binary("RAW", bytes),
        ColumnKind::Binary { .. } => kept("BLOB", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("DATE", kind),
        ColumnKind::Time { .. } => sized_text("VARCHAR2", 40, " CHAR"),
        ColumnKind::Timestamp { zone, .. } => kept(
            if zone {
                "TIMESTAMP(9) WITH TIME ZONE"
            } else {
                "TIMESTAMP(9)"
            },
            ColumnKind::Timestamp { digits: 9, zone },
        ),
        ColumnKind::Uuid => kept("VARCHAR2(36 CHAR)", kind),
        ColumnKind::Json => kept("CLOB", kind),
        ColumnKind::Other | ColumnKind::Unreadable => oracle_text(None, key),
    }
}

fn clickhouse_integer(bits: u32, signed: bool) -> TargetType {
    let size = match bits {
        ..=8 => 8,
        9..=16 => 16,
        17..=32 => 32,
        33..=64 => 64,
        65..=128 => 128,
        129..=256 => 256,
        _ => return text("String"),
    };
    let name = if signed { "Int" } else { "UInt" };
    kept(
        format!("{name}{size}"),
        ColumnKind::Integer { bits, signed },
    )
}

fn clickhouse(kind: ColumnKind) -> TargetType {
    match kind {
        ColumnKind::Boolean => kept("Bool", kind),
        ColumnKind::Integer { bits, signed } => clickhouse_integer(bits, signed),
        ColumnKind::Decimal(size) => decimal_type("Decimal", CLICKHOUSE_DECIMAL.fitted(size)),
        ColumnKind::Real { double: true } => kept("Float64", kind),
        ColumnKind::Real { double: false } => kept("Float32", kind),
        ColumnKind::Binary { .. } => kept("String", ColumnKind::Binary { bytes: None }),
        ColumnKind::Date => kept("Date32", kind),
        ColumnKind::Timestamp { digits, zone } => {
            let digits = digits.clamp(3, 9);
            kept(
                format!("DateTime64({digits}, 'UTC')"),
                ColumnKind::Timestamp { digits, zone },
            )
        }
        ColumnKind::Uuid => kept("UUID", kind),
        ColumnKind::Json => kept("String", kind),
        ColumnKind::Time { .. }
        | ColumnKind::Text { .. }
        | ColumnKind::Other
        | ColumnKind::Unreadable => text("String"),
    }
}

pub(crate) fn target_type(driver: GridEditDriver, kind: ColumnKind, key: bool) -> TargetType {
    match driver {
        GridEditDriver::Postgres => postgres(kind),
        GridEditDriver::Mysql => mysql(kind, key),
        GridEditDriver::Sqlite => sqlite(kind),
        GridEditDriver::Duckdb => duckdb(kind),
        GridEditDriver::SqlServer => sql_server(kind, key),
        GridEditDriver::Oracle => oracle(kind, key),
        GridEditDriver::ClickHouse => clickhouse(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GridEditDriver as D;

    fn decimal(precision: u32, scale: u32) -> ColumnKind {
        ColumnKind::Decimal(Some(DecimalSize { precision, scale }))
    }

    #[test]
    fn a_target_type_holds_each_value_of_the_source_kind() {
        let unsigned_64 = ColumnKind::Integer {
            bits: 64,
            signed: false,
        };
        let zoned = ColumnKind::Timestamp {
            digits: 6,
            zone: true,
        };
        for (driver, kind, sql, stored) in [
            (D::Postgres, unsigned_64, "numeric(20,0)", decimal(20, 0)),
            (D::Mysql, unsigned_64, "bigint unsigned", unsigned_64),
            (D::SqlServer, unsigned_64, "decimal(20,0)", decimal(20, 0)),
            (D::Oracle, unsigned_64, "NUMBER(20)", unsigned_64),
            (D::ClickHouse, unsigned_64, "UInt64", unsigned_64),
            (
                D::Sqlite,
                unsigned_64,
                "TEXT",
                ColumnKind::Text { characters: None },
            ),
            (
                D::Mysql,
                ColumnKind::Decimal(None),
                "decimal(65,30)",
                decimal(65, 30),
            ),
            (D::Mysql, decimal(40, 38), "decimal(65,30)", decimal(65, 30)),
            (
                D::SqlServer,
                decimal(40, 0),
                "decimal(38,0)",
                decimal(38, 0),
            ),
            (
                D::Duckdb,
                decimal(38, 38),
                "DECIMAL(38,38)",
                decimal(38, 38),
            ),
            (
                D::Mysql,
                zoned,
                "datetime(6)",
                ColumnKind::Timestamp {
                    digits: 6,
                    zone: false,
                },
            ),
        ] {
            let target = target_type(driver, kind, false);
            assert_eq!((target.sql.as_str(), target.stored), (sql, stored));
        }
    }

    #[test]
    fn a_text_key_has_a_length_and_an_exact_comparison() {
        let kind = ColumnKind::Text { characters: None };
        for (driver, sql) in [
            (
                D::Mysql,
                "varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin",
            ),
            (
                D::SqlServer,
                "nvarchar(255) COLLATE Latin1_General_100_BIN2",
            ),
            (D::Oracle, "VARCHAR2(255 CHAR)"),
            (D::Postgres, "text"),
        ] {
            assert_eq!(target_type(driver, kind, true).sql, sql);
        }
    }
}
