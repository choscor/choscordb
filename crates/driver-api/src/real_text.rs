use std::ops::Range;

const PLAIN_EXPONENTS: Range<i32> = -4..17;

pub fn single_as_double(value: f32) -> f64 {
    value.to_string().parse().unwrap_or_else(|_| value.into())
}

pub fn real_text(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    if value.is_infinite() {
        return value.to_string();
    }
    let scientific = format!("{value:e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    match exponent.parse::<i32>() {
        Ok(exponent) if !PLAIN_EXPONENTS.contains(&exponent) => {
            format!("{mantissa}e{exponent:+03}")
        }
        _ => value.to_string(),
    }
}
