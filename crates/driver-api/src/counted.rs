pub fn counted(count: u64, one: &str) -> String {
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
        (_, "match") => "es",
        _ => "s",
    };
    format!("{grouped} {one}{plural}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_thing_is_singular_and_a_large_number_has_groups() {
        assert_eq!(counted(0, "row"), "0 rows");
        assert_eq!(counted(1, "row"), "1 row");
        assert_eq!(counted(2, "match"), "2 matches");
        assert_eq!(counted(1_234_567, "foreign key"), "1,234,567 foreign keys");
    }
}
