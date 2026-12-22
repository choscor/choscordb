use tokio_postgres::types::{Kind, Type};

const NUMERIC_OFFSET: i32 = 4;

pub(crate) fn result_format(kind: &Type) -> i16 {
    i16::from(choscordb_postgres_values::supports_binary_oid(kind.oid()))
}

pub(crate) fn type_name(kind: &Type, typmod: i32) -> String {
    if let Kind::Array(element) = kind.kind()
        && kind.name().starts_with('_')
    {
        return format!("{}[]", type_name(element, typmod));
    }
    let length = |name: &str| match typmod - NUMERIC_OFFSET {
        length if length > 0 => format!("{name}({length})"),
        _ => name.to_owned(),
    };
    let fraction = |name: &str, zone: &str| match typmod {
        0..=6 => format!("{name}({typmod}) {zone}"),
        _ => format!("{name} {zone}"),
    };
    let bits = |name: &str| match typmod {
        1.. => format!("{name}({typmod})"),
        _ => name.to_owned(),
    };
    match *kind {
        Type::BOOL => "boolean".into(),
        Type::INT2 => "smallint".into(),
        Type::INT4 => "integer".into(),
        Type::INT8 => "bigint".into(),
        Type::FLOAT4 => "real".into(),
        Type::FLOAT8 => "double precision".into(),
        Type::CHAR => "\"char\"".into(),
        Type::BPCHAR => length("character"),
        Type::VARCHAR => length("character varying"),
        Type::BIT => bits("bit"),
        Type::VARBIT => bits("bit varying"),
        Type::TIME => fraction("time", "without time zone"),
        Type::TIMETZ => fraction("time", "with time zone"),
        Type::TIMESTAMP => fraction("timestamp", "without time zone"),
        Type::TIMESTAMPTZ => fraction("timestamp", "with time zone"),
        Type::NUMERIC if typmod >= NUMERIC_OFFSET => {
            let packed = typmod - NUMERIC_OFFSET;
            let scale = ((packed & 0x7ff) ^ 1024) - 1024;
            format!("numeric({},{scale})", (packed >> 16) & 0xffff)
        }
        _ => kind.name().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_type_has_the_name_that_the_table_view_shows() {
        for (kind, typmod, expected) in [
            (Type::INT4, -1, "integer"),
            (Type::VARCHAR, 44, "character varying(40)"),
            (Type::VARCHAR, -1, "character varying"),
            (Type::BPCHAR, 5, "character(1)"),
            (Type::NUMERIC, (40 << 16 | 10) + 4, "numeric(40,10)"),
            (Type::NUMERIC, (2 << 16 | 0x7fd) + 4, "numeric(2,-3)"),
            (Type::NUMERIC, -1, "numeric"),
            (Type::TIMESTAMPTZ, 3, "timestamp(3) with time zone"),
            (Type::TIME, -1, "time without time zone"),
            (Type::BIT, 5, "bit(5)"),
            (Type::INT4_ARRAY, -1, "integer[]"),
            (Type::VARCHAR_ARRAY, 24, "character varying(20)[]"),
            (Type::INT2_VECTOR, -1, "int2vector"),
            (Type::JSONB, -1, "jsonb"),
        ] {
            assert_eq!(type_name(&kind, typmod), expected);
        }
    }
}
