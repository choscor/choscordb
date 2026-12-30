use super::column_kind::{ColumnKind, DecimalSize};
use choscordb_driver_api::{GridEditDriver, Value, push_civil_date, real_text};

pub(crate) type Stored = std::result::Result<Value, String>;

const MAX_ORACLE_DIGITS: usize = 38;
const MAX_EXPONENT: i32 = 1_000;
const MINUTES_PER_DAY: i64 = 24 * 60;

fn no_place(what: &str) -> String {
    format!("The new column cannot store {what}.")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PlainDecimal {
    negative: bool,
    whole: String,
    fraction: String,
}

impl PlainDecimal {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (negative, unsigned) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let (digits, exponent) = match unsigned.split_once(['e', 'E']) {
            Some((digits, exponent)) => (digits, exponent.parse::<i32>().ok()?),
            None => (unsigned, 0),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let numeric = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.len() + fraction.len() == 0
            || !numeric(whole)
            || !numeric(fraction)
            || exponent.abs() > MAX_EXPONENT
        {
            return None;
        }
        let (whole, fraction) = shifted(whole, fraction, exponent);
        Some(Self {
            negative: negative && (!whole.is_empty() || !fraction.is_empty()),
            whole,
            fraction,
        })
    }

    fn text(&self) -> String {
        let mut text = String::new();
        if self.negative {
            text.push('-');
        }
        text.push_str(if self.whole.is_empty() {
            "0"
        } else {
            &self.whole
        });
        if !self.fraction.is_empty() {
            text.push('.');
            text.push_str(&self.fraction);
        }
        text
    }

    fn fits(&self, size: DecimalSize) -> bool {
        self.fraction.len() <= size.scale as usize
            && self.whole.len() <= size.precision.saturating_sub(size.scale) as usize
    }

    fn significant_digits(&self) -> usize {
        let digits = format!("{}{}", self.whole, self.fraction);
        digits.trim_start_matches('0').trim_end_matches('0').len()
    }
}

fn shifted(whole: &str, fraction: &str, exponent: i32) -> (String, String) {
    let zeros = "0".repeat(exponent.unsigned_abs() as usize);
    let (whole, fraction) = if exponent >= 0 {
        let padded = format!("{fraction}{zeros}");
        let (moved, rest) = padded.split_at(zeros.len());
        (format!("{whole}{moved}"), rest.to_owned())
    } else {
        let padded = format!("{zeros}{whole}");
        let (rest, moved) = padded.split_at(padded.len() - zeros.len());
        (rest.to_owned(), format!("{moved}{fraction}"))
    };
    (
        whole.trim_start_matches('0').to_owned(),
        fraction.trim_end_matches('0').to_owned(),
    )
}

fn plain_text(value: &Value) -> Option<String> {
    Some(match value {
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => real_text(*value),
        Value::Decimal(text)
        | Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text)
        | Value::FallbackText { text, .. } => text.clone(),
        _ => return None,
    })
}

fn readable(value: &Value) -> std::result::Result<String, String> {
    if let Value::Unavailable { reason, .. } = value {
        return Err(format!("{reason}."));
    }
    plain_text(value).ok_or_else(|| no_place("binary data that is not text"))
}

fn boolean(value: &Value) -> Stored {
    let text = readable(value)?;
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" => Ok(Value::Bool(true)),
        "false" | "0" => Ok(Value::Bool(false)),
        _ => Err(no_place(&format!("the value {text} as true or false"))),
    }
}

fn number(value: &Value) -> std::result::Result<PlainDecimal, String> {
    if let Value::Bool(value) = value {
        return PlainDecimal::parse(if *value { "1" } else { "0" })
            .ok_or_else(|| no_place("a boolean value"));
    }
    let text = readable(value)?;
    PlainDecimal::parse(&text).ok_or_else(|| no_place(&format!("the value {text} as a number")))
}

fn powers_fit(number: &PlainDecimal, bits: u32, signed: bool) -> bool {
    if !number.fraction.is_empty() || (number.negative && !signed) {
        return false;
    }
    let size = if signed { bits.saturating_sub(1) } else { bits };
    if size >= 128 {
        return true;
    }
    let limit = 1_u128 << size;
    let magnitude = if number.whole.is_empty() {
        Some(0)
    } else {
        number.whole.parse::<u128>().ok()
    };
    magnitude.is_some_and(|value| value < limit || (number.negative && value == limit))
}

