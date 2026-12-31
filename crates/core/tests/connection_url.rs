use choscordb_core::connection_url::{
    ConnectionDetails, looks_like_connection_url, parse_connection_url,
};

fn parsed(url: &str) -> ConnectionDetails {
    parse_connection_url(url).unwrap_or_else(|error| panic!("{url}: {error}"))
}

fn error(url: &str) -> String {
    parse_connection_url(url).unwrap_err()
}

#[test]
fn a_server_url_fills_each_field() {
    let details =
        parsed(" 'postgresql://ada:p%40ss%3Aword@db.example.com:6543/app?sslmode=verify-full' ");
    let draft = &details.draft;
    assert_eq!(draft.driver, "postgres");
    assert_eq!((draft.host.as_str(), draft.port), ("db.example.com", 6543));
    assert_eq!(
        (draft.user.as_str(), draft.database.as_str()),
        ("ada", "app")
    );
    assert_eq!(details.password, "p@ss:word");
    assert_eq!(
        (draft.tls.as_str(), draft.tls_enabled),
        ("verify_full", true)
    );
    assert_eq!(draft.name, "app on db.example.com");
    assert!(details.notes.is_empty());
    assert!(!format!("{details:?}").contains("p@ss"));
}

#[test]
fn defaults_fill_what_the_url_does_not_give() {
    for (url, driver, port) in [
        ("postgres://localhost", "postgres", 5432),
        ("MySQL://localhost", "mysql", 3306),
        ("mariadb://localhost", "mariadb", 3306),
        ("mssql://localhost", "sqlserver", 1433),
        ("oracle://localhost/XEPDB1", "oracle", 1521),
        ("clickhouse://localhost", "clickhouse", 8123),
        ("postgres://", "postgres", 5432),
    ] {
        let draft = parsed(url).draft;
        assert_eq!((draft.driver.as_str(), draft.port), (driver, port), "{url}");
        assert_eq!(draft.host, "localhost", "{url}");
        assert!(!draft.tls_enabled, "{url}");
    }
    let draft = parsed("postgres://[::1]:5433/app").draft;
    assert_eq!((draft.host.as_str(), draft.port), ("::1", 5433));
    assert_eq!(parsed("postgres:///app?host=/tmp").draft.host, "/tmp");
}

#[test]
fn a_tableplus_ssh_url_fills_the_tunnel() {
    let details = parsed(
        "mysql+ssh://deploy:s%2Fecret@bastion:2222/root:pw@127.0.0.1:3307/shop?name=Shop&statusColor=686B6F&enviroment=local",
    );
    let draft = &details.draft;
    assert!(draft.ssh_enabled);
    assert_eq!((draft.ssh_host.as_str(), draft.ssh_port), ("bastion", 2222));
    assert_eq!(draft.ssh_user, "deploy");
    assert_eq!(draft.ssh_authentication, "password");
    assert_eq!(details.ssh_secret, "s/ecret");
    assert_eq!((draft.host.as_str(), draft.port), ("127.0.0.1", 3307));
    assert_eq!(
        (details.password.as_str(), draft.name.as_str()),
        ("pw", "Shop")
    );
    assert!(details.notes.is_empty(), "{:?}", details.notes);
    let agent = parsed("postgresql+ssh://deploy@bastion/app@db/app");
    assert_eq!(agent.draft.ssh_authentication, "agent");
    assert_eq!(agent.draft.ssh_port, 22);
}

#[test]
fn jdbc_urls_of_each_server_work() {
    let draft = parsed("jdbc:sqlserver://sql:1444;databaseName=shop;encrypt=true;trustServerCertificate=true;user=sa").draft;
    assert_eq!((draft.host.as_str(), draft.port), ("sql", 1444));
    assert_eq!(
        (draft.database.as_str(), draft.user.as_str()),
        ("shop", "sa")
    );
    assert_eq!(draft.tls, "require");
    assert_eq!(
        parsed("jdbc:sqlserver://sql;encrypt=true").draft.tls,
        "verify_full"
    );
    assert_eq!(parsed("mssql://sql?encrypt=true").draft.tls, "verify_full");
    let named = parsed("jdbc:sqlserver://;serverName=sql;portNumber=1500").draft;
    assert_eq!((named.host.as_str(), named.port), ("sql", 1500));
    let sid = parsed("jdbc:oracle:thin:@ora:1522:XE").draft;
    assert_eq!((sid.host.as_str(), sid.port), ("ora", 1522));
    assert_eq!(
        (sid.connect_by.as_str(), sid.database.as_str()),
        ("sid", "XE")
    );
    let service = parsed("jdbc:oracle:thin:@//ora:1521/ORCL").draft;
    assert_eq!(
        (service.connect_by.as_str(), service.database.as_str()),
        ("service_name", "ORCL")
    );
    assert_eq!(
        parsed("jdbc:oracle:thin:@tcps://ora/ORCL").draft.tls,
        "verify_full"
    );
    assert_eq!(parsed("jdbc:postgresql://db/app").draft.database, "app");
}

