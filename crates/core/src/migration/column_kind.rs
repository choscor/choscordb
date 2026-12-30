use choscordb_driver_api::{GridEditDriver, clickhouse_value_type};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    Boolean,
    Integer { bits: u32, signed: bool },
    Decimal(Option<DecimalSize>),
    Real { double: bool },
    Text { characters: Option<u32> },
    Binary { bytes: Option<u32> },
    Date,
    Time { digits: u32 },
    Timestamp { digits: u32, zone: bool },
    Uuid,
    Json,
    Other,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecimalSize {
    pub precision: u32,
    pub scale: u32,
}

const TEXT: ColumnKind = ColumnKind::Text { characters: None };
const BINARY: ColumnKind = ColumnKind::Binary { bytes: None };
const SINGLE: ColumnKind = ColumnKind::Real { double: false };
const DOUBLE: ColumnKind = ColumnKind::Real { double: true };

fn signed(bits: u32) -> ColumnKind {
    ColumnKind::Integer { bits, signed: true }
}

fn unsigned(bits: u32) -> ColumnKind {
    ColumnKind::Integer {
        bits,
        signed: false,
    }
}

fn decimal(precision: u32, scale: u32) -> ColumnKind {
    ColumnKind::Decimal(Some(DecimalSize { precision, scale }))
}

struct TypeName {
    words: String,
    arguments: Vec<String>,
}

impl TypeName {
    fn parse(database_type: &str) -> Self {
        let lower = database_type.trim().to_lowercase();
        let Some((head, rest)) = lower.split_once('(') else {
            return Self {
                words: lower,
                arguments: Vec::new(),
            };
        };
        let (inside, tail) = rest.split_once(')').unwrap_or((rest, ""));
        let words = format!("{} {}", head.trim(), tail.trim());
        Self {
            words: words.trim().to_owned(),
            arguments: inside
                .split(',')
                .map(|argument| argument.trim().to_owned())
                .collect(),
        }
    }

    fn number(&self, index: usize) -> Option<u32> {
        self.arguments
            .get(index)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    }

    fn size(&self) -> Option<u32> {
        self.number(0)
    }

    fn text(&self) -> ColumnKind {
        ColumnKind::Text {
            characters: self.size(),
        }
    }

    fn binary(&self) -> ColumnKind {
        ColumnKind::Binary { bytes: self.size() }
    }

    fn decimal(&self) -> ColumnKind {
        let Some(precision) = self.number(0) else {
            return ColumnKind::Decimal(None);
        };
        let scale = self
            .arguments
            .get(1)
            .map_or(Some(0), |scale| scale.parse::<i32>().ok())
            .unwrap_or(0);
        match u32::try_from(scale) {
            Ok(scale) => decimal(precision.max(scale), scale),
            Err(_) => decimal(precision.saturating_add(scale.unsigned_abs()), 0),
        }
    }

    fn timestamp(&self, digits: u32, zone: bool) -> ColumnKind {
        ColumnKind::Timestamp {
            digits: self.size().unwrap_or(digits),
            zone,
        }
    }

    fn time(&self, digits: u32) -> ColumnKind {
        ColumnKind::Time {
            digits: self.size().unwrap_or(digits),
        }
    }
}

fn postgres(name: &TypeName) -> ColumnKind {
    match name.words.as_str() {
        "smallint" => signed(16),
        "integer" => signed(32),
        "bigint" => signed(64),
        "numeric" => name.decimal(),
        "real" => SINGLE,
        "double precision" => DOUBLE,
        "boolean" => ColumnKind::Boolean,
        "character varying" | "character" => name.text(),
        "text" | "name" | "\"char\"" | "xml" => TEXT,
        "bytea" => BINARY,
        "date" => ColumnKind::Date,
        "time without time zone" => name.time(6),
        "timestamp without time zone" => name.timestamp(6, false),
        "timestamp with time zone" => name.timestamp(6, true),
        "uuid" => ColumnKind::Uuid,
        "json" | "jsonb" => ColumnKind::Json,
        _ => ColumnKind::Other,
    }
}

fn mysql_integer(words: &str) -> Option<ColumnKind> {
    let bits = match words.split(' ').next()? {
        "tinyint" => 8,
        "smallint" => 16,
        "mediumint" | "int" => 32,
        "bigint" => 64,
        _ => return None,
    };
    Some(ColumnKind::Integer {
        bits,
        signed: !words.contains("unsigned"),
    })
}

