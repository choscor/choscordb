use crate::{BridgeEngine, code_label, ffi, pack, submit, unpack};
use choscordb_core::{
    CsvOptions, DEFAULT_TABLE_EXPORT_PATTERN, LineBreak, TableExportDestination, TableExportError,
    TableExportField, TableExportFormat, TableExportObject, TableExportRequest, plan_result_export,
    plan_table_export,
};

pub fn table_export_formats() -> Vec<ffi::TableExportFormatDto> {
    let format = |code: &str, label: &str, format: TableExportFormat| ffi::TableExportFormatDto {
        code: code.into(),
        label: label.into(),
        extension: format.extension().into(),
        csv_options: code == "csv",
        sql_options: code == "sql",
    };
    vec![
        format("csv", "CSV", TableExportFormat::Csv(CsvOptions::default())),
        format("json", "JSON", TableExportFormat::Json),
        format("jsonl", "JSON Lines", TableExportFormat::JsonLines),
        format("xlsx", "Excel", TableExportFormat::Xlsx),
        format(
            "sql",
            "SQL",
            TableExportFormat::Sql {
                structure: true,
                drop: false,
                data: true,
            },
        ),
    ]
}

pub fn result_export_formats() -> Vec<ffi::TableExportFormatDto> {
    let mut formats = table_export_formats();
    for format in &mut formats {
        if format.sql_options {
            format.label = "SQL INSERT".into();
        }
    }
    formats
}

pub fn result_export_dialects() -> Vec<ffi::CodeLabelDto> {
    choscordb_core::result_export_dialects()
        .iter()
        .map(|(code, label)| code_label(code, label))
        .collect()
}

pub fn result_export_dialect(engine: &BridgeEngine, query: u64) -> String {
    engine
        .engine
        .as_ref()
        .and_then(|engine| engine.query_driver(unpack(query)).ok())
        .and_then(choscordb_core::result_export_dialect)
        .unwrap_or_default()
        .into()
}

pub fn result_export_errors(
    destination: &str,
    format: &str,
    table: Vec<String>,
    dialect: &str,
) -> ffi::ResultExportErrorsDto {
    let errors = plan_result_export(destination, format, table, dialect)
        .err()
        .unwrap_or_default();
    let text = |value: Option<&str>| value.unwrap_or_default().to_owned();
    ffi::ResultExportErrorsDto {
        found: errors.first().is_some(),
        destination: text(errors.destination),
        format: text(errors.format),
        dialect: text(errors.dialect),
        table: text(errors.table),
    }
}

pub fn start_result_export(
    engine: &mut BridgeEngine,
    query: u64,
    destination: &str,
    format: &str,
    table: Vec<String>,
    dialect: &str,
) -> ffi::Submit {
    submit(engine, |e| {
        let format = plan_result_export(destination, format, table, dialect)
            .map_err(|errors| errors.to_string())?;
        e.start_export(unpack(query), destination.into(), format)
            .map(pack)
            .map_err(|e| e.to_string())
    })
}

pub fn table_export_line_breaks() -> Vec<ffi::CodeLabelDto> {
    vec![
        code_label("crlf", "Windows (CRLF)"),
        code_label("lf", "Unix (LF)"),
    ]
}

pub fn table_export_defaults() -> ffi::TableExportRequestDto {
    let csv = CsvOptions::default();
    ffi::TableExportRequestDto {
        format: "csv".into(),
        delimiter: csv.delimiter.to_string(),
        quote: csv.quote.to_string(),
        line_break: "crlf".into(),
        null_text: csv.null_text,
        header: csv.header,
        structure: true,
        drop: false,
        data: true,
        folder: true,
        pattern: DEFAULT_TABLE_EXPORT_PATTERN.into(),
        ..Default::default()
    }
}

fn single(value: &str, field: &str) -> Result<char, TableExportError> {
    let mut chars = value.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        _ => Err(TableExportError::new(
            TableExportField::Options,
            format!("Enter one character for the {field}."),
        )),
    }
}

pub(crate) fn export_object(object: &ffi::TableExportObjectDto) -> TableExportObject {
    TableExportObject {
        object_id: object.object_id.clone(),
        qualified_name: object.qualified_name.clone(),
        kind: object.kind.clone(),
        relation_subtype: object.relation_subtype.clone(),
    }
}

fn request(dto: &ffi::TableExportRequestDto) -> Result<TableExportRequest, TableExportError> {
    let options = |message: &str| TableExportError::new(TableExportField::Options, message);
    let format = match dto.format.as_str() {
        "csv" => TableExportFormat::Csv(CsvOptions {
            delimiter: single(&dto.delimiter, "delimiter")?,
            quote: single(&dto.quote, "quote")?,
            line_break: match dto.line_break.as_str() {
                "crlf" => LineBreak::Crlf,
                "lf" => LineBreak::Lf,
                _ => return Err(options("Choose a supported line break.")),
            },
            null_text: dto.null_text.clone(),
            header: dto.header,
        }),
        "json" => TableExportFormat::Json,
        "jsonl" => TableExportFormat::JsonLines,
        "xlsx" => TableExportFormat::Xlsx,
        "sql" => TableExportFormat::Sql {
            structure: dto.structure,
            drop: dto.drop,
            data: dto.data,
        },
        _ => return Err(options("Choose a supported format.")),
    };
    if dto.path.is_empty() {
        return Err(TableExportError::new(
            TableExportField::Destination,
            "Choose a destination.",
        ));
    }
    Ok(TableExportRequest {
        driver: dto.driver.clone(),
        objects: dto.objects.iter().map(export_object).collect(),
        format,
        destination: if dto.folder {
            TableExportDestination::Folder {
                path: dto.path.clone().into(),
                pattern: dto.pattern.clone(),
            }
        } else {
            TableExportDestination::File(dto.path.clone().into())
        },
    })
}

pub fn table_export_error(dto: &ffi::TableExportRequestDto) -> ffi::TableExportErrorDto {
    match request(dto).and_then(|request| plan_table_export(&request)) {
        Ok(_) => ffi::TableExportErrorDto {
            field: ffi::TableExportFieldDto::None,
            message: String::new(),
        },
        Err(error) => ffi::TableExportErrorDto {
            field: match error.field {
                TableExportField::Tables => ffi::TableExportFieldDto::Tables,
                TableExportField::Options => ffi::TableExportFieldDto::Options,
                TableExportField::Destination => ffi::TableExportFieldDto::Destination,
            },
            message: error.message,
        },
    }
}

pub fn export_tables(
    engine: &mut BridgeEngine,
    connection: u64,
    dto: &ffi::TableExportRequestDto,
) -> ffi::Submit {
    let targets = request(dto)
        .and_then(|request| plan_table_export(&request))
        .map_err(|error| error.message);
    submit(engine, |e| {
        e.export_tables(unpack(connection), targets?)
            .map(pack)
            .map_err(|error| error.to_string())
    })
}
