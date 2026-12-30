use std::path::Path;

const TEXT_EXTENSIONS: [&str; 3] = ["csv", "tsv", "tab"];
const PARQUET_EXTENSIONS: [&str; 2] = ["parquet", "pq"];
const COMPRESSED_EXTENSIONS: [&str; 2] = ["gz", "zst"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFileFormat {
    Csv { compressed: bool },
    Parquet,
}

fn split(name: &str) -> Option<(&str, String)> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| (stem, extension.to_ascii_lowercase()))
}

fn parts(path: &Path) -> Option<(&str, DataFileFormat)> {
    let (stem, extension) = split(path.file_name()?.to_str()?)?;
    let extension = extension.as_str();
    if PARQUET_EXTENSIONS.contains(&extension) {
        return Some((stem, DataFileFormat::Parquet));
    }
    if TEXT_EXTENSIONS.contains(&extension) {
        return Some((stem, DataFileFormat::Csv { compressed: false }));
    }
    let (stem, inner) = COMPRESSED_EXTENSIONS
        .contains(&extension)
        .then(|| split(stem))
        .flatten()?;
    TEXT_EXTENSIONS
        .contains(&inner.as_str())
        .then_some((stem, DataFileFormat::Csv { compressed: true }))
}

pub fn data_file_format(path: &Path) -> Option<DataFileFormat> {
    parts(path).map(|(_, format)| format)
}

pub fn data_file_table(path: &Path) -> Option<&str> {
    parts(path).map(|(stem, _)| stem)
}

pub fn data_file_patterns() -> Vec<String> {
    let plain = PARQUET_EXTENSIONS.iter().chain(&TEXT_EXTENSIONS);
    plain
        .map(|extension| format!("*.{extension}"))
        .chain(TEXT_EXTENSIONS.iter().flat_map(|extension| {
            COMPRESSED_EXTENSIONS.map(|packed| format!("*.{extension}.{packed}"))
        }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_gives_the_format_and_the_table() {
        let plain = Some(DataFileFormat::Csv { compressed: false });
        let packed = Some(DataFileFormat::Csv { compressed: true });
        for (name, format, table) in [
            ("/a/sales.csv", plain, Some("sales")),
            ("/a/Sales 2026.Q1.TSV", plain, Some("Sales 2026.Q1")),
            ("sales.tab", plain, Some("sales")),
            ("sales.csv.gz", packed, Some("sales")),
            ("sales.TSV.zst", packed, Some("sales")),
            (
                "part-0.parquet",
                Some(DataFileFormat::Parquet),
                Some("part-0"),
            ),
            ("part.pq", Some(DataFileFormat::Parquet), Some("part")),
            ("sales.duckdb", None, None),
            ("sales.gz", None, None),
            ("sales.parquet.gz", None, None),
            (".csv", None, None),
            (".csv.gz", None, None),
            ("csv", None, None),
            (":memory:", None, None),
            ("", None, None),
        ] {
            assert_eq!(data_file_format(Path::new(name)), format, "{name}");
            assert_eq!(data_file_table(Path::new(name)), table, "{name}");
        }
    }

    #[test]
    fn each_pattern_names_a_supported_file() {
        for pattern in data_file_patterns() {
            let name = pattern.replace('*', "file");
            assert!(data_file_format(Path::new(&name)).is_some(), "{name}");
        }
    }
}