fn mysql(name: &TypeName) -> ColumnKind {
    if let Some(integer) = mysql_integer(&name.words) {
        return integer;
    }
    match name.words.split(' ').next().unwrap_or_default() {
        "decimal" => name.decimal(),
        "float" => SINGLE,
        "double" => DOUBLE,
        "bit" if name.size() == Some(1) => ColumnKind::Boolean,
        "bit" => unsigned(64),
        "year" => signed(16),
        "char" | "varchar" => name.text(),
        "tinytext" | "text" | "mediumtext" | "longtext" => TEXT,
        "binary" | "varbinary" => name.binary(),
        "tinyblob" | "blob" | "mediumblob" | "longblob" => BINARY,
        "date" => ColumnKind::Date,
        "time" => name.time(0),
        "datetime" => name.timestamp(0, false),
        "timestamp" => name.timestamp(0, true),
        "json" => ColumnKind::Json,
        "uuid" => ColumnKind::Uuid,
        "geometry" | "point" | "linestring" | "polygon" | "multipoint" | "multilinestring"
        | "multipolygon" | "geometrycollection" | "geomcollection" => BINARY,
        _ => ColumnKind::Other,
    }
}

fn oracle_number(name: &TypeName) -> ColumnKind {
    let whole = name.arguments.get(1).is_none_or(|scale| scale == "0");
    match name.size() {
        Some(precision) if whole && precision <= 18 => signed(match precision {
            ..=4 => 16,
            5..=9 => 32,
            _ => 64,
        }),
        _ => name.decimal(),
    }
}

fn oracle(name: &TypeName) -> ColumnKind {
    match name.words.as_str() {
        "number" => oracle_number(name),
        "integer" => decimal(38, 0),
        "float" => ColumnKind::Decimal(None),
        "binary_float" => SINGLE,
        "binary_double" => DOUBLE,
        "boolean" => ColumnKind::Boolean,
        "varchar2" | "nvarchar2" | "char" | "nchar" => name.text(),
        "clob" | "nclob" | "long" | "xmltype" => TEXT,
        "raw" => name.binary(),
        "blob" | "long raw" => BINARY,
        "date" => ColumnKind::Timestamp {
            digits: 0,
            zone: false,
        },
        "timestamp" => name.timestamp(6, false),
        "timestamp with time zone" | "timestamp with local time zone" => name.timestamp(6, true),
        "json" => ColumnKind::Json,
        "bfile" => ColumnKind::Unreadable,
        _ => ColumnKind::Other,
    }
}

fn sql_server(name: &TypeName) -> ColumnKind {
    match name.words.as_str() {
        "tinyint" => unsigned(8),
        "smallint" => signed(16),
        "int" => signed(32),
        "bigint" => signed(64),
        "bit" => ColumnKind::Boolean,
        "decimal" | "numeric" => name.decimal(),
        "money" => decimal(19, 4),
        "smallmoney" => decimal(10, 4),
        "real" => SINGLE,
        "float" => DOUBLE,
        "date" => ColumnKind::Date,
        "time" => name.time(7),
        "smalldatetime" => name.timestamp(0, false),
        "datetime" => name.timestamp(3, false),
        "datetime2" => name.timestamp(7, false),
        "datetimeoffset" => name.timestamp(7, true),
        "char" | "nchar" | "varchar" | "nvarchar" => name.text(),
        "text" | "ntext" | "xml" => TEXT,
        "binary" | "varbinary" => name.binary(),
        "image" | "hierarchyid" | "geometry" | "geography" => BINARY,
        "rowversion" | "timestamp" => ColumnKind::Binary { bytes: Some(8) },
        "uniqueidentifier" => ColumnKind::Uuid,
        "json" => ColumnKind::Json,
        _ => ColumnKind::Other,
    }
}

fn duckdb(name: &TypeName, database_type: &str) -> ColumnKind {
    if database_type.ends_with(']') {
        return ColumnKind::Other;
    }
    match name.words.as_str() {
        "boolean" => ColumnKind::Boolean,
        "tinyint" => signed(8),
        "smallint" => signed(16),
        "integer" => signed(32),
        "bigint" => signed(64),
        "hugeint" => signed(128),
        "utinyint" => unsigned(8),
        "usmallint" => unsigned(16),
        "uinteger" => unsigned(32),
        "ubigint" => unsigned(64),
        "uhugeint" => unsigned(128),
        "bignum" => ColumnKind::Decimal(None),
        "decimal" => name.decimal(),
        "float" => SINGLE,
        "double" => DOUBLE,
        "varchar" => TEXT,
        "blob" => BINARY,
        "date" => ColumnKind::Date,
        "time" => name.time(6),
        "time_ns" => name.time(9),
        "timestamp" => name.timestamp(6, false),
        "timestamp_s" => name.timestamp(0, false),
        "timestamp_ms" => name.timestamp(3, false),
        "timestamp_ns" => name.timestamp(9, false),
        "timestamp with time zone" => name.timestamp(6, true),
        "timestamp_ns with time zone" => name.timestamp(9, true),
        "uuid" => ColumnKind::Uuid,
        "json" => ColumnKind::Json,
        "variant" => ColumnKind::Unreadable,
        _ => ColumnKind::Other,
    }
}

fn clickhouse_integer(words: &str) -> Option<ColumnKind> {
    let (signed, bits) = match words.strip_prefix("uint") {
        Some(bits) => (false, bits),
        None => (true, words.strip_prefix("int")?),
    };
    let bits = bits.parse().ok()?;
    Some(ColumnKind::Integer { bits, signed })
}

