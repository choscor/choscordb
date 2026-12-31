use choscordb_driver_api::{Value, real_text};

#[derive(Clone, Debug)]
pub struct CopyCell {
    pub original: Value,
    pub resolved: Option<Value>,
    pub inserted_omitted: bool,
}

#[derive(Clone, Debug)]
pub struct CopyRequest {
    pub rows: Vec<Vec<Option<CopyCell>>>,
    pub resolutions: Vec<(Option<Value>, Value)>,
    pub byte_budget: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error("A copied value is invalid.")]
    InvalidInput,
    #[error("A loaded copy value is invalid.")]
    InvalidResolution,
    #[error("A loaded copy value has the wrong type.")]
    WrongResolutionType,
    #[error("A loaded copy value is incomplete.")]
    IncompleteResolution,
    #[error("Cannot copy unavailable {database_type} value: {reason}")]
    Unavailable {
        database_type: String,
        reason: String,
    },
    #[error(
        "Large values cannot be copied from the grid. Export the result to copy the complete value."
    )]
    Deferred,
    #[error("Copied selection exceeds the clipboard size limit.")]
    Limit,
}

fn validate_resolution(original: Option<&Value>, loaded: &Value) -> Result<(), CopyError> {
    let Some(original) = original else {
        return Err(CopyError::InvalidResolution);
    };
    let (expected_bytes, expected_type, fallback) = match original {
        Value::Deferred {
            byte_length,
            database_type,
            ..
        } => (*byte_length, database_type, false),
        Value::DeferredFallback {
            byte_length,
            database_type,
            ..
        } => (*byte_length, database_type, true),
        _ => return Err(CopyError::InvalidResolution),
    };
    let actual = match loaded {
        Value::FallbackText {
            text,
            database_type,
        } if fallback && database_type == expected_type => text.len(),
        Value::Text(text) if !fallback => text.len(),
        Value::Binary(bytes) if !fallback => bytes.len(),
        _ => return Err(CopyError::WrongResolutionType),
    };
    if actual as u64 != expected_bytes {
        return Err(CopyError::IncompleteResolution);
    }
    Ok(())
}

struct Output {
    text: String,
    units: usize,
    limit: usize,
}

impl Output {
    fn push(&mut self, value: &str) -> Result<(), CopyError> {
        self.units = self
            .units
            .checked_add(value.encode_utf16().count())
            .filter(|units| *units <= self.limit)
            .ok_or(CopyError::Limit)?;
        self.text.push_str(value);
        Ok(())
    }

    fn escaped(&mut self, value: &str) -> Result<(), CopyError> {
        let quote = value.contains(['\t', '\n', '\r', '"']);
        if !quote {
            return self.push(value);
        }
        self.push("\"")?;
        let mut parts = value.split('"').peekable();
        while let Some(part) = parts.next() {
            self.push(part)?;
            if parts.peek().is_some() {
                self.push("\"\"")?;
            }
        }
        self.push("\"")?;
        Ok(())
    }

    fn binary(&mut self, bytes: &[u8]) -> Result<(), CopyError> {
        let length = bytes
            .len()
            .checked_mul(2)
            .and_then(|length| length.checked_add(2))
            .ok_or(CopyError::Limit)?;
        self.units = self
            .units
            .checked_add(length)
            .filter(|units| *units <= self.limit)
            .ok_or(CopyError::Limit)?;
        const HEX: &[u8; 16] = b"0123456789abcdef";
        self.text.push_str("0x");
        for byte in bytes {
            self.text.push(HEX[(byte >> 4) as usize] as char);
            self.text.push(HEX[(byte & 0x0f) as usize] as char);
        }
        Ok(())
    }
}

fn copy_value(output: &mut Output, cell: &CopyCell) -> Result<(), CopyError> {
    if let Some(loaded) = cell.resolved.as_ref() {
        validate_resolution(Some(&cell.original), loaded)?;
    }
    let value = cell.resolved.as_ref().unwrap_or(&cell.original);
    match value {
        Value::Unavailable {
            database_type,
            reason,
        } => Err(CopyError::Unavailable {
            database_type: database_type.clone(),
            reason: reason.clone(),
        }),
        Value::Deferred { .. } | Value::DeferredFallback { .. } => Err(CopyError::Deferred),
        Value::Binary(bytes) => output.binary(bytes),
        Value::FallbackText { text, .. }
        | Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text) => output.escaped(text),
        Value::Null => output.escaped(if cell.inserted_omitted { "" } else { "NULL" }),
        Value::Bool(value) => output.escaped(if cell.inserted_omitted {
            ""
        } else if *value {
            "true"
        } else {
            "false"
        }),
        Value::Integer(value) => output.escaped(&if cell.inserted_omitted {
            String::new()
        } else {
            value.to_string()
        }),
        Value::Real(value) => output.escaped(&if cell.inserted_omitted {
            String::new()
        } else {
            real_text(*value)
        }),
        Value::Decimal(value) => output.escaped(if cell.inserted_omitted { "" } else { value }),
    }
}

pub fn render_copy_tsv(request: CopyRequest) -> Result<String, CopyError> {
    let Some(first) = request.rows.first() else {
        return Ok(String::new());
    };
    let width = first.len();
    if width == 0 || request.rows.iter().any(|row| row.len() != width) {
        return Err(CopyError::InvalidInput);
    }
    for (original, resolved) in &request.resolutions {
        validate_resolution(original.as_ref(), resolved)?;
    }
    let limit = request.byte_budget / 2;
    if request.rows.len() > limit / width {
        return Err(CopyError::Limit);
    }
    let mut output = Output {
        text: String::new(),
        units: 0,
        limit,
    };
    for (row_index, row) in request.rows.iter().enumerate() {
        if row_index > 0 {
            output.push("\n")?;
        }
        for (column_index, cell) in row.iter().enumerate() {
            if column_index > 0 {
                output.push("\t")?;
            }
            if let Some(cell) = cell {
                copy_value(&mut output, cell)?;
            }
        }
    }
    Ok(output.text)
}

pub fn resolve_copy_rows(request: CopyRequest) -> Result<Vec<Vec<Value>>, CopyError> {
    if request
        .rows
        .iter()
        .any(|row| row.len() != request.rows[0].len())
    {
        return Err(CopyError::InvalidInput);
    }
    for (original, resolved) in &request.resolutions {
        validate_resolution(original.as_ref(), resolved)?;
    }
    request
        .rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| {
                    let Some(cell) = cell else {
                        return Ok(Value::Null);
                    };
                    if let Some(loaded) = cell.resolved.as_ref() {
                        validate_resolution(Some(&cell.original), loaded)?;
                    }
                    match cell.resolved.unwrap_or(cell.original) {
                        Value::Unavailable {
                            database_type,
                            reason,
                        } => Err(CopyError::Unavailable {
                            database_type,
                            reason,
                        }),
                        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
                            Err(CopyError::Deferred)
                        }
                        _ if cell.inserted_omitted => Ok(Value::Null),
                        value => Ok(value),
                    }
                })
                .collect()
        })
        .collect()
}
