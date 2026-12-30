use crate::{ExportSink, ExportSource, Limits, format::*};
use choscordb_driver_api::*;
fn invalid() -> DriverError {
    DriverError::new(
        ErrorKind::InvalidInput,
        "Invalid deferred export value or chunk",
    )
}
struct Counter<'a> {
    bytes: u64,
    reported: u64,
    base: crate::Progress,
    sender: Option<&'a tokio::sync::mpsc::Sender<crate::Progress>>,
}
async fn write(sink: &mut dyn ExportSink, bytes: &str, count: &mut Counter<'_>) -> Result<()> {
    sink.write(bytes.as_bytes()).await?;
    count.bytes = count
        .bytes
        .checked_add(bytes.len() as u64)
        .ok_or_else(invalid)?;
    if count.bytes.saturating_sub(count.reported) >= 64 * 1024 {
        count.reported = count.bytes;
        if let Some(sender) = count.sender {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "progress is lossy; a full or closed channel skips one update"
            )]
            let _ = sender.try_send(crate::Progress {
                rows: count.base.rows,
                bytes: count
                    .base
                    .bytes
                    .checked_add(count.bytes)
                    .ok_or_else(invalid)?,
            });
        }
    }
    Ok(())
}
#[derive(Clone, Copy)]
pub(crate) struct Config<'a> {
    pub limits: Limits,
    pub progress: crate::Progress,
    pub sender: Option<&'a tokio::sync::mpsc::Sender<crate::Progress>>,
    pub cancel: &'a crate::Cancellation,
}
pub(crate) async fn row(
    source: &mut dyn ExportSource,
    sink: &mut dyn ExportSink,
    format: &ExportFormat,
    columns: &[Column],
    values: &Row,
    first: bool,
    config: Config<'_>,
) -> Result<u64> {
    let limits = config.limits;
    if values.len() != columns.len() {
        return Err(invalid());
    }
    let mut count = Counter {
        bytes: 0,
        reported: 0,
        base: config.progress,
        sender: config.sender,
    };
    let prefix = match format {
        ExportFormat::Csv(_) => String::new(),
        ExportFormat::Json => if first { "[" } else { ",[" }.into(),
        ExportFormat::JsonLines => "{\"row\":[".into(),
        ExportFormat::Xlsx => crate::xlsx::ROW_START.into(),
        ExportFormat::SqlInsert { table, dialect } => format!(
            "INSERT INTO {} ({}) VALUES (",
            table
                .iter()
                .map(|v| sql_identifier(v, *dialect))
                .collect::<Result<Vec<_>>>()?
                .join("."),
            columns
                .iter()
                .map(|v| sql_identifier(&v.name, *dialect))
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        ),
    };
    write(sink, &prefix, &mut count).await?;
    for (index, value) in values.iter().enumerate() {
        if index != 0 {
            write(
                sink,
                &match format {
                    ExportFormat::SqlInsert { .. } => ", ".to_string(),
                    ExportFormat::Csv(options) => options.delimiter.to_string(),
                    ExportFormat::Json | ExportFormat::JsonLines => ",".to_string(),
                    ExportFormat::Xlsx => String::new(),
                },
                &mut count,
            )
            .await?;
        }
        if let Value::Unavailable {
            database_type,
            reason,
        } = value
        {
            return Err(unavailable(database_type, reason));
        }
        if matches!(format, ExportFormat::SqlInsert { .. })
            && matches!(
                value,
                Value::FallbackText { .. } | Value::DeferredFallback { .. }
            )
        {
            return Err(unsafe_fallback());
        }
        if let Value::Deferred {
            handle,
            byte_length,
            ..
        }
        | Value::DeferredFallback {
            handle,
            byte_length,
            ..
        } = value
        {
            let fallback_type = match value {
                Value::DeferredFallback { database_type, .. } => Some(database_type.as_str()),
                _ => None,
            };
            if let Some(database_type) = fallback_type
                && matches!(format, ExportFormat::Json | ExportFormat::JsonLines)
            {
                crate::budget::deferred_fallback_type(database_type, limits)?;
            }
            deferred(
                source,
                sink,
                format,
                DeferredValue {
                    handle: *handle,
                    total: *byte_length,
                    fallback_type,
                },
                config,
                &mut count,
            )
            .await?;
        } else {
            if value.estimated_bytes() > limits.value_bytes {
                return Err(DriverError::new(
                    ErrorKind::ResourceLimit,
                    "Value exceeds export limit",
                ));
            }
            crate::budget::row(format, columns, std::slice::from_ref(value), limits)?;
            let encoded = match format {
                ExportFormat::Csv(options) => options.value(value)?,
                ExportFormat::Json | ExportFormat::JsonLines => json(value)?,
                ExportFormat::SqlInsert { dialect, .. } => sql_literal(value, *dialect)?,
                ExportFormat::Xlsx => crate::xlsx::cell(value)?,
            };
            write(sink, &encoded, &mut count).await?;
        }
    }
    write(
        sink,
        match format {
            ExportFormat::Csv(options) => options.line_break.as_str(),
            ExportFormat::Json => "]",
            ExportFormat::JsonLines => "]}\n",
            ExportFormat::SqlInsert { .. } => ");\n",
            ExportFormat::Xlsx => crate::xlsx::ROW_END,
        },
        &mut count,
    )
    .await?;
    Ok(count.bytes)
}
struct DeferredValue<'a> {
    handle: Handle,
    total: u64,
    fallback_type: Option<&'a str>,
}
fn sql_text(dialect: SqlDialect, text: &str) -> String {
    match dialect {
        SqlDialect::Sqlite | SqlDialect::Oracle | SqlDialect::SqlServer | SqlDialect::Duckdb => {
            text.replace('\'', "''")
        }
        SqlDialect::Mysql => lowercase_hex(text.as_bytes()),
        SqlDialect::Postgres | SqlDialect::ClickHouse => {
            text.replace('\\', "\\\\").replace('\'', "''")
        }
    }
}

