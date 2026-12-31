use aes::{Aes128, Aes256};
use cbc::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use choscordb_core::ConnectionEnvironment;
use choscordb_core::connection_import::{
    ImportApp, ImportFailure, ImportLocations, ImportPlan, ImportedConnection, import_sources,
    same_target,
};
use hmac::{Hmac, KeyInit, Mac};
use std::path::{Path, PathBuf};

const KEY: [u8; 16] = [
    0xba, 0xbb, 0x4a, 0x9f, 0x77, 0x4a, 0xb8, 0x53, 0xc9, 0x6c, 0x2d, 0x65, 0x3d, 0xfe, 0x54, 0x4a,
];

fn read_import(path: &Path) -> Result<ImportPlan, ImportFailure> {
    choscordb_core::connection_import::read_import(path, "", &ImportLocations::default())
}

fn write(folder: &Path, name: &str, contents: impl AsRef<[u8]>) {
    let file = folder.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, contents).unwrap();
}

fn encrypted(text: &str) -> Vec<u8> {
    let iv = [7_u8; 16];
    let mut body = text.as_bytes().to_vec();
    let length = body.len();
    body.resize(length + 16, 0);
    let sealed = cbc::Encryptor::<Aes128>::new(&KEY.into(), &iv.into())
        .encrypt_padded::<Pkcs7>(&mut body, length)
        .unwrap();
    [&iv[..], sealed].concat()
}

fn named<'a>(plan: &'a ImportPlan, name: &str) -> &'a ImportedConnection {
    plan.connections
        .iter()
        .find(|connection| connection.details.draft.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the plan"))
}

fn reason<'a>(plan: &'a ImportPlan, name: &str) -> &'a str {
    plan.skipped
        .iter()
        .find(|skipped| skipped.name == name)
        .map_or("", |skipped| &skipped.reason)
}

const DBEAVER: &str = r##"{
  "folders": {"Shop": {}, "Shop/Live": {}},
  "connections": {
    "postgres-1": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Orders",
      "save-password": true, "read-only": true, "folder": "Shop/Live",
      "configuration": {"host": "db.example.com", "port": "5433", "database": "orders",
        "url": "jdbc:postgresql://db.example.com:5433/orders", "configurationType": "MANUAL",
        "type": "prod", "auth-model": "native",
        "handlers": {
          "ssh_tunnel": {"type": "TUNNEL", "enabled": true, "user": "local", "properties":
            {"host": "bastion.example.com", "port": 2222, "authType": "PUBLIC_KEY", "keyPath": "/keys/id"}},
          "postgre_ssl": {"type": "CONFIG", "enabled": true, "properties":
            {"sslMode": "verify-full", "ssl.ca.cert": "/certs/ca.pem"}},
          "socks_proxy": {"type": "PROXY", "enabled": false}}}},
    "mysql-1": {"provider": "mysql", "driver": "mysql8", "name": "By URL",
      "configuration": {"url": "jdbc:mysql://127.0.0.1:3307/shop", "configurationType": "URL"}},
    "oracle-1": {"provider": "oracle", "driver": "oracle_thin", "name": "Ledger",
      "configuration": {"host": "ora", "port": "1521", "database": "XE",
        "provider-properties": {"@dbeaver-sid-service@": "SID"}}},
    "sqlite-1": {"provider": "sqlite", "driver": "sqlite_jdbc", "name": "File",
      "configuration": {"database": "/data/file.db", "url": "jdbc:sqlite:/data/file.db"}},
    "sqlite-2": {"provider": "sqlite", "driver": "sqlite_jdbc", "name": "No file", "configuration": {}},
    "sybase-1": {"provider": "sqlserver", "driver": "jtds_sybase", "name": "Old",
      "configuration": {"host": "old", "database": "x"}},
    "db2-1": {"provider": "db2", "driver": "db2_luw", "name": "Main",
      "configuration": {"host": "big", "database": "x"}}
  }
}"##;

