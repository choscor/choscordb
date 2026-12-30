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
const MONEY: ColumnKind = decimal(19, 4);
const SMALL_MONEY: ColumnKind = decimal(10, 4);
const ROW_VERSION: ColumnKind = ColumnKind::Binary { bytes: Some(8) };

const fn decimal(precision: u32, scale: u32) -> ColumnKind {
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

#[derive(Clone, Copy)]
enum Rule {
    Is(ColumnKind),
    Decimal,
    Text,
    Binary,
    Time(u32),
    Timestamp(u32),
    Moment(u32),
}

type Rules = &'static [(&'static str, Rule)];

const fn whole(bits: u32, signed: bool) -> Rule {
    Rule::Is(ColumnKind::Integer { bits, signed })
}

const POSTGRES: Rules = &[
    ("smallint", whole(16, true)),
    ("integer", whole(32, true)),
    ("bigint", whole(64, true)),
    ("numeric", Rule::Decimal),
    ("real", Rule::Is(SINGLE)),
    ("double precision", Rule::Is(DOUBLE)),
    ("boolean", Rule::Is(ColumnKind::Boolean)),
    ("character varying", Rule::Text),
    ("character", Rule::Text),
    ("text", Rule::Is(TEXT)),
    ("name", Rule::Is(TEXT)),
    ("\"char\"", Rule::Is(TEXT)),
    ("xml", Rule::Is(TEXT)),
    ("bytea", Rule::Is(BINARY)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("time without time zone", Rule::Time(6)),
    ("timestamp without time zone", Rule::Timestamp(6)),
    ("timestamp with time zone", Rule::Moment(6)),
    ("uuid", Rule::Is(ColumnKind::Uuid)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("jsonb", Rule::Is(ColumnKind::Json)),
];

const MYSQL: Rules = &[
    ("decimal", Rule::Decimal),
    ("float", Rule::Is(SINGLE)),
    ("double", Rule::Is(DOUBLE)),
    ("bit", whole(64, false)),
    ("year", whole(16, true)),
    ("char", Rule::Text),
    ("varchar", Rule::Text),
    ("tinytext", Rule::Is(TEXT)),
    ("text", Rule::Is(TEXT)),
    ("mediumtext", Rule::Is(TEXT)),
    ("longtext", Rule::Is(TEXT)),
    ("binary", Rule::Binary),
    ("varbinary", Rule::Binary),
    ("tinyblob", Rule::Is(BINARY)),
    ("blob", Rule::Is(BINARY)),
    ("mediumblob", Rule::Is(BINARY)),
    ("longblob", Rule::Is(BINARY)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("time", Rule::Time(0)),
    ("datetime", Rule::Timestamp(0)),
    ("timestamp", Rule::Moment(0)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("uuid", Rule::Is(ColumnKind::Uuid)),
    ("geometry", Rule::Is(BINARY)),
    ("point", Rule::Is(BINARY)),
    ("linestring", Rule::Is(BINARY)),
    ("polygon", Rule::Is(BINARY)),
    ("multipoint", Rule::Is(BINARY)),
    ("multilinestring", Rule::Is(BINARY)),
    ("multipolygon", Rule::Is(BINARY)),
    ("geometrycollection", Rule::Is(BINARY)),
    ("geomcollection", Rule::Is(BINARY)),
];

const ORACLE: Rules = &[
    ("float", Rule::Is(ColumnKind::Decimal(None))),
    ("binary_float", Rule::Is(SINGLE)),
    ("binary_double", Rule::Is(DOUBLE)),
    ("boolean", Rule::Is(ColumnKind::Boolean)),
    ("varchar2", Rule::Text),
    ("nvarchar2", Rule::Text),
    ("char", Rule::Text),
    ("nchar", Rule::Text),
    ("clob", Rule::Is(TEXT)),
    ("nclob", Rule::Is(TEXT)),
    ("long", Rule::Is(TEXT)),
    ("xmltype", Rule::Is(TEXT)),
    ("raw", Rule::Binary),
    ("blob", Rule::Is(BINARY)),
    ("long raw", Rule::Is(BINARY)),
    ("date", Rule::Timestamp(0)),
    ("timestamp", Rule::Timestamp(6)),
    ("timestamp with time zone", Rule::Moment(6)),
    ("timestamp with local time zone", Rule::Moment(6)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("bfile", Rule::Is(ColumnKind::Unreadable)),
];

const SQL_SERVER: Rules = &[
    ("tinyint", whole(8, false)),
    ("smallint", whole(16, true)),
    ("int", whole(32, true)),
    ("bigint", whole(64, true)),
    ("bit", Rule::Is(ColumnKind::Boolean)),
    ("decimal", Rule::Decimal),
    ("numeric", Rule::Decimal),
    ("money", Rule::Is(MONEY)),
    ("smallmoney", Rule::Is(SMALL_MONEY)),
    ("real", Rule::Is(SINGLE)),
    ("float", Rule::Is(DOUBLE)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("time", Rule::Time(7)),
    ("smalldatetime", Rule::Timestamp(0)),
    ("datetime", Rule::Timestamp(3)),
    ("datetime2", Rule::Timestamp(7)),
    ("datetimeoffset", Rule::Moment(7)),
    ("char", Rule::Text),
    ("nchar", Rule::Text),
    ("varchar", Rule::Text),
    ("nvarchar", Rule::Text),
    ("text", Rule::Is(TEXT)),
    ("ntext", Rule::Is(TEXT)),
    ("xml", Rule::Is(TEXT)),
    ("binary", Rule::Binary),
    ("varbinary", Rule::Binary),
    ("image", Rule::Is(BINARY)),
    ("hierarchyid", Rule::Is(BINARY)),
    ("geometry", Rule::Is(BINARY)),
    ("geography", Rule::Is(BINARY)),
    ("rowversion", Rule::Is(ROW_VERSION)),
    ("timestamp", Rule::Is(ROW_VERSION)),
    ("uniqueidentifier", Rule::Is(ColumnKind::Uuid)),
    ("json", Rule::Is(ColumnKind::Json)),
];

const DUCKDB: Rules = &[
    ("boolean", Rule::Is(ColumnKind::Boolean)),
    ("tinyint", whole(8, true)),
    ("smallint", whole(16, true)),
    ("integer", whole(32, true)),
    ("bigint", whole(64, true)),
    ("hugeint", whole(128, true)),
    ("utinyint", whole(8, false)),
    ("usmallint", whole(16, false)),
    ("uinteger", whole(32, false)),
    ("ubigint", whole(64, false)),
    ("uhugeint", whole(128, false)),
    ("bignum", Rule::Is(ColumnKind::Decimal(None))),
    ("decimal", Rule::Decimal),
    ("float", Rule::Is(SINGLE)),
    ("double", Rule::Is(DOUBLE)),
    ("varchar", Rule::Is(TEXT)),
    ("blob", Rule::Is(BINARY)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("time", Rule::Time(6)),
    ("time_ns", Rule::Time(9)),
    ("timestamp", Rule::Timestamp(6)),
    ("timestamp_s", Rule::Timestamp(0)),
    ("timestamp_ms", Rule::Timestamp(3)),
    ("timestamp_ns", Rule::Timestamp(9)),
    ("timestamp with time zone", Rule::Moment(6)),
    ("timestamp_ns with time zone", Rule::Moment(9)),
    ("uuid", Rule::Is(ColumnKind::Uuid)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("variant", Rule::Is(ColumnKind::Unreadable)),
];

const CLICKHOUSE: Rules = &[
    ("bool", Rule::Is(ColumnKind::Boolean)),
    ("bfloat16", Rule::Is(SINGLE)),
    ("float32", Rule::Is(SINGLE)),
    ("float64", Rule::Is(DOUBLE)),
    ("decimal", Rule::Decimal),
    ("string", Rule::Is(TEXT)),
    ("enum8", Rule::Is(TEXT)),
    ("enum16", Rule::Is(TEXT)),
    ("fixedstring", Rule::Is(BINARY)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("date32", Rule::Is(ColumnKind::Date)),
    ("time", Rule::Time(0)),
    ("time64", Rule::Time(0)),
    ("datetime", Rule::Moment(0)),
    ("datetime64", Rule::Moment(3)),
    ("uuid", Rule::Is(ColumnKind::Uuid)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("aggregatefunction", Rule::Is(ColumnKind::Unreadable)),
];

const SQLITE: Rules = &[
    ("boolean", Rule::Is(ColumnKind::Boolean)),
    ("bool", Rule::Is(ColumnKind::Boolean)),
    ("date", Rule::Is(ColumnKind::Date)),
    ("time", Rule::Time(9)),
    ("datetime", Rule::Timestamp(9)),
    ("timestamp", Rule::Timestamp(9)),
    ("uuid", Rule::Is(ColumnKind::Uuid)),
    ("json", Rule::Is(ColumnKind::Json)),
    ("json text", Rule::Is(ColumnKind::Json)),
    ("decimal", Rule::Decimal),
    ("numeric", Rule::Decimal),
];

const SQLITE_PARTS: Rules = &[
    ("int", whole(64, true)),
    ("char", Rule::Is(TEXT)),
    ("clob", Rule::Is(TEXT)),
    ("text", Rule::Is(TEXT)),
    ("blob", Rule::Is(BINARY)),
    ("real", Rule::Is(DOUBLE)),
    ("floa", Rule::Is(DOUBLE)),
    ("doub", Rule::Is(DOUBLE)),
];

impl TypeName {
    fn ruled(&self, rules: Rules, applies: impl Fn(&str) -> bool) -> Option<ColumnKind> {
        let (_, rule) = rules.iter().find(|(words, _)| applies(words))?;
        Some(match *rule {
            Rule::Is(kind) => kind,
            Rule::Decimal => self.decimal(),
            Rule::Text => self.text(),
            Rule::Binary => self.binary(),
            Rule::Time(digits) => self.time(digits),
            Rule::Timestamp(digits) => self.timestamp(digits, false),
            Rule::Moment(digits) => self.timestamp(digits, true),
        })
    }

    fn named(&self, rules: Rules) -> ColumnKind {
        self.ruled(rules, |words| words == self.words)
            .unwrap_or(ColumnKind::Other)
    }
}

fn mysql(name: &TypeName) -> ColumnKind {
    let first = name.words.split(' ').next().unwrap_or_default();
    let bits = match first {
        "tinyint" => 8,
        "smallint" => 16,
        "mediumint" | "int" => 32,
        "bigint" => 64,
        "bit" if name.size() == Some(1) => return ColumnKind::Boolean,
        _ => {
            let kind = name.ruled(MYSQL, |words| words == first);
            return kind.unwrap_or(ColumnKind::Other);
        }
    };
    ColumnKind::Integer {
        bits,
        signed: !name.words.contains("unsigned"),
    }
}

fn oracle_number(name: &TypeName) -> ColumnKind {
    let whole = name.arguments.get(1).is_none_or(|scale| scale == "0");
    let bits = match name.size() {
        Some(..=4) if whole => 16,
        Some(..=9) if whole => 32,
        Some(..=18) if whole => 64,
        _ => return name.decimal(),
    };
    ColumnKind::Integer { bits, signed: true }
}

fn oracle(name: &TypeName) -> ColumnKind {
    match name.words.as_str() {
        "number" => oracle_number(name),
        "integer" => decimal(38, 0),
        _ => name.named(ORACLE),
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
    clickhouse_integer(&name.words).unwrap_or_else(|| name.named(CLICKHOUSE))
}

fn sqlite(name: &TypeName) -> ColumnKind {
    name.ruled(SQLITE, |words| words == name.words)
        .or_else(|| name.ruled(SQLITE_PARTS, |part| name.words.contains(part)))
        .unwrap_or(ColumnKind::Other)
}

pub(crate) fn column_kind(driver: GridEditDriver, database_type: &str) -> ColumnKind {
    let name = TypeName::parse(database_type);
    match driver {
        GridEditDriver::Postgres => name.named(POSTGRES),
        GridEditDriver::Mysql => mysql(&name),
        GridEditDriver::Oracle => oracle(&name),
        GridEditDriver::SqlServer => name.named(SQL_SERVER),
        GridEditDriver::Duckdb if database_type.ends_with(']') => ColumnKind::Other,
        GridEditDriver::Duckdb => name.named(DUCKDB),
        GridEditDriver::ClickHouse => clickhouse(database_type),
        GridEditDriver::Sqlite => sqlite(&name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(bits: u32) -> ColumnKind {
        ColumnKind::Integer { bits, signed: true }
    }

    fn unsigned(bits: u32) -> ColumnKind {
        ColumnKind::Integer {
            bits,
            signed: false,
        }
    }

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
