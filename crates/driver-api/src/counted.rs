pub fn counted(count: usize, one: &str) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let plural = match (count, one) {
        (1, _) => "",
        (_, "match" | "index") => "es",
        _ => "s",
    };
    format!("{grouped} {one}{plural}")
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn one_thing_has_no_plural_and_large_counts_are_grouped() {
        assert_eq!(counted(0, "row"), "0 rows");
        assert_eq!(counted(1, "row"), "1 row");
        assert_eq!(counted(2, "foreign key"), "2 foreign keys");
        assert_eq!(counted(3, "match"), "3 matches");
        assert_eq!(counted(1_234_567, "row"), "1,234,567 rows");
    }
}