#[test]
fn dbeaver_connections_keep_folders_tunnels_and_passwords() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), ".dbeaver/data-sources.json", DBEAVER);
    write(
        folder.path(),
        ".dbeaver/credentials-config.json",
        encrypted(
            r##"{"postgres-1": {"#connection": {"user": "ada", "password": "s3cret"},
                "network/ssh_tunnel": {"user": "jump", "password": "phrase"}}}"##,
        ),
    );
    let plan = read_import(folder.path()).unwrap();
    assert_eq!(plan.app, ImportApp::DBeaver);
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    let orders = named(&plan, "Orders");
    let draft = &orders.details.draft;
    assert_eq!((draft.host.as_str(), draft.port), ("db.example.com", 5433));
    assert_eq!(
        (draft.user.as_str(), draft.database.as_str()),
        ("ada", "orders")
    );
    assert!(draft.read_only);
    assert_eq!(orders.folder, "Shop / Live");
    assert_eq!(orders.environment, ConnectionEnvironment::Production);
    assert_eq!(
        (
            draft.ssh_host.as_str(),
            draft.ssh_port,
            draft.ssh_user.as_str()
        ),
        ("bastion.example.com", 2222, "jump")
    );
    assert_eq!(draft.ssh_authentication, "public_key");
    assert_eq!(draft.ssh_identity_file, "/keys/id");
    assert_eq!(draft.tls, "verify_full");
    assert_eq!(draft.root_certificate, "/certs/ca.pem");
    assert_eq!(orders.details.password, "s3cret");
    assert_eq!(orders.details.ssh_secret, "phrase");
    assert!(plan.has_passwords());
    assert!(!format!("{plan:?}").contains("s3cret"));

    assert_eq!(named(&plan, "By URL").details.draft.port, 3307);
    assert_eq!(named(&plan, "File").details.draft.path, "/data/file.db");
    let ledger = named(&plan, "Ledger");
    assert_eq!(ledger.details.draft.connect_by, "sid");
    assert_eq!(ledger.details.draft.user, "system");
    assert_eq!(
        ledger.details.notes,
        ["The file has no user name. ChoscorDB uses system."]
    );

    assert_eq!(
        reason(&plan, "No file"),
        "The connection has no database file."
    );
    assert_eq!(
        reason(&plan, "Old"),
        "ChoscorDB cannot open jtds_sybase connections."
    );
    assert_eq!(
        reason(&plan, "Main"),
        "ChoscorDB cannot open db2 connections."
    );
}

#[test]
fn unreadable_dbeaver_passwords_leave_a_note() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "data-sources.json", DBEAVER);
    write(folder.path(), "credentials-config.json", [1_u8; 48]);
    let plan = read_import(&folder.path().join("data-sources.json")).unwrap();
    assert!(!plan.has_passwords());
    assert_eq!(plan.notes.len(), 1);
    assert!(plan.notes[0].contains("master password"));
    assert_eq!(plan.connections.len(), 4);
}

const DATAGRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<project version="4"><component name="DataSourceManagerImpl" format="xml" multifile-model="true">
  <data-source source="LOCAL" name="R&amp;D" group="Shop/Live" uuid="a1">
    <driver-ref>postgresql</driver-ref><read-only>true</read-only>
    <jdbc-url>jdbc:postgresql://pg.example.com:5432/lab</jdbc-url></data-source>
  <data-source source="LOCAL" name="File" uuid="a2"><driver-ref>sqlite.xerial</driver-ref>
    <jdbc-url>jdbc:sqlite:$PROJECT_DIR$/lab.db</jdbc-url></data-source>
  <data-source source="LOCAL" name="Cache" uuid="a3"><driver-ref>redis</driver-ref>
    <jdbc-url>jdbc:redis://cache.example.com:6380/2</jdbc-url></data-source>
  <data-source source="LOCAL" name="Warehouse" uuid="a4"><driver-ref>snowflake</driver-ref>
    <jdbc-url>jdbc:snowflake://localhost</jdbc-url></data-source>
</component></project>"#;

const DATAGRIP_LOCAL: &str = r#"<project version="4"><component name="dataSourceStorageLocal">
  <data-source name="R&amp;D" uuid="a1"><user-name>ada</user-name>
    <ssh-properties><enabled>true</enabled><ssh-config-id>t1</ssh-config-id></ssh-properties>
    <ssl-config><enabled>true</enabled><ca-cert>$PROJECT_DIR$/ca.pem</ca-cert><mode>VERIFY_CA</mode></ssl-config>
  </data-source></component></project>"#;

const DATAGRIP_TUNNELS: &str = r#"<project version="4"><component name="SshConfigs"><configs>
  <sshConfig authType="KEY_PAIR" host="bastion.example.com" id="t1" keyPath="/keys/id" port="2222"
    username="jump" /></configs></component></project>"#;

