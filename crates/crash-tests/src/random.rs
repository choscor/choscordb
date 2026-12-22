pub const SEED_VARIABLE: &str = "CHOSCORDB_CRASH_SEEDS";

pub fn seeds() -> std::ops::RangeInclusive<u64> {
    let text = std::env::var(SEED_VARIABLE).unwrap_or_else(|_| "1-3".into());
    let (first, last) = text.split_once('-').unwrap_or((&text, &text));
    match (first.parse(), last.parse()) {
        (Ok(first), Ok(last)) if first <= last => first..=last,
        _ => panic!("{SEED_VARIABLE} must be a seed or a range, for example 1-3"),
    }
}

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn value(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.value() % limit.max(1) as u64) as usize
    }
}
