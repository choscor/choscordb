use choscordb_core::{
    ClipboardFormat, CsvOptions, CsvReadOptions, ExportFormat, GridRect, ImportEncoding,
    ImportFile, ImportFileFormat, ImportRead, SqlDialect, plan_grid_paste, read_import_file,
    render_clipboard,
};
use choscordb_driver_api::{Column, Value, real_text};
use choscordb_test_inputs::{config, decimal, name, table_rows, text};
use proptest::prelude::*;
use rusqlite::types::Value as Stored;
use std::io::Write;

fn columns(width: usize) -> Vec<Column> {
    (0..width)
        .map(|index| Column {
            name: format!("c{index}"),
            database_type: "text".into(),
            precision: None,
            scale: None,
            timezone: None,
            nullable: Some(true),
        })
        .collect()
}

fn encoded(format: &ExportFormat, rows: &[Vec<Value>]) -> String {
    let columns = columns(rows[0].len());
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            choscordb_export::encode_row(format, &columns, row, index == 0).unwrap()
        })
        .collect()
}

fn imported(bytes: &[u8], format: ImportFileFormat) -> Vec<Vec<Option<String>>> {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(bytes).unwrap();
    let file = ImportFile {
        path: file.path().into(),
        format,
        encoding: ImportEncoding::Utf8,
    };
    read_import_file(&file, ImportRead::All).unwrap().rows
}

fn plain(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Integer(number) => Some(number.to_string()),
        Value::Real(number) => Some(real_text(*number)),
        Value::Text(text) => Some(text.clone()),
        Value::Binary(bytes) => Some(format!(
            "\\x{}",
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        )),
        other => panic!("the generator does not make {other:?}"),
    }
}

fn stored(value: &Value) -> Stored {
    match value {
        Value::Null => Stored::Null,
        Value::Integer(number) => Stored::Integer(*number),
        Value::Real(number) => Stored::Real(*number),
        Value::Text(text) => Stored::Text(text.clone()),
        Value::Binary(bytes) => Stored::Blob(bytes.clone()),
        other => panic!("the generator does not make {other:?}"),
    }
}

proptest! {
    #![proptest_config(config().unwrap())]

    #[test]
    fn a_csv_export_and_import_keep_each_value(
        rows in table_rows(),
        delimiter in prop::sample::select(&[',', ';', '\t', '|'][..]),
        quote in prop::sample::select(&['"', '\''][..]),
        null_text in prop::sample::select(&["", "NULL", "\\N"][..]),
        crlf in any::<bool>(),
    ) {
        let options = CsvOptions {
            delimiter,
            quote,
            line_break: if crlf {
                choscordb_export::LineBreak::Crlf
            } else {
                choscordb_export::LineBreak::Lf
            },
            null_text: null_text.into(),
            header: false,
        };
        prop_assert!(options.validate().is_ok());
        let body = encoded(&ExportFormat::Csv(options), &rows);
        let header = (0..rows[0].len())
            .map(|index| format!("c{index}"))
            .collect::<Vec<_>>()
            .join(&delimiter.to_string());
        let read = imported(
            format!("{header}\n{body}").as_bytes(),
            ImportFileFormat::Csv(CsvReadOptions {
                delimiter: delimiter as u8,
                quote: quote as u8,
                header: true,
                null_text: null_text.into(),
            }),
        );
        let expected: Vec<Vec<_>> = rows
            .iter()
            .map(|row| row.iter().map(plain).collect())
            .collect();
        prop_assert_eq!(read, expected, "{:?}", body);
    }

    #[test]
    fn exported_inserts_store_the_same_values_in_sqlite(rows in table_rows(), table in name()) {
        prop_assume!(rows.iter().flatten().all(|value| match value {
            Value::Text(text) => !text.contains('\0'),
            _ => true,
        }));
        let width = rows[0].len();
        let format = ExportFormat::SqlInsert {
            table: vec![table.clone()],
            dialect: SqlDialect::Sqlite,
        };
        let script = encoded(&format, &rows);
        let database = rusqlite::Connection::open_in_memory().unwrap();
        let names = (0..width).map(|index| format!("c{index}")).collect::<Vec<_>>().join(", ");
        database
            .execute_batch(&format!(
                "CREATE TABLE \"{}\" ({names});\n{script}",
                table.replace('"', "\"\"")
            ))
            .unwrap();
        let mut query = database
            .prepare(&format!(
                "SELECT {names} FROM \"{}\" ORDER BY rowid",
                table.replace('"', "\"\"")
            ))
            .unwrap();
        let read = query
            .query_map([], |row| (0..width).map(|index| row.get(index)).collect())
            .unwrap()
            .collect::<Result<Vec<Vec<Stored>>, _>>()
            .unwrap();
        let expected: Vec<Vec<_>> =
            rows.iter().map(|row| row.iter().map(stored).collect()).collect();
        prop_assert_eq!(read, expected, "{}", script);
    }

    #[test]
    fn copied_json_reads_back_as_the_same_text(
        rows in prop::collection::vec(prop::collection::vec(text(), 2), 1..4),
        first in name(),
        second in name(),
    ) {
        prop_assume!(first != second);
        let values: Vec<Vec<_>> = rows
            .iter()
            .map(|row| row.iter().cloned().map(Value::Text).collect())
            .collect();
        let copied = render_clipboard(&ClipboardFormat::Json, &[first, second], &values).unwrap();
        let expected: Vec<Vec<_>> =
            rows.into_iter().map(|row| row.into_iter().map(Some).collect()).collect();
        prop_assert_eq!(imported(copied.as_bytes(), ImportFileFormat::Json), expected);
    }

    #[test]
    fn a_copied_csv_block_pastes_the_same_cells(
        rows in prop::collection::vec(prop::collection::vec(text(), 2), 2..4),
    ) {
        let rows: Vec<Vec<_>> = rows
            .iter()
            .map(|row| row.iter().map(|text| text.replace('\t', " ")).collect())
            .collect();
        let values: Vec<Vec<_>> = rows
            .iter()
            .map(|row| row.iter().cloned().map(Value::Text).collect())
            .collect();
        let format = ClipboardFormat::Csv { header: false };
        let copied = render_clipboard(&format, &["a".into(), "b".into()], &values).unwrap();
        let grid = GridRect { top: 0, left: 0, rows: 1, columns: 1 };
        let pasted = plan_grid_paste(&copied, grid, 10, 10).unwrap();
        let pasted: Vec<_> = pasted.into_iter().map(|cell| cell.text).collect();
        prop_assert_eq!(pasted, rows.concat(), "{:?}", copied);
    }

    #[test]
    fn a_decimal_is_exported_without_a_change(number in decimal()) {
        prop_assert!(choscordb_export::valid_decimal(&number));
        let format = ExportFormat::SqlInsert {
            table: vec!["t".into()],
            dialect: SqlDialect::Postgres,
        };
        let script = encoded(&format, &[vec![Value::Decimal(number.clone())]]);
        prop_assert_eq!(script, format!("INSERT INTO \"t\" (\"c0\") VALUES ({number});\n"));
    }
}