#[test]
fn datagrip_projects_join_their_local_files() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), ".idea/dataSources.xml", DATAGRIP);
    write(folder.path(), ".idea/dataSources.local.xml", DATAGRIP_LOCAL);
    write(folder.path(), ".idea/sshConfigs.xml", DATAGRIP_TUNNELS);
    let plan = read_import(folder.path()).unwrap();
    assert_eq!(plan.app, ImportApp::DataGrip);
    let lab = named(&plan, "R&D");
    let draft = &lab.details.draft;
    assert_eq!(
        (draft.user.as_str(), draft.database.as_str()),
        ("ada", "lab")
    );
    assert!(draft.read_only && draft.ssh_enabled);
    assert_eq!(
        (draft.ssh_host.as_str(), draft.ssh_port),
        ("bastion.example.com", 2222)
    );
    assert_eq!(draft.ssh_authentication, "public_key");
    assert_eq!(draft.tls, "verify_ca");
    assert_eq!(
        Path::new(&draft.root_certificate),
        folder.path().join("ca.pem")
    );
    assert_eq!(lab.folder, "Shop / Live");
    assert_eq!(
        Path::new(&named(&plan, "File").details.draft.path),
        folder.path().join("lab.db")
    );
    assert_eq!(
        reason(&plan, "Warehouse"),
        "ChoscorDB cannot open snowflake connections."
    );
    let cache = &named(&plan, "Cache").details.draft;
    assert_eq!(
        (cache.driver.as_str(), cache.host.as_str(), cache.port),
        ("redis", "cache.example.com", 6380)
    );
    assert_eq!(cache.database, "2");
    assert!(plan.password_note().unwrap().contains("keychain"));
}

#[test]
fn copied_datagrip_settings_are_read() {
    let folder = tempfile::tempdir().unwrap();
    let text = "#DataSourceSettings#\n#LocalDataSource: lab\n#BEGIN#\n<data-source name=\"lab\" uuid=\"b1\"><driver-ref>mysql.8</driver-ref><jdbc-url>jdbc:mysql://localhost:3306/lab</jdbc-url></data-source>\n#END#\n";
    write(folder.path(), "copied.txt", text);
    let plan = read_import(&folder.path().join("copied.txt")).unwrap();
    assert_eq!(named(&plan, "lab").details.draft.driver, "mysql");
}

const TABLEPLUS_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">"#;
const TABLEPLUS: &str = r#"<array>
  <dict><key>ID</key><string>c1</string><key>ConnectionName</key><string>Shop</string>
    <key>Driver</key><string>MariaDB</string><key>DatabaseHost</key><string>127.0.0.1</string>
    <key>DatabasePort</key><string>3307</string><key>DatabaseUser</key><string>shop</string>
    <key>DatabaseName</key><string>store</string><key>GroupID</key><string>g2</string>
    <key>Enviroment</key><string>production</string><key>isOverSSH</key><true/>
    <key>ServerAddress</key><string>bastion.example.com</string><key>ServerPort</key><string>22</string>
    <key>ServerUser</key><string>jump</string><key>isUsePrivateKey</key><true/>
    <key>ServerPrivateKeyName</key><string>/keys/id</string><key>tLSMode</key><integer>0</integer></dict>
  <dict><key>ConnectionName</key><string>File</string><key>Driver</key><string>SQLite</string>
    <key>DatabasePath</key><string>/data/file.db</string></dict>
  <dict><key>ConnectionName</key><string>Warehouse</string><key>Driver</key><string>Snowflake</string></dict>
</array></plist>"#;

#[test]
fn tableplus_connections_keep_nested_groups() {
    let folder = tempfile::tempdir().unwrap();
    write(
        folder.path(),
        "Data/Connections.plist",
        format!("{TABLEPLUS_HEAD}{TABLEPLUS}"),
    );
    let groups = r"<array><dict><key>ID</key><string>g1</string><key>Name</key><string>Work</string></dict>
      <dict><key>ID</key><string>g2</string><key>Name</key><string>Live</string><key>GroupID</key><string>g1</string></dict></array></plist>";
    write(
        folder.path(),
        "Data/ConnectionGroups.plist",
        format!("{TABLEPLUS_HEAD}{groups}"),
    );
    let plan = read_import(folder.path()).unwrap();
    assert_eq!(plan.app, ImportApp::TablePlus);
    let shop = named(&plan, "Shop");
    assert_eq!(shop.folder, "Work / Live");
    assert_eq!(shop.environment, ConnectionEnvironment::Production);
    let draft = &shop.details.draft;
    assert_eq!((draft.driver.as_str(), draft.port), ("mariadb", 3307));
    assert_eq!(draft.ssh_identity_file, "/keys/id");
    assert!(shop.details.notes.is_empty());
    assert_eq!(named(&plan, "File").details.draft.driver, "sqlite");
    assert_eq!(
        reason(&plan, "Warehouse"),
        "ChoscorDB cannot open Snowflake connections."
    );
}

