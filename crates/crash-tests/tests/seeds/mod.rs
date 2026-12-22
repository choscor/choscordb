pub const SEED_VARIABLE: &str = "CHOSCORDB_CRASH_SEEDS";

pub fn seeds() -> std::ops::RangeInclusive<u64> {
    let text = std::env::var(SEED_VARIABLE).unwrap_or_else(|_| "1-3".into());
    let (first, last) = text.split_once('-').unwrap_or((&text, &text));
    match (first.parse(), last.parse()) {
        (Ok(first), Ok(last)) if first <= last => first..=last,
        _ => panic!("{SEED_VARIABLE} must be a seed or a range, for example 1-3"),
    }
}