fn integer(value: &Value, bits: u32, signed: bool) -> Stored {
    let number = number(value)?;
    let text = number.text();
    if !powers_fit(&number, bits, signed) {
        return Err(no_place(&format!("the number {text}")));
    }
    Ok(text
        .parse()
        .map_or_else(|_| Value::Decimal(text), Value::Integer))
}

fn decimal(value: &Value, size: Option<DecimalSize>, driver: GridEditDriver) -> Stored {
    if let (None, GridEditDriver::Postgres, Some(text)) = (size, driver, plain_text(value))
        && matches!(text.as_str(), "NaN" | "Infinity" | "-Infinity")
    {
        return Ok(Value::Decimal(text));
    }
    let number = number(value)?;
    let fits = match size {
        Some(size) => number.fits(size),
        None => {
            driver != GridEditDriver::Oracle || number.significant_digits() <= MAX_ORACLE_DIGITS
        }
    };
    if !fits {
        return Err(no_place(&format!(
            "the number {} without a change",
            number.text()
        )));
    }
    Ok(Value::Decimal(number.text()))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the comparison finds each value that loses precision"
)]
fn single_text(value: f64) -> String {
    real_text(choscordb_driver_api::single_as_double(value as f32))
}

fn real(value: &Value, double: bool) -> Stored {
    let real = match value {
        Value::Real(value) => *value,
        value => {
            let text = readable(value)?;
            let parsed = text
                .trim()
                .parse::<f64>()
                .map_err(|_| no_place(&format!("the value {text} as a number")))?;
            if PlainDecimal::parse(&real_text(parsed)) != PlainDecimal::parse(&text) {
                return Err(no_place(&format!("the number {text} without a change")));
            }
            parsed
        }
    };
    if !double && single_text(real) != real_text(real) {
        return Err(no_place(&format!(
            "the number {} without a change",
            real_text(real)
        )));
    }
    Ok(Value::Real(real))
}

fn text(value: &Value, characters: Option<u32>) -> Stored {
    let text = match value {
        Value::Binary(bytes) => String::from_utf8(bytes.clone())
            .map_err(|_| no_place("binary data that is not text"))?,
        value => readable(value)?,
    };
    if characters.is_some_and(|limit| text.chars().count() > limit as usize) {
        return Err(no_place(&format!(
            "a text of {} characters",
            text.chars().count()
        )));
    }
    Ok(Value::Text(text))
}

fn binary(value: &Value, bytes: Option<u32>) -> Stored {
    let stored = match value {
        Value::Binary(bytes) => bytes.clone(),
        Value::Text(text) => text.clone().into_bytes(),
        value => {
            return Err(match readable(value) {
                Ok(text) => no_place(&format!("the value {text} as binary data")),
                Err(reason) => reason,
            });
        }
    };
    if bytes.is_some_and(|limit| stored.len() > limit as usize) {
        return Err(no_place(&format!("{} bytes", stored.len())));
    }
    Ok(Value::Binary(stored))
}