#[test]
fn binary_property_lists_are_read() {
    let folder = tempfile::tempdir().unwrap();
    let value =
        plist::Value::from_reader_xml(format!("{TABLEPLUS_HEAD}{TABLEPLUS}").as_bytes()).unwrap();
    let mut bytes = Vec::new();
    value.to_writer_binary(&mut bytes).unwrap();
    write(folder.path(), "Connections.plist", bytes);
    assert_eq!(read_import(folder.path()).unwrap().connections.len(), 2);
}

#[test]
fn other_files_give_a_reason() {
    let folder = tempfile::tempdir().unwrap();
    let refused = |name: &str, contents: &[u8]| {
        write(folder.path(), name, contents);
        read_import(&folder.path().join(name))
            .unwrap_err()
            .to_string()
    };
    let foreign = "This is not a connection file from TablePlus, DBeaver or DataGrip.";
    assert_eq!(refused("notes.txt", b"hello"), foreign);
    assert_eq!(refused("empty.txt", b""), foreign);
    assert!(refused("a.tableplusconnection", &[3, 1, 200, 9]).contains("not complete"));
    assert!(refused("half.json", b"{\"connections\": {").contains("not complete"));
    assert!(refused("half.xml", b"<project><data-source name=\"a\">").contains("not complete"));
    assert!(refused("half.plist", b"<plist><array>").contains("no TablePlus"));
    assert!(refused("half.bplist", b"bplist00zzz").contains("no TablePlus"));
    assert_eq!(
        refused("none.json", b"{\"connections\": {}}"),
        "This file has no connections."
    );
    let many: Vec<_> = (0..=1000)
        .map(|id| format!("\"{id}\": {{\"provider\": \"redis\"}}"))
        .collect();
    let many = format!("{{\"connections\": {{{}}}}}", many.join(","));
    assert_eq!(
        refused("many.json", many.as_bytes()),
        "This file has more than 1000 connections."
    );
    let deep = format!("{}<data-source/>", "<a>".repeat(5000));
    assert!(refused("deep.xml", deep.as_bytes()).contains("not complete"));
    assert!(read_import(&folder.path().join("gone")).is_err());
    assert!(
        read_import(folder.path())
            .unwrap_err()
            .to_string()
            .contains("This folder")
    );
}

#[test]
fn installed_apps_are_found() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().to_owned();
    write(
        &home,
        "settings/com.tinyapp.TablePlus/Data/Connections.plist",
        "",
    );
    write(
        &home,
        "data/DBeaverData/workspace6/General/.dbeaver/data-sources.json",
        "",
    );
    write(
        &home,
        "settings/JetBrains/DataGrip2026.1/options/dataSources.xml",
        "",
    );
    write(&home, "DataGripProjects/shop/.idea/dataSources.xml", "");
    let locations = ImportLocations {
        data: vec![home.join("data"), home.join("data")],
        settings: vec![home.join("settings")],
        home,
    };
    let titles: Vec<_> = import_sources(&locations)
        .into_iter()
        .map(|source| source.title)
        .collect();
    assert_eq!(
        titles,
        [
            "TablePlus",
            "DBeaver (General)",
            "DataGrip (DataGrip2026.1)",
            "DataGrip (shop)"
        ]
    );
}

#[test]
fn the_same_server_and_user_is_the_same_target() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "data-sources.json", DBEAVER);
    let plan = read_import(folder.path()).unwrap();
    let draft = named(&plan, "Orders").details.draft.clone();
    let mut other = draft.clone();
    other.name = "Another name".into();
    other.host = other.host.to_uppercase();
    assert!(same_target(&draft, &other));
    other.user = "someone".into();
    assert!(!same_target(&draft, &other));
    assert!(!same_target(&draft, &named(&plan, "File").details.draft));
}

fn saved_by_the_apps() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/connection_files")
}

