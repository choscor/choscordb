use choscordb_driver_api::real_text;

#[test]
fn a_real_has_one_short_text_that_reads_back_as_the_same_value() {
    for (value, text) in [
        (0.0, "0"),
        (-0.0, "0"),
        (0.1, "0.1"),
        (-2.5, "-2.5"),
        (42.0, "42"),
        (0.1 + 0.2, "0.30000000000000004"),
        (0.0001, "0.0001"),
        (1e-5, "1e-05"),
        (12_345_678_901_234_568.0, "12345678901234568"),
        (1e17, "1e+17"),
        (-1.25e300, "-1.25e+300"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
    ] {
        assert_eq!(real_text(value), text);
        assert_eq!(text.parse::<f64>().unwrap(), value);
    }
    assert_eq!(real_text(f64::NAN), "nan");
}

#[test]
fn each_finite_real_survives_its_text() {
    let mut bits = 0x9e37_79b9_7f4a_7c15_u64;
    let edges = [f64::MIN_POSITIVE, f64::MAX, f64::MIN, f64::EPSILON, 5e-324];
    let samples = (0..20_000).map(|_| {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        f64::from_bits(bits)
    });
    for value in edges
        .into_iter()
        .chain(samples)
        .filter(|value| value.is_finite())
    {
        assert_eq!(real_text(value).parse::<f64>().unwrap(), value);
    }
}