fn digits(text: &str, length: usize) -> Option<i64> {
    (text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

#[derive(Clone, Copy)]
struct CivilDate {
    year: i64,
    month: i64,
    day: i64,
}

impl CivilDate {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let date = Self {
            year: digits(parts.next()?, 4)?,
            month: digits(parts.next()?, 2)?,
            day: digits(parts.next()?, 2)?,
        };
        let known = parts.next().is_none()
            && date.year > 0
            && (1..=12).contains(&date.month)
            && (1..=date.month_days()).contains(&date.day);
        known.then_some(date)
    }

    fn month_days(self) -> i64 {
        let leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        match self.month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    fn days_since_1970(self) -> i64 {
        let year = self.year - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let month = (self.month + 9) % 12;
        let of_year = (153 * month + 2) / 5 + self.day - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }
}

struct ClockTime {
    hour: i64,
    minute: i64,
    second: i64,
    fraction: String,
}

impl ClockTime {
    fn parse(text: &str) -> Option<Self> {
        let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
        let mut parts = clock.split(':');
        let time = Self {
            hour: digits(parts.next()?, 2)?,
            minute: digits(parts.next()?, 2)?,
            second: parts.next().map_or(Some(0), |second| digits(second, 2))?,
            fraction: fraction.trim_end_matches('0').to_owned(),
        };
        let known = parts.next().is_none()
            && time.hour < 24
            && time.minute < 60
            && time.second < 60
            && fraction.bytes().all(|byte| byte.is_ascii_digit());
        known.then_some(time)
    }

    fn text(&self) -> String {
        let fraction = if self.fraction.is_empty() {
            String::new()
        } else {
            format!(".{}", self.fraction)
        };
        format!(
            "{:02}:{:02}:{:02}{fraction}",
            self.hour, self.minute, self.second
        )
    }
}

fn offset_minutes(text: &str) -> Option<i64> {
    if text.eq_ignore_ascii_case("z") || text.eq_ignore_ascii_case("utc") {
        return Some(0);
    }
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+')?),
    };
    let mut parts = rest.split(':');
    let hours = digits(parts.next()?, 2)?;
    let minutes = parts.next().map_or(Some(0), |part| digits(part, 2))?;
    let seconds = parts.next().map_or(Some(0), |part| digits(part, 2))?;
    (parts.next().is_none() && seconds == 0).then_some(sign * (hours * 60 + minutes))
}

struct Moment {
    days: i64,
    time: ClockTime,
    zoned: bool,
}

impl Moment {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (date, rest) = text.split_at_checked(10)?;
        let days = CivilDate::parse(date)?.days_since_1970();
        let rest = rest.strip_prefix(['T', 't']).unwrap_or(rest).trim();
        if rest.is_empty() {
            return Some(Self {
                days,
                time: ClockTime::parse("00:00:00")?,
                zoned: false,
            });
        }
        let clock = |byte: char| byte.is_ascii_digit() || matches!(byte, ':' | '.');
        let end = rest.find(|byte| !clock(byte)).unwrap_or(rest.len());
        let (time, zone) = rest.split_at_checked(end)?;
        let time = ClockTime::parse(time)?;
        let zone = zone.trim();
        if zone.is_empty() {
            return Some(Self {
                days,
                time,
                zoned: false,
            });
        }
        let minutes = days * MINUTES_PER_DAY + time.hour * 60 + time.minute - offset_minutes(zone)?;
        let of_day = minutes.rem_euclid(MINUTES_PER_DAY);
        Some(Self {
            days: minutes.div_euclid(MINUTES_PER_DAY),
            time: ClockTime {
                hour: of_day / 60,
                minute: of_day % 60,
                ..time
            },
            zoned: true,
        })
    }

    fn date_text(&self) -> Option<String> {
        let mut text = String::new();
        let before_christ = push_civil_date(&mut text, self.days);
        (!before_christ && text.len() == 10).then_some(text)
    }
}

fn first_year(driver: GridEditDriver) -> &'static str {
    match driver {
        GridEditDriver::ClickHouse => "1900",
        GridEditDriver::Mysql => "1000",
        _ => "0001",
    }
}

fn last_year(driver: GridEditDriver, digits: u32) -> &'static str {
    match driver {
        GridEditDriver::ClickHouse if digits == 9 => "2261",
        GridEditDriver::ClickHouse => "2298",
        GridEditDriver::Duckdb if digits == 9 => "2261",
        _ => "9999",
    }
}

fn checked_date(date: String, digits: u32, driver: GridEditDriver) -> Result<String, String> {
    let first = if driver == GridEditDriver::Duckdb && digits == 9 {
        "1678"
    } else {
        first_year(driver)
    };
    let year = date.get(..4).unwrap_or_default();
    if year < first || year > last_year(driver, digits) {
        return Err(no_place(&format!("the date {date}")));
    }
    Ok(date)
}

fn checked_fraction(time: &ClockTime, digits: u32) -> Result<String, String> {
    if time.fraction.len() > digits as usize {
        return Err(no_place(&format!(
            "the time {} without a change",
            time.text()
        )));
    }
    Ok(time.text())
}

fn date(value: &Value, driver: GridEditDriver) -> Stored {
    let text = readable(value)?;
    let refused = || no_place(&format!("the value {text} as a date"));
    let moment = Moment::parse(&text).ok_or_else(refused)?;
    if moment.zoned || moment.time.text() != "00:00:00" {
        return Err(refused());
    }
    let date = moment.date_text().ok_or_else(refused)?;
    checked_date(date, 0, driver).map(Value::Date)
}

fn time(value: &Value, digits: u32) -> Stored {
    let text = readable(value)?;
    let time = ClockTime::parse(text.trim())
        .ok_or_else(|| no_place(&format!("the value {text} as a time of day")))?;
    checked_fraction(&time, digits).map(Value::Time)
}