#[test]
fn a_mongodb_url_checks_the_server_that_it_encrypts_to() {
    let details = parsed(
        "mongodb://ada:pw@db/shop?authSource=admin&tls=true&tlsCAFile=/ca.pem&replicaSet=rs0",
    );
    let draft = &details.draft;
    assert_eq!(
        (draft.driver.as_str(), draft.host.as_str(), draft.port),
        ("mongodb", "db", 27017)
    );
    assert_eq!(
        (draft.user.as_str(), draft.database.as_str()),
        ("ada", "shop")
    );
    assert_eq!(draft.tls, "verify_full");
    assert_eq!(draft.root_certificate, "/ca.pem");
    assert_eq!(
        details.notes,
        ["ChoscorDB does not use the option replicaSet."]
    );
    let trusting = parsed("mongodb://db/?tls=true&tlsInsecure=true&authSource=other");
    assert_eq!(trusting.draft.tls, "require");
    assert_eq!(
        trusting.notes,
        ["ChoscorDB does not use the option authSource."]
    );
    assert!(error("mongodb+srv://db/shop").contains("SRV address"));
    assert!(error("mongodb://one,two/shop").contains("more than one host"));
}

#[test]
fn jdbc_urls_from_datagrip_name_the_real_server() {
    let details = parsed("jdbc:jtds:sqlserver://db:1433/app;instance=LAB");
    assert_eq!(details.draft.driver, "sqlserver");
    assert_eq!(details.draft.database, "app");
    assert!(details.notes[0].contains("port of the SQL Server instance"));
    let local = parsed("jdbc:postgresql:app").draft;
    assert_eq!(
        (local.host.as_str(), local.database.as_str()),
        ("localhost", "app")
    );
    let cache = parsed("jdbc:redis://hidden@db:6379/2");
    assert_eq!(
        (cache.draft.user.as_str(), cache.password.as_str()),
        ("", "hidden")
    );
    let named = parsed("jdbc:redis://ada:hidden@db:6379/2");
    assert_eq!(
        (named.draft.user.as_str(), named.password.as_str()),
        ("ada", "hidden")
    );
    let plain = parsed("jdbc:arrow-flight-sql://db:8181/?database=app&useEncryption=false").draft;
    assert_eq!(
        (plain.tls.as_str(), plain.database.as_str()),
        ("prefer", "app")
    );
    assert!(error("jdbc:redshift:iam://cluster:eu-west-1/app").contains("IAM"));
}

#[test]
fn a_redis_url_opens_its_numbered_database() {
    let details = parsed("redis://:pw@cache:6380/2");
    assert_eq!(details.draft.name, "Database 2 on cache");
    let draft = &details.draft;
    assert_eq!(
        (draft.driver.as_str(), draft.host.as_str(), draft.port),
        ("redis", "cache", 6380)
    );
    assert_eq!((draft.user.as_str(), draft.database.as_str()), ("", "2"));
    assert_eq!(details.password, "pw");
    assert!(!draft.tls_enabled);
    let encrypted = parsed("rediss://cache").draft;
    assert_eq!((encrypted.driver.as_str(), encrypted.port), ("redis", 6379));
    assert_eq!(encrypted.tls, "verify_full");
    assert_eq!(parsed("valkeys://cache").draft.driver, "valkey");
}

#[test]
fn a_file_url_opens_a_file() {
    let draft = parsed("sqlite:///Users/ada/my%20app.db?mode=ro").draft;
    assert_eq!(draft.path, "/Users/ada/my app.db");
    assert!(draft.read_only);
    assert_eq!(draft.name, "my app.db");
    assert_eq!(
        parsed("jdbc:sqlite:C:\\data\\app.db").draft.path,
        "C:\\data\\app.db"
    );
    assert_eq!(parsed("jdbc:duckdb:/tmp/a.duckdb").draft.driver, "duckdb");
    assert!(error("sqlite://").contains("no database file"));
}

#[test]
fn a_dropped_option_is_reported() {
    assert_eq!(
        parsed("postgres://db/app?application_name=x").notes,
        ["ChoscorDB does not use the option application_name."]
    );
    assert!(parsed("clickhouse://db:9000").notes[0].contains("HTTP"));
}

#[test]
fn a_tls_mode_is_never_weaker_than_the_url_asks() {
    assert_eq!(
        parsed("sqlserver://db?sslmode=verify-ca").draft.tls,
        "verify_full"
    );
    assert_eq!(parsed("oracle://db/x?ssl=true").draft.tls, "verify_ca");
    assert_eq!(parsed("mysql://db?ssl-mode=DISABLED").draft.tls, "disable");
}

#[test]
fn errors_tell_the_correction_and_never_show_the_password() {
    assert!(error("hello").contains("postgresql://"));
    assert!(error("https://example.com").contains("https"));
    assert!(error("snowflake://db").contains("cannot open snowflake"));
    assert!(error("postgres://a:b@one,two/app").contains("more than one host"));
    for url in [
        "postgres://ada:hunter2/x@db/app",
        "postgres://ada:hunter2@db:99999/app",
        "postgres://ada:hunter2@bad host/app",
    ] {
        let message = error(url);
        assert!(message.contains("%40"), "{url}: {message}");
        assert!(!message.contains("hunter2"));
    }
}

#[test]
fn only_a_url_is_taken_for_a_url() {
    for text in ["postgres://db", " \"mysql://db\" ", "jdbc:sqlite:/a.db"] {
        assert!(looks_like_connection_url(text), "{text}");
    }
    for text in ["localhost", "10.0.0.1", "::1", "/var/run/postgresql", ""] {
        assert!(!looks_like_connection_url(text), "{text}");
    }
}