fn clickhouse(database_type: &str) -> ColumnKind {
    let name = TypeName::parse(clickhouse_value_type(database_type));
    if let Some(integer) = clickhouse_integer(&name.words) {
        return integer;
    }
    match name.words.as_str() {
        "bool" => ColumnKind::Boolean,
        "bfloat16" | "float32" => SINGLE,
        "float64" => DOUBLE,
        "decimal" => name.decimal(),
        "string" | "enum8" | "enum16" => TEXT,
        "fixedstring" => BINARY,
        "date" | "date32" => ColumnKind::Date,
        "time" | "time64" => name.time(0),
        "datetime" => ColumnKind::Timestamp {
            digits: 0,
            zone: true,
        },
        "datetime64" => name.timestamp(3, true),
        "uuid" => ColumnKind::Uuid,
        "json" => ColumnKind::Json,
        "aggregatefunction" => ColumnKind::Unreadable,
        _ => ColumnKind::Other,
    }
}

fn sqlite(name: &TypeName) -> ColumnKind {
    match name.words.as_str() {
        "boolean" | "bool" => ColumnKind::Boolean,
        "date" => ColumnKind::Date,
        "time" => name.time(9),
        "datetime" | "timestamp" => name.timestamp(9, false),
        "uuid" => ColumnKind::Uuid,
        "json" | "json text" => ColumnKind::Json,
        "decimal" | "numeric" => name.decimal(),
        words if words.contains("int") => signed(64),
        words
            if ["char", "clob", "text"]
                .iter()
                .any(|part| words.contains(part)) =>
        {
            TEXT
        }
        words if words.contains("blob") => BINARY,
        words
            if ["real", "floa", "doub"]
                .iter()
                .any(|part| words.contains(part)) =>
        {
            DOUBLE
        }
        _ => ColumnKind::Other,
    }
}

pub(crate) fn column_kind(driver: GridEditDriver, database_type: &str) -> ColumnKind {
    let name = TypeName::parse(database_type);
    match driver {
        GridEditDriver::Postgres => postgres(&name),
        GridEditDriver::Mysql => mysql(&name),
        GridEditDriver::Oracle => oracle(&name),
        GridEditDriver::SqlServer => sql_server(&name),
        GridEditDriver::Duckdb => duckdb(&name, database_type),
        GridEditDriver::ClickHouse => clickhouse(database_type),
        GridEditDriver::Sqlite => sqlite(&name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_database_type_has_a_kind_that_other_databases_understand() {
        use GridEditDriver as D;
        for (driver, database_type, expected) in [
            (D::Postgres, "numeric(40,10)", decimal(40, 10)),
            (D::Postgres, "numeric", ColumnKind::Decimal(None)),
            (D::Postgres, "numeric(5,-2)", decimal(7, 0)),
            (
                D::Postgres,
                "timestamp(3) with time zone",
                ColumnKind::Timestamp {
                    digits: 3,
                    zone: true,
                },
            ),
            (D::Postgres, "integer[]", ColumnKind::Other),
            (D::Postgres, "time with time zone", ColumnKind::Other),
            (D::Mysql, "bigint(20) unsigned", unsigned(64)),
            (D::Mysql, "tinyint(1)", signed(8)),
            (D::Mysql, "bit(1)", ColumnKind::Boolean),
            (D::Mysql, "enum('a','b')", ColumnKind::Other),
            (D::Oracle, "NUMBER(10)", signed(64)),
            (D::Oracle, "NUMBER(38,10)", decimal(38, 10)),
            (D::Oracle, "NUMBER(*,2)", ColumnKind::Decimal(None)),
            (
                D::Oracle,
                "TIMESTAMP(6) WITH LOCAL TIME ZONE",
                ColumnKind::Timestamp {
                    digits: 6,
                    zone: true,
                },
            ),
            (
                D::Oracle,
                "VARCHAR2(200 CHAR)",
                ColumnKind::Text {
                    characters: Some(200),
                },
            ),
            (D::SqlServer, "nvarchar(max)", TEXT),
            (D::SqlServer, "varbinary(max)", BINARY),
            (D::Duckdb, "INTEGER[]", ColumnKind::Other),
            (D::Duckdb, "DECIMAL(6,2)[]", ColumnKind::Other),
            (
                D::ClickHouse,
                "LowCardinality(Nullable(DateTime64(6, 'UTC')))",
                ColumnKind::Timestamp {
                    digits: 6,
                    zone: true,
                },
            ),
            (D::ClickHouse, "Nullable(UInt256)", unsigned(256)),
            (D::ClickHouse, "Array(UInt8)", ColumnKind::Other),
            (D::Sqlite, "INTEGER", signed(64)),
            (D::Sqlite, "", ColumnKind::Other),
            (D::Sqlite, "VARCHAR(20)", TEXT),
        ] {
            assert_eq!(
                column_kind(driver, database_type),
                expected,
                "{database_type}"
            );
        }
    }
}