fn timestamp(value: &Value, digits: u32, zone: bool, driver: GridEditDriver) -> Stored {
    let text = readable(value)?;
    let refused = || no_place(&format!("the value {text} as a date and time"));
    let moment = Moment::parse(&text).ok_or_else(refused)?;
    let date = checked_date(moment.date_text().ok_or_else(refused)?, digits, driver)?;
    let time = checked_fraction(&moment.time, digits)?;
    let suffix = if zone { "+00:00" } else { "" };
    Ok(Value::Timestamp(format!("{date} {time}{suffix}")))
}

fn uuid(value: &Value) -> Stored {
    let text = readable(value)?;
    let known = text.len() == 36
        && text.char_indices().all(|(index, character)| match index {
            8 | 13 | 18 | 23 => character == '-',
            _ => character.is_ascii_hexdigit(),
        });
    if known {
        Ok(Value::Uuid(text))
    } else {
        Err(no_place(&format!("the value {text} as a UUID")))
    }
}

fn exact_json_number(token: &str) -> bool {
    token.parse::<i64>().is_ok()
        || token.parse::<u64>().is_ok()
        || token.parse::<f64>().is_ok_and(|value| {
            value.is_finite()
                && PlainDecimal::parse(&real_text(value)) == PlainDecimal::parse(token)
        })
}

fn changed_json_number(json: &str) -> Option<&str> {
    let mut quoted = false;
    let mut escaped = false;
    let mut start = None;
    for (index, character) in json.char_indices().chain([(json.len(), ' ')]) {
        let part = character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+');
        if !quoted && part {
            start.get_or_insert(index);
            continue;
        }
        if let Some(token) = start.take().and_then(|start| json.get(start..index))
            && token.starts_with(|first: char| first == '-' || first.is_ascii_digit())
            && !exact_json_number(token)
        {
            return Some(token);
        }
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
    }
    None
}

fn json(value: &Value, driver: GridEditDriver) -> Stored {
    let text = readable(value)?;
    if serde_json::from_str::<serde::de::IgnoredAny>(&text).is_err() {
        return Err(no_place("a value that is not valid JSON"));
    }
    if driver == GridEditDriver::Mysql
        && let Some(number) = changed_json_number(&text)
    {
        return Err(no_place(&format!(
            "the JSON number {number} without a change"
        )));
    }
    Ok(Value::Json(text))
}

