use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub driver: String,
    #[serde(default)]
    pub setup: Vec<String>,
    #[serde(default)]
    pub table_id: String,
    #[serde(default)]
    pub same: String,
    pub offered: Option<String>,
    pub inserts_only: Option<String>,
    pub store: Option<Store>,
    #[serde(default)]
    pub not_a_column_type: BTreeMap<String, String>,
    pub types: Vec<ColumnType>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    pub table_id: String,
    pub key: String,
    pub value: String,
    pub create: Option<String>,
    pub insert: String,
    pub find: Option<String>,
    pub drop: String,
    pub same: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnType {
    #[serde(rename = "type")]
    pub declared: String,
    #[serde(default)]
    pub covers: Vec<String>,
    pub header: String,
    pub table_header: Option<String>,
    pub same: Option<String>,
    pub not_editable: Option<String>,
    pub no_null_suffix: Option<String>,
    pub not_exportable: Option<String>,
    pub typed_as_text: Option<String>,
    pub values: Vec<Sample>,
}

impl ColumnType {
    pub fn null(&self) -> Option<&'static str> {
        self.no_null_suffix.is_none().then_some("NULL")
    }
}

#[derive(Deserialize)]
pub struct Sample(pub String, pub String, pub String);

const CATALOGS: [(&str, &str); 17] = [
    ("sqlite", include_str!("catalogs/sqlite.json")),
    ("postgres", include_str!("catalogs/postgres.json")),
    ("cockroachdb", include_str!("catalogs/cockroachdb.json")),
    ("yugabytedb", include_str!("catalogs/yugabytedb.json")),
    ("mysql", include_str!("catalogs/mysql.json")),
    ("mariadb", include_str!("catalogs/mariadb.json")),
    ("tidb", include_str!("catalogs/tidb.json")),
    ("sqlserver", include_str!("catalogs/sqlserver.json")),
    ("oracle", include_str!("catalogs/oracle.json")),
    ("duckdb", include_str!("catalogs/duckdb.json")),
    ("clickhouse", include_str!("catalogs/clickhouse.json")),
    ("mongodb", include_str!("catalogs/mongodb.json")),
    ("redis", include_str!("catalogs/redis.json")),
    ("cassandra", include_str!("catalogs/cassandra.json")),
    ("influxdb", include_str!("catalogs/influxdb.json")),
    ("elasticsearch", include_str!("catalogs/elasticsearch.json")),
    ("dynamodb", include_str!("catalogs/dynamodb.json")),
];

pub fn catalog(product: &str) -> Catalog {
    let (_, text) = CATALOGS
        .iter()
        .find(|(name, _)| *name == product)
        .unwrap_or_else(|| panic!("{product} has no column type catalog"));
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{product}.json: {error}"))
}

impl Catalog {
    pub fn uncovered(&self, offered: impl IntoIterator<Item = String>) -> Vec<String> {
        let covered: BTreeSet<&str> = self
            .types
            .iter()
            .flat_map(|column| {
                std::iter::once(&column.declared)
                    .chain(&column.covers)
                    .map(String::as_str)
            })
            .chain(self.not_a_column_type.keys().map(String::as_str))
            .collect();
        offered
            .into_iter()
            .filter(|name| !covered.contains(name.as_str()))
            .collect()
    }
}

#[test]
fn each_driver_has_a_column_type_catalog() {
    let covered: BTreeSet<String> = CATALOGS
        .iter()
        .map(|(product, _)| catalog(product).driver)
        .collect();
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let drivers: BTreeSet<String> = std::fs::read_dir(crates)
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter_map(|name| name.strip_prefix("driver-").map(str::to_owned))
        .filter(|name| name != "api")
        .collect();
    assert_eq!(
        covered, drivers,
        "add crates/core/tests/column_types/catalogs/<product>.json for each driver"
    );
}

#[test]
fn each_catalog_type_has_samples_and_a_reason_for_each_limit() {
    for (product, _) in CATALOGS {
        let catalog = catalog(product);
        assert!(!catalog.types.is_empty(), "{product}");
        for column in &catalog.types {
            assert!(!column.values.is_empty(), "{product} {}", column.declared);
        }
        let reasons = catalog
            .types
            .iter()
            .flat_map(|column| {
                [
                    &column.not_editable,
                    &column.no_null_suffix,
                    &column.not_exportable,
                    &column.typed_as_text,
                ]
            })
            .flatten()
            .chain(&catalog.inserts_only)
            .chain(catalog.not_a_column_type.values());
        for reason in reasons {
            assert!(reason.contains(' '), "{product}: {reason:?} is no reason");
        }
    }
}

#[test]
fn a_type_that_the_catalog_does_not_name_is_reported() {
    let offered = ["integer", "text", "a_new_type"].map(String::from);
    assert_eq!(catalog("postgres").uncovered(offered), ["a_new_type"]);
}
