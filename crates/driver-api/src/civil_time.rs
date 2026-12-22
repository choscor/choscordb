pub const MICROS_PER_DAY: i64 = 86_400_000_000;
const DAYS_FROM_0000_03_01_TO_1970: i64 = 719_468;
const DAYS_PER_ERA: i64 = 146_097;

pub fn push_civil_date(text: &mut String, days_since_1970: i64) -> bool {
    let z = days_since_1970 + DAYS_FROM_0000_03_01_TO_1970;
    let era = z.div_euclid(DAYS_PER_ERA);
    let doe = z.rem_euclid(DAYS_PER_ERA);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let before_christ = year <= 0;
    let shown = if before_christ { 1 - year } else { year };
    text.push_str(&format!("{shown:04}-{month:02}-{day:02}"));
    before_christ
}

pub fn push_clock_time(text: &mut String, seconds: i64, fraction: u32, digits: usize) {
    text.push_str(&format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    ));
    if fraction != 0 {
        let fraction = format!("{fraction:0digits$}");
        text.push('.');
        text.push_str(fraction.trim_end_matches('0'));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_proleptic_gregorian_calendar() {
        for (days, expected, before_christ) in [
            (0, "1970-01-01", false),
            (-1, "1969-12-31", false),
            (19_782, "2024-02-29", false),
            (-719_162, "0001-01-01", false),
            (-719_163, "0001-12-31", true),
            (2_932_896, "9999-12-31", false),
        ] {
            let mut text = String::new();
            assert_eq!(push_civil_date(&mut text, days), before_christ, "{days}");
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn times_drop_trailing_zeros() {
        for (seconds, fraction, digits, expected) in [
            (0, 0, 6, "00:00:00"),
            (86_399, 120_000, 6, "23:59:59.12"),
            (3_661, 5, 9, "01:01:01.000000005"),
        ] {
            let mut text = String::new();
            push_clock_time(&mut text, seconds, fraction, digits);
            assert_eq!(text, expected);
        }
    }
}