fn read_saved(app: &str) -> ImportPlan {
    let files = saved_by_the_apps();
    let locations = ImportLocations {
        settings: vec![files.join("settings")],
        ..Default::default()
    };
    choscordb_core::connection_import::read_import(&files.join(app), "", &locations).unwrap()
}

fn summary(plan: &ImportPlan) -> Vec<String> {
    plan.connections
        .iter()
        .map(|connection| {
            let draft = &connection.details.draft;
            let target = if draft.path.is_empty() {
                format!("{}:{}/{}", draft.host, draft.port, draft.database)
            } else {
                draft.path.clone()
            };
            format!("{} | {} {target} {}", draft.name, draft.driver, draft.tls)
        })
        .collect()
}

#[test]
fn files_saved_by_dbeaver_26_keep_every_setting() {
    let plan = read_saved("dbeaver");
    assert_eq!(
        summary(&plan),
        [
            "pg | postgres db.example.test:5433/app verify_full",
            "mysql | mysql db.example.test:3306/app verify_ca",
            "mysql tls no verify | mysql db.example.test:3306/app prefer",
            "maria | mariadb db.example.test:3306/app prefer",
            "oracle sid | oracle db.example.test:1521/ORCL prefer",
            "oracle service | oracle db.example.test:1521/FREEPDB1 prefer",
            "mssql | sqlserver db.example.test:1433/app verify_full",
            "mssql windows | sqlserver db.example.test:1433/app prefer",
            "azure | sqlserver db.example.test:1433/app prefer",
            "click | clickhouse db.example.test:8123/app verify_full",
            "redshift | postgres db.example.test:5439/app prefer",
            "cockroach | postgres db.example.test:26257/app prefer",
            "timescale | postgres db.example.test:5432/app prefer",
            "yugabyte | postgres db.example.test:5433/app prefer",
            "elastic | elasticsearch db.example.test:9200/app prefer",
            "sqlite | sqlite /data/app.db prefer",
            "duck | duckdb /data/a.duckdb prefer",
            "pg by url | postgres u.example.test:5444/shop require",
        ]
    );
    let skipped: Vec<_> = plan.skipped.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        skipped,
        [
            "opensearch",
            "oceanbase",
            "sap",
            "tidb",
            "h2",
            "libsql",
            "motherduck"
        ]
    );
    let first = named(&plan, "pg");
    let draft = &first.details.draft;
    assert_eq!(first.folder, "Client A / Production");
    assert_eq!(first.environment, ConnectionEnvironment::Production);
    assert_eq!(
        (draft.user.as_str(), first.details.password.as_str()),
        ("reader", "Sample-Pass1")
    );
    assert_eq!(
        (
            draft.ssh_host.as_str(),
            draft.ssh_port,
            draft.ssh_user.as_str()
        ),
        ("bastion.example.test", 2222, "jump")
    );
    assert_eq!(draft.ssh_authentication, "password");
    assert_eq!(first.details.ssh_secret, "Sample-Ssh1");
    assert_eq!(
        [
            &draft.root_certificate,
            &draft.tls_client_identity,
            &draft.tls_client_key
        ],
        ["/certs/ca.pem", "/certs/c.pem", "/certs/c.key"]
    );
    let keyed = &named(&plan, "mysql").details.draft;
    assert_eq!(
        (
            keyed.ssh_authentication.as_str(),
            keyed.ssh_identity_file.as_str()
        ),
        ("public_key", "/keys/id_ed25519")
    );
    assert_eq!(
        named(&plan, "maria").details.draft.ssh_authentication,
        "agent"
    );
    assert_eq!(named(&plan, "oracle sid").details.draft.connect_by, "sid");
    assert!(named(&plan, "mssql").details.notes.is_empty());
    assert!(named(&plan, "mssql windows").details.notes[0].contains("sqlserver_windows"));
    assert!(named(&plan, "sqlite").details.password.is_empty());
}

