use arbitrary::{Result, Unstructured};
use choscordb_driver_api::{Column, Value};

pub(crate) fn structured(
    data: &[u8],
    run: impl FnOnce(&mut Unstructured<'_>) -> Result<()>,
) -> std::io::Result<()> {
    run(&mut Unstructured::new(data)).unwrap_or_default();
    Ok(())
}

pub(crate) fn pick<T: Copy>(input: &mut Unstructured<'_>, choices: &[T]) -> Result<T> {
    input.choose(choices).copied()
}

pub(crate) fn rest(input: &mut Unstructured<'_>) -> String {
    let bytes = input.bytes(input.len()).unwrap_or_default();
    String::from_utf8_lossy(bytes).into_owned()
}

pub(crate) fn boundary(text: &str, position: usize) -> usize {
    (0..=position.min(text.len()))
        .rev()
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or(0)
}

pub(crate) fn range(input: &mut Unstructured<'_>, text: &str) -> Result<std::ops::Range<usize>> {
    let first = boundary(text, usize::from(input.arbitrary::<u16>()?));
    let second = boundary(text, usize::from(input.arbitrary::<u16>()?));
    Ok(first.min(second)..first.max(second))
}

const TYPES: &[&str] = &[
    "text",
    "json",
    "jsonb",
    "numeric(20,4)",
    "DATE",
    "TIME",
    "TIMESTAMP",
    "bytea",
    "geometry",
    "BIT(1)",
    "",
];

pub(crate) fn database_type(input: &mut Unstructured<'_>) -> Result<String> {
    if input.ratio(7, 8)? {
        pick(input, TYPES).map(str::to_owned)
    } else {
        input.arbitrary()
    }
}

pub(crate) fn column(input: &mut Unstructured<'_>) -> Result<Column> {
    Ok(Column {
        name: input.arbitrary()?,
        database_type: database_type(input)?,
        precision: input.arbitrary()?,
        scale: input.arbitrary()?,
        timezone: input.arbitrary()?,
        nullable: input.arbitrary()?,
    })
}

pub(crate) fn value(input: &mut Unstructured<'_>) -> Result<Value> {
    Ok(match input.int_in_range(0..=14)? {
        0 => Value::Null,
        1 => Value::Bool(input.arbitrary()?),
        2 => Value::Integer(input.arbitrary()?),
        3 => Value::Real(input.arbitrary()?),
        4 => Value::Decimal(input.arbitrary()?),
        5 => Value::Date(input.arbitrary()?),
        6 => Value::Time(input.arbitrary()?),
        7 => Value::Timestamp(input.arbitrary()?),
        8 => Value::Uuid(input.arbitrary()?),
        9 => Value::Json(input.arbitrary()?),
        10 => Value::Binary(input.arbitrary()?),
        11 => Value::FallbackText {
            text: input.arbitrary()?,
            database_type: database_type(input)?,
        },
        12 => Value::Unavailable {
            database_type: database_type(input)?,
            reason: input.arbitrary()?,
        },
        _ => Value::Text(input.arbitrary()?),
    })
}
