use aes::Aes128;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use choscordb_core::ConnectionEnvironment;
use choscordb_core::connection_import::{
    ImportApp, ImportLocations, ImportPlan, ImportedConnection, import_sources, read_import,
    same_target,
};
use std::path::Path;

const KEY: [u8; 16] = [
    0xba, 0xbb, 0x4a, 0x9f, 0x77, 0x4a, 0xb8, 0x53, 0xc9, 0x6c, 0x2d, 0x65, 0x3d, 0xfe, 0x54, 0x4a,
];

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
    assert!(plan.notes[0].contains("keychain"));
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
        read_import(&folder.path().join(name)).unwrap_err()
    };
    let foreign = "This is not a connection file from TablePlus, DBeaver or DataGrip.";
    assert_eq!(refused("notes.txt", b"hello"), foreign);
    assert_eq!(refused("empty.txt", b""), foreign);
    assert!(refused("a.tableplusconnection", &[3, 1, 200, 9]).contains("encrypts"));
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