#[test]
fn files_saved_by_datagrip_2026_keep_every_setting() {
    let plan = read_saved("datagrip");
    assert_eq!(
        summary(&plan),
        [
            "pg | postgres db.example.test:5433/app verify_full",
            "mysql | mysql db.example.test:3306/app prefer",
            "mysql bare | mysql db.example.test:3306/ prefer",
            "maria | mariadb db.example.test:3306/app prefer",
            "mssql | sqlserver db.example.test:1433/app prefer",
            "mssql named | sqlserver db.example.test:1433/app prefer",
            "jtds | sqlserver db.example.test:1433/app prefer",
            "azure | sqlserver db.example.test:1433/app prefer",
            "oracle sid | oracle db.example.test:1521/XE prefer",
            "oracle service | oracle db.example.test:1521/FREEPDB1 prefer",
            "click | clickhouse db.example.test:8123/app prefer",
            "sqlite | sqlite /data/app.db prefer",
            "duck | duckdb /data/a.duckdb prefer",
            "cockroach | postgres db.example.test:26257/app prefer",
            "redshift | postgres db.example.test:5439/app prefer",
            "mongo | mongodb db.example.test:27017/app prefer",
            "mongo jdbc | mongodb db.example.test:27017/app prefer",
            "docdb | mongodb db.example.test:27017/app prefer",
            "redis | redis db.example.test:6379/2 prefer",
            "cassandra | cassandra db.example.test:9042/app prefer",
            "dynamo | dynamodb dynamodb.eu-west-1.amazonaws.com:443/eu-west-1 verify_full",
            "dynamo local | dynamodb localhost:8000/eu-west-1 prefer",
            "elastic | elasticsearch db.example.test:9200/ verify_full",
            "elastic plain | elasticsearch db.example.test:9200/ prefer",
            "influx | influxdb db.example.test:8181/app verify_full",
            "tls no verify | mysql db.example.test:3306/app require",
        ]
    );
    let first = named(&plan, "pg");
    let draft = &first.details.draft;
    assert!(draft.read_only);
    assert!(!named(&plan, "mysql").details.draft.read_only);
    assert_eq!(first.folder, "Client A / Live");
    assert_eq!(draft.user, "reader");
    assert_eq!(draft.root_certificate, "/certs/ca.pem");
    assert_eq!(
        (draft.ssh_host.as_str(), draft.ssh_identity_file.as_str()),
        ("bastion.example.test", "/keys/id_ed25519")
    );
    let password = &named(&plan, "tls no verify").details.draft;
    assert_eq!(
        (
            password.ssh_host.as_str(),
            password.ssh_authentication.as_str()
        ),
        ("bastion2.example.test", "password")
    );
    assert!(reason(&plan, "atlas").contains("SRV"));
    assert!(reason(&plan, "redis cluster").contains("more than one host"));
    assert!(reason(&plan, "snow").contains("snowflake"));
}

#[test]
fn databases_without_sql_are_read_under_the_names_that_dbeaver_uses() {
    let connection = |provider: &str, driver: &str, extra: &str| {
        format!(
            r#""{provider}{driver}": {{"provider": "{provider}", "driver": "{driver}", "name": "{driver}",
            "configuration": {{"host": "db", "port": "1234", "auth-model": "native"{extra}}}}}"#
        )
    };
    let tls = r#", "handlers": {"mongo_ssl": {"enabled": true, "properties": {}}}"#;
    let region = r#", "provider-properties": {"regionName": "eu-west-1"}"#;
    let list = [
        connection("mongodb", "cql", tls),
        connection("redis", "redis_jedis", ""),
        connection("redis", "valkey_jedis", ""),
        connection("cassandra", "scylla-cassandra", ""),
        connection("dynamodb", "dynamodb", region),
        connection("influxdb2", "influxdb2", ""),
        connection("ycql", "ysql", ""),
    ]
    .join(",");
    let folder = tempfile::tempdir().unwrap();
    write(
        folder.path(),
        "data-sources.json",
        format!(r#"{{"connections": {{{list}}}}}"#),
    );
    let plan = read_import(folder.path()).unwrap();
    assert_eq!(
        summary(&plan),
        [
            "cql | mongodb db:1234/ verify_full",
            "redis_jedis | redis db:1234/ prefer",
            "valkey_jedis | valkey db:1234/ prefer",
            "scylla-cassandra | scylladb db:1234/ prefer",
            "dynamodb | dynamodb db:1234/eu-west-1 prefer",
            "influxdb2 | influxdb db:1234/ prefer",
        ]
    );
    assert_eq!(plan.skipped.len(), 1);
}