async fn deferred(
    source: &mut dyn ExportSource,
    sink: &mut dyn ExportSink,
    format: &ExportFormat,
    value: DeferredValue<'_>,
    config: Config<'_>,
    count: &mut Counter<'_>,
) -> Result<()> {
    let DeferredValue {
        handle,
        total,
        fallback_type,
    } = value;
    let Config { limits, cancel, .. } = config;
    let max = MAX_VALUE_CHUNK_BYTES
        .min(limits.value_bytes)
        .min(limits.page_bytes)
        .min(limits.encoded_row_bytes.saturating_sub(256) / 32);
    if max == 0 {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "No deferred chunk capacity",
        ));
    }
    let xlsx = matches!(format, ExportFormat::Xlsx);
    if xlsx && total > crate::xlsx::XLSX_MAX_CELL_CHARS * 4 {
        return Err(crate::xlsx::cell_too_long());
    }
    let mut cell_chars = 0u64;
    let mut offset = 0;
    let mut kind = None;
    let mut carry = Vec::with_capacity(4);
    loop {
        if cancel.is_cancelled() {
            return Err(DriverError::new(ErrorKind::Cancelled, "Export cancelled"));
        }
        let chunk = source.read_value_chunk(handle, offset, max).await?;
        if chunk.offset != offset
            || chunk.total_bytes != total
            || chunk.bytes.len() > max
            || chunk.bytes.len() as u64 > total.saturating_sub(offset)
            || (chunk.bytes.is_empty() && offset != total)
            || kind.is_some_and(|k| k != chunk.kind)
        {
            return Err(invalid());
        }
        if fallback_type.is_some() && chunk.kind != DeferredKind::Text {
            return Err(invalid());
        }
        if kind.is_none() {
            kind = Some(chunk.kind);
            let csv_prefix;
            let prefix = if fallback_type.is_some()
                && matches!(format, ExportFormat::Json | ExportFormat::JsonLines)
            {
                "{\"fallback_text\":\""
            } else {
                match (format, chunk.kind) {
                    (ExportFormat::Xlsx, DeferredKind::Text) => crate::xlsx::TEXT_START,
                    (ExportFormat::Xlsx, DeferredKind::Binary) => {
                        csv_prefix = format!("{}\\x", crate::xlsx::TEXT_START);
                        &csv_prefix
                    }
                    (ExportFormat::Csv(options), kind) => {
                        csv_prefix = match kind {
                            DeferredKind::Binary => format!("{}\\x", options.quote),
                            DeferredKind::Text => options.quote.to_string(),
                        };
                        &csv_prefix
                    }
                    (ExportFormat::Json | ExportFormat::JsonLines, DeferredKind::Text) => "\"",
                    (ExportFormat::Json | ExportFormat::JsonLines, DeferredKind::Binary) => {
                        "{\"binary_hex\":\""
                    }
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Sqlite | SqlDialect::Mysql,
                            ..
                        },
                        DeferredKind::Binary,
                    ) => "X'",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Postgres,
                            ..
                        },
                        DeferredKind::Binary,
                    ) => "decode('",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Oracle,
                            ..
                        },
                        DeferredKind::Binary,
                    ) => "HEXTORAW('",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Duckdb | SqlDialect::ClickHouse,
                            ..
                        },
                        DeferredKind::Binary,
                    ) => "unhex('",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::SqlServer,
                            ..
                        },
                        DeferredKind::Binary,
                    ) => "0x",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::SqlServer,
                            ..
                        },
                        DeferredKind::Text,
                    ) => "N'",
                    (
                        ExportFormat::SqlInsert {
                            dialect:
                                SqlDialect::Sqlite
                                | SqlDialect::Oracle
                                | SqlDialect::Duckdb
                                | SqlDialect::ClickHouse,
                            ..
                        },
                        DeferredKind::Text,
                    ) => "'",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Postgres,
                            ..
                        },
                        DeferredKind::Text,
                    ) => "E'",
                    (
                        ExportFormat::SqlInsert {
                            dialect: SqlDialect::Mysql,
                            ..
                        },
                        DeferredKind::Text,
                    ) => "CONVERT(X'",
                }
            };
            write(sink, prefix, count).await?;
        }
        offset += chunk.bytes.len() as u64;
        if chunk.kind == DeferredKind::Binary {
            cell_chars += 2 * chunk.bytes.len() as u64 + if cell_chars == 0 { 2 } else { 0 };
            if xlsx && cell_chars > crate::xlsx::XLSX_MAX_CELL_CHARS {
                return Err(crate::xlsx::cell_too_long());
            }
            write(sink, &lowercase_hex(&chunk.bytes), count).await?;
        } else {
            let mut bytes = Vec::with_capacity(carry.len() + chunk.bytes.len());
            bytes.extend_from_slice(&carry);
            bytes.extend_from_slice(&chunk.bytes);
            carry.clear();
            let valid = match std::str::from_utf8(&bytes) {
                Ok(s) => s,
                Err(e) if e.error_len().is_none() && offset < total => {
                    carry.extend_from_slice(&bytes[e.valid_up_to()..]);
                    std::str::from_utf8(&bytes[..e.valid_up_to()]).map_err(|_| invalid())?
                }
                Err(_) => return Err(invalid()),
            };
            let end = if xlsx && offset < total {
                crate::xlsx::unfinished_marker(valid)
            } else {
                valid.len()
            };
            if end < valid.len() {
                let mut rest = valid.as_bytes()[end..].to_vec();
                rest.extend_from_slice(&carry);
                carry = rest;
            }
            cell_chars += valid[..end].encode_utf16().count() as u64;
            if xlsx && cell_chars > crate::xlsx::XLSX_MAX_CELL_CHARS {
                return Err(crate::xlsx::cell_too_long());
            }
            let encoded = match format {
                ExportFormat::Xlsx => crate::xlsx::escape_prefix(valid, end),
                ExportFormat::Csv(options) => options.escape(valid),
                ExportFormat::Json | ExportFormat::JsonLines => {
                    let s = serde_json::to_string(valid).map_err(|_| invalid())?;
                    s[1..s.len() - 1].to_owned()
                }
                ExportFormat::SqlInsert { dialect, .. } => {
                    if valid.contains('\0') && !matches!(dialect, SqlDialect::Mysql) {
                        return Err(invalid());
                    }
                    sql_text(*dialect, valid)
                }
            };
            write(sink, &encoded, count).await?;
        }
        if offset == total {
            break;
        }
    }
    if let Some(database_type) = fallback_type
        && matches!(format, ExportFormat::Json | ExportFormat::JsonLines)
    {
        write(
            sink,
            &format!(
                "\",\"database_type\":{}}}",
                serde_json::to_string(database_type).map_err(|_| invalid())?
            ),
            count,
        )
        .await?;
        return Ok(());
    }
    let csv_suffix;
    let suffix = match (format, kind.ok_or_else(invalid)?) {
        (ExportFormat::Csv(options), _) => {
            csv_suffix = options.quote.to_string();
            &csv_suffix
        }
        (ExportFormat::Json | ExportFormat::JsonLines, DeferredKind::Text) => "\"",
        (ExportFormat::Json | ExportFormat::JsonLines, DeferredKind::Binary) => "\"}",
        (
            ExportFormat::SqlInsert {
                dialect: SqlDialect::Postgres,
                ..
            },
            DeferredKind::Binary,
        ) => "', 'hex')",
        (
            ExportFormat::SqlInsert {
                dialect: SqlDialect::Oracle | SqlDialect::Duckdb | SqlDialect::ClickHouse,
                ..
            },
            DeferredKind::Binary,
        ) => "')",
        (
            ExportFormat::SqlInsert {
                dialect: SqlDialect::Mysql,
                ..
            },
            DeferredKind::Text,
        ) => "' USING utf8mb4)",
        (
            ExportFormat::SqlInsert {
                dialect: SqlDialect::SqlServer,
                ..
            },
            DeferredKind::Binary,
        ) => "",
        (ExportFormat::SqlInsert { .. }, _) => "'",
        (ExportFormat::Xlsx, _) => crate::xlsx::TEXT_END,
    };
    write(sink, suffix, count).await
}