pub(crate) fn stored_value(value: &Value, kind: ColumnKind, driver: GridEditDriver) -> Stored {
    if matches!(value, Value::Null) {
        return Ok(Value::Null);
    }
    match kind {
        ColumnKind::Boolean => boolean(value),
        ColumnKind::Integer { bits, signed } => integer(value, bits, signed),
        ColumnKind::Decimal(size) => decimal(value, size, driver),
        ColumnKind::Real { double } => real(value, double),
        ColumnKind::Text { characters } => text(value, characters),
        ColumnKind::Binary { bytes } => binary(value, bytes),
        ColumnKind::Date => date(value, driver),
        ColumnKind::Time { digits } => time(value, digits),
        ColumnKind::Timestamp { digits, zone } => timestamp(value, digits, zone, driver),
        ColumnKind::Uuid => uuid(value),
        ColumnKind::Json => json(value, driver),
        ColumnKind::Other | ColumnKind::Unreadable => text(value, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GridEditDriver as D;
    use choscordb_driver_api::Value as V;

    fn decimal(precision: u32, scale: u32) -> ColumnKind {
        ColumnKind::Decimal(Some(DecimalSize { precision, scale }))
    }

    fn moment(digits: u32, zone: bool) -> ColumnKind {
        ColumnKind::Timestamp { digits, zone }
    }

    #[test]
    fn a_value_keeps_its_meaning_in_the_new_type() {
        let text = |value: &str| V::Text(value.into());
        let time = |value: &str| V::Timestamp(value.into());
        let number = |value: &str| V::Decimal(value.into());
        let byte = ColumnKind::Integer {
            bits: 8,
            signed: true,
        };
        for (value, kind, driver, expected) in [
            (
                V::Integer(1),
                ColumnKind::Boolean,
                D::Postgres,
                V::Bool(true),
            ),
            (V::Bool(false), byte, D::Oracle, V::Integer(0)),
            (V::Integer(-128), byte, D::Mysql, V::Integer(-128)),
            (number("1E+3"), decimal(4, 0), D::Mysql, number("1000")),
            (number("1.1000"), decimal(3, 2), D::Mysql, number("1.1")),
            (
                number("-0.0012e2"),
                decimal(3, 2),
                D::Mysql,
                number("-0.12"),
            ),
            (V::Real(1.1), decimal(10, 2), D::Postgres, number("1.1")),
            (
                number("NaN"),
                ColumnKind::Decimal(None),
                D::Postgres,
                number("NaN"),
            ),
            (
                V::Integer(5),
                ColumnKind::Real { double: true },
                D::Mysql,
                V::Real(5.0),
            ),
            (
                text("2024-02-29T23:30:00.500Z"),
                moment(6, true),
                D::Postgres,
                time("2024-02-29 23:30:00.5+00:00"),
            ),
            (
                time("2024-03-01 01:30:00 +05:30"),
                moment(6, false),
                D::Mysql,
                time("2024-02-29 20:00:00"),
            ),
            (
                time("2024-01-01 00:00:00.123000000"),
                moment(3, false),
                D::ClickHouse,
                time("2024-01-01 00:00:00.123"),
            ),
            (
                time("2024-02-29 00:00:00"),
                ColumnKind::Date,
                D::Postgres,
                V::Date("2024-02-29".into()),
            ),
            (
                V::Binary(b"abc".to_vec()),
                ColumnKind::Text {
                    characters: Some(3),
                },
                D::Postgres,
                text("abc"),
            ),
        ] {
            let stored = stored_value(&value, kind, driver).unwrap();
            assert!(stored == expected, "{kind:?}: {:?}", plain_text(&stored));
        }
    }

    #[test]
    fn a_value_that_would_change_is_an_error() {
        let number = |value: &str| V::Decimal(value.into());
        let time = |value: &str| V::Timestamp(value.into());
        for (value, kind, driver) in [
            (V::Integer(2), ColumnKind::Boolean, D::Postgres),
            (
                V::Integer(128),
                ColumnKind::Integer {
                    bits: 8,
                    signed: true,
                },
                D::Mysql,
            ),
            (
                V::Integer(-1),
                ColumnKind::Integer {
                    bits: 64,
                    signed: false,
                },
                D::Mysql,
            ),
            (number("1.005"), decimal(10, 2), D::Mysql),
            (number("100"), decimal(4, 2), D::Mysql),
            (number("NaN"), decimal(4, 2), D::Postgres),
            (
                number("123456789012345678901234567890123456789"),
                ColumnKind::Decimal(None),
                D::Oracle,
            ),
            (
                V::Real(0.1234567891),
                ColumnKind::Real { double: false },
                D::Mysql,
            ),
            (
                V::Text("abcd".into()),
                ColumnKind::Text {
                    characters: Some(3),
                },
                D::Postgres,
            ),
            (
                V::Binary(vec![0xff]),
                ColumnKind::Text { characters: None },
                D::Postgres,
            ),
            (
                time("2024-01-01 00:00:00.1234567"),
                moment(6, false),
                D::Mysql,
            ),
            (time("infinity"), moment(6, false), D::Mysql),
            (time("0000-00-00 00:00:00"), moment(6, false), D::Postgres),
            (time("2023-02-29 00:00:00"), moment(6, false), D::Postgres),
            (time("1899-12-31 00:00:00"), moment(6, false), D::ClickHouse),
            (time("2262-05-01 00:00:00"), moment(9, false), D::ClickHouse),
            (
                V::Date("2024-01-01 (BC)".into()),
                ColumnKind::Date,
                D::Postgres,
            ),
            (
                V::Time("838:59:59".into()),
                ColumnKind::Time { digits: 6 },
                D::Postgres,
            ),
            (V::Text("nope".into()), ColumnKind::Uuid, D::Postgres),
            (V::Text("{".into()), ColumnKind::Json, D::Postgres),
            (
                V::Json(r#"{"a":12345678901234567890.5}"#.into()),
                ColumnKind::Json,
                D::Mysql,
            ),
        ] {
            let message = stored_value(&value, kind, driver).err();
            assert!(message.is_some(), "{kind:?} {:?}", plain_text(&value));
        }
    }

    #[test]
    fn json_text_can_hold_long_digits_in_a_string() {
        let json = V::Json(
            r#"{"a\"":"12345678901234567890.5","b":[1.50,-2e3,18446744073709551615]}"#.into(),
        );
        assert!(stored_value(&json, ColumnKind::Json, D::Mysql).is_ok_and(|value| value == json));
    }
}