const TABLEPLUS_EXPORT: &str = r#"[
,
{"ID": "a", "ConnectionName": "Ledger", "Driver": "PostgreSQL", "DatabaseHost": "db.example.test",
 "DatabasePort": "5432", "DatabaseUser": "reader", "DatabaseName": "app", "DatabasePassword": "Sample-Pass1",
 "tLSMode": 5, "GroupID": "g2", "isOverSSH": true, "ServerAddress": "bastion.example.test",
 "ServerPort": "2222", "ServerUser": "jump", "isUsePrivateKey": true, "ServerPrivateKeyName": "/keys/id"},
{"ID": "b", "ConnectionName": "Shop", "Driver": "MySQL", "DatabaseHost": "db.example.test",
 "DatabasePort": "3306", "DatabaseUser": "reader", "DatabasePassword": "Sample-Pass2", "tLSMode": 3,
 "isOverSSH": true, "ServerAddress": "bastion.example.test", "ServerUser": "jump", "ServerPassword": "Sample-Ssh1"},
{"ID": "c", "ConnectionName": "Cache", "Driver": "Redis", "DatabaseHost": "db.example.test", "tLSMode": 1},
{"ID": "d", "ConnectionName": "Events", "Driver": "Mongo", "DatabaseHost": "db.example.test", "tLSMode": 9, "SafeModeLevel": 2,
 "TlsKeyPaths": ["", "/certs/ca.pem"]},
{"ID": "e", "ConnectionName": "Sentinel", "Driver": "Redis", "DatabaseHost": "db.example.test", "DriverVersion": 1},
{"ID": "f", "ConnectionName": "Lost", "Driver": "MariaDB", "DatabaseHost": "db.example.test", "GroupID": "gone"},
{"ID": "g1", "Name": "Client A"},
{"ID": "g2", "Name": "Live", "GroupID": "g1"}
]"#;

fn sealed(text: &str, password: &str) -> Vec<u8> {
    let key = |salt: &[u8]| {
        pbkdf2::pbkdf2_hmac_array::<sha1::Sha1, 32>(password.as_bytes(), salt, 10_000)
    };
    let (cipher_salt, seal_salt, iv) = ([1_u8; 8], [2_u8; 8], [3_u8; 16]);
    let mut body = text.as_bytes().to_vec();
    let length = body.len();
    body.resize(length + 16, 0);
    let body = cbc::Encryptor::<Aes256>::new(&key(&cipher_salt).into(), &iv.into())
        .encrypt_padded::<Pkcs7>(&mut body, length)
        .unwrap();
    let signed = [&[3, 1][..], &cipher_salt, &seal_salt, &iv, body].concat();
    let mut seal = Hmac::<sha2::Sha256>::new_from_slice(&key(&seal_salt)).unwrap();
    seal.update(&signed);
    [&signed[..], &seal.finalize().into_bytes()].concat()
}

#[test]
fn a_tableplus_export_opens_with_its_password() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.tableplusconnection");
    std::fs::write(&file, sealed(TABLEPLUS_EXPORT, "choscor-test")).unwrap();
    let open = |password: &str| {
        choscordb_core::connection_import::read_import(&file, password, &ImportLocations::default())
    };
    assert_eq!(
        open("").unwrap_err(),
        ImportFailure::Locked { tried: false }
    );
    assert_eq!(
        open("no").unwrap_err(),
        ImportFailure::Locked { tried: true }
    );
    let plan = open("choscor-test").unwrap();
    assert_eq!(plan.password_note(), None);
    assert_eq!(
        summary(&plan),
        [
            "Ledger | postgres db.example.test:5432/app verify_full",
            "Shop | mysql db.example.test:3306/ verify_ca",
            "Cache | redis db.example.test:6379/ require",
            "Events | mongodb db.example.test:27017/ prefer",
            "Lost | mariadb db.example.test:3306/ prefer",
        ]
    );
    let ledger = named(&plan, "Ledger");
    assert_eq!(ledger.folder, "Client A / Live");
    assert_eq!(ledger.details.password, "Sample-Pass1");
    assert_eq!(ledger.details.draft.ssh_authentication, "public_key");
    assert!(ledger.details.notes.is_empty());
    let shop = named(&plan, "Shop");
    assert_eq!(shop.details.ssh_secret, "Sample-Ssh1");
    assert!(shop.details.notes[0].contains("not sure of the SSL mode"));
    let notes = named(&plan, "Events").details.notes.join(" ");
    assert!(notes.contains("not sure of the SSL mode") && notes.contains("certificate files"));
    assert!(notes.contains("safe mode"));
    assert!(named(&plan, "Lost").details.notes[0].contains("group"));
    assert!(reason(&plan, "Sentinel").contains("Sentinel"));
}
