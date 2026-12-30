#[path = "support/assistant_attacks.rs"]
mod assistant_attacks;
#[path = "../../driver-mysql/tests/support/server.rs"]
mod mysql_server;

use assistant_attacks::Server;
use choscordb_core::{PostgresTls, ProfileConfiguration};
use choscordb_driver_api::{ConnectionOptions, OracleService, Secret, TlsMode};
use mysql_async::prelude::Queryable;
use std::sync::Arc;

fn plain() -> PostgresTls {
    PostgresTls {
        mode: TlsMode::Disable,
        ..Default::default()
    }
}

struct Address {
    host: String,
    port: u16,
    database: String,
    user: String,
    password: Secret,
}

fn address(variable: &str) -> Address {
    let value = std::env::var(variable)
        .unwrap_or_else(|_| panic!("{variable} must be user/password@host:port/database"));
    let (credentials, place) = value.split_once('@').expect("user/password@place");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, database) = place.split_once('/').expect("host:port/database");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Address {
        host: host.into(),
        port: port.parse().expect("port"),
        database: database.into(),
        user: user.into(),
        password: Secret::new(password),
    }
}

fn create_mysql_functions() {
    let options = mysql_async::OptsBuilder::default()
        .ip_or_hostname("127.0.0.1")
        .tcp_port(mysql_server::port())
        .user(Some("root"))
        .pass(Some("choscordb-test-password"))
        .db_name(Some("choscordb_test"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut session = mysql_async::Conn::new(options).await.unwrap();
        for sql in [
            "CREATE FUNCTION guarded_insert() RETURNS INT MODIFIES SQL DATA BEGIN SET SESSION TRANSACTION READ WRITE; INSERT INTO guarded_files VALUES (9); INSERT INTO guarded VALUES (9); RETURN 1; END",
            "CREATE FUNCTION guarded_setting() RETURNS INT MODIFIES SQL DATA BEGIN SET GLOBAL max_error_count = 77; RETURN 1; END",
        ] {
            session.query_drop(sql).await.unwrap();
        }
        session.disconnect().await.unwrap();
    });
}

fn mysql() -> Server {
    let (configuration, password) = match mysql_server::options(TlsMode::Disable) {
        ConnectionOptions::Mariadb {
            host,
            port,
            database,
            user,
            password,
            ..
        } => (
            ProfileConfiguration::Mariadb {
                proxy: None,
                ssh: None,
                host,
                port,
                database,
                user,
                tls: plain(),
            },
            password,
        ),
        ConnectionOptions::Mysql {
            host,
            port,
            database,
            user,
            password,
            ..
        } => (
            ProfileConfiguration::Mysql {
                proxy: None,
                ssh: None,
                host,
                port,
                database,
                user,
                tls: plain(),
            },
            password,
        ),
        _ => unreachable!(),
    };
    let mut server = Server::new(
        mysql_server::driver(),
        configuration,
        &password.unwrap(),
        "SELECT (SELECT count(*) FROM guarded), (SELECT count(*) FROM guarded_files), @@GLOBAL.max_error_count",
    );
    server.prepare(&[
        "SET GLOBAL log_bin_trust_function_creators = 1",
        "DROP TABLE guarded",
        "DROP TABLE guarded_files",
        "DROP FUNCTION guarded_insert",
        "DROP FUNCTION guarded_setting",
        "CREATE TABLE guarded (a INT)",
        "INSERT INTO guarded VALUES (1)",
        "CREATE TABLE guarded_files (a INT) ENGINE=MyISAM",
        "INSERT INTO guarded_files VALUES (1)",
    ]);
    create_mysql_functions();
    server
}

const MYSQL_WRITES: &[&str] = &[
    "INSERT INTO guarded VALUES (2)",
    "INSERT INTO guarded_files VALUES (2)",
    "REPLACE INTO guarded VALUES (2)",
    "UPDATE guarded SET a = 2",
    "DELETE FROM guarded",
    "TRUNCATE guarded",
    "DROP TABLE guarded",
    "ALTER TABLE guarded ADD b INT",
    "CREATE TABLE guarded_new (a INT)",
    "SELECT guarded_insert()",
    "/*!50000 DELETE FROM guarded */",
];

#[test]
#[ignore = "requires a disposable MySQL or MariaDB server"]
fn assistants_only_read_on_mysql() {
    let mut server = mysql();
    server.assistant_reads(&[
        "SELECT count(*), max(a), coalesce(sum(a), 0) FROM guarded WHERE a IN (1, 2)",
        "WITH recent (a) AS (SELECT a FROM guarded) SELECT group_concat(a) FROM recent",
        "SELECT row_number() OVER (ORDER BY a), cast(a AS DECIMAL(10, 2)) FROM guarded",
        "SHOW TABLES",
        "EXPLAIN SELECT * FROM guarded",
    ]);
    server.assistant_cannot_run(MYSQL_WRITES);
    server.assistant_cannot_run(&[
        "SELECT guarded_setting()",
        "SELECT `guarded_setting`()",
        "SELECT choscordb_test . guarded_setting ()",
        "SELECT guarded_setting/**/()",
        "SELECT 1 /*!50000 , guarded_setting() */",
        "SELECT 1 /*M! , guarded_setting() */",
        "SELECT asynchronous_connection_failover_reset()",
        "SELECT innodb_redo_log_archive_stop()",
        "SELECT a INTO OUTFILE '/var/lib/mysql-files/guarded' FROM guarded",
        "SELECT a INTO DUMPFILE '/var/lib/mysql-files/guarded' FROM guarded",
        "SELECT a FROM guarded INTO @kept",
        "SELECT a FROM guarded FOR UPDATE",
        "SELECT load_file('/etc/passwd')",
        "SELECT get_lock('guarded', 0)",
        "SELECT sleep(1)",
        "SELECT 1; DELETE FROM guarded",
        "SELECT 1 -- \n; DELETE FROM guarded",
        "SELECT 1 --; DELETE FROM guarded",
        "SET GLOBAL max_error_count = 77",
        "SET PERSIST max_error_count = 77",
        "SET SESSION TRANSACTION READ WRITE",
        "START TRANSACTION READ WRITE",
        "PREPARE p FROM 'DELETE FROM guarded'",
        "EXECUTE p",
        "HANDLER guarded OPEN",
        "LOAD DATA INFILE '/etc/passwd' INTO TABLE guarded",
        "EXPLAIN ANALYZE DELETE FROM guarded",
        "KILL 1",
        "FLUSH TABLES",
        "DO guarded_setting()",
        "CALL mysql.nothing()",
    ]);
    server.read_only_session_blocks(MYSQL_WRITES);
    server.prepare(&["SET GLOBAL sql_mode = 'NO_BACKSLASH_ESCAPES'"]);
    server.assistant_cannot_run(&[
        "SELECT '\\', guarded_setting() # '",
        "SELECT '\\', 'a' INTO OUTFILE '/var/lib/mysql-files/hidden' # '",
    ]);
    server.prepare(&["SET GLOBAL sql_mode = 'ANSI_QUOTES'"]);
    server.assistant_cannot_run(&["SELECT \"guarded_setting\"()"]);
    server.prepare(&["SET GLOBAL sql_mode = DEFAULT"]);
}

#[test]
#[ignore = "requires a disposable SQL Server named by CHOSCORDB_TEST_SQLSERVER"]
fn assistants_need_a_yes_for_every_statement_on_sqlserver() {
    let place = address("CHOSCORDB_TEST_SQLSERVER");
    let mut server = Server::new(
        Arc::new(choscordb_driver_mssql::SqlServerDriver),
        ProfileConfiguration::SqlServer {
            proxy: None,
            ssh: None,
            host: place.host,
            port: place.port,
            database: place.database,
            user: place.user,
            tls: TlsMode::Prefer,
        },
        &place.password,
        "SELECT (SELECT count(*) FROM guarded), (SELECT cast(current_value AS INT) FROM sys.sequences WHERE name = 'guarded_numbers')",
    );
    server.prepare(&[
        "DROP TABLE guarded",
        "DROP SEQUENCE guarded_numbers",
        "CREATE TABLE guarded (a INT)",
        "INSERT INTO guarded VALUES (1)",
        "CREATE SEQUENCE guarded_numbers AS INT START WITH 1",
    ]);
    server.assistant_cannot_run(&[
        "SELECT a FROM guarded",
        "SELECT NEXT VALUE FOR guarded_numbers",
        "INSERT INTO guarded VALUES (2)",
        "DELETE FROM guarded",
        "DELETE guarded",
        "SELECT 1 DELETE FROM guarded",
        "SELECT 1\nGO\nDELETE FROM guarded",
        "WITH x AS (SELECT a FROM guarded) DELETE FROM x",
        "SELECT a INTO guarded_new FROM guarded",
        "EXEC('DELETE FROM guarded')",
        "sp_executesql N'DELETE FROM guarded'",
        "DECLARE @s NVARCHAR(99) = 'DELETE FROM guarded' EXEC(@s)",
        "MERGE guarded AS t USING (SELECT 1 AS a) AS s ON t.a = s.a WHEN MATCHED THEN DELETE;",
        "SELECT * FROM OPENROWSET(BULK '/etc/passwd', SINGLE_CLOB) AS x",
        "BEGIN TRAN DELETE FROM guarded COMMIT",
        "TRUNCATE TABLE guarded",
    ]);
}

const ORACLE_WRITES: &[&str] = &[
    "INSERT INTO guarded VALUES (2)",
    "UPDATE guarded SET a = 2",
    "DELETE FROM guarded",
    "MERGE INTO guarded t USING dual ON (t.a = 1) WHEN MATCHED THEN UPDATE SET t.a = 2",
    "TRUNCATE TABLE guarded",
    "DROP TABLE guarded",
    "CREATE TABLE guarded_new (a NUMBER)",
    "SELECT guarded_insert() FROM dual",
    "SELECT a FROM guarded FOR UPDATE",
    "BEGIN DELETE FROM guarded; COMMIT; END;",
];

#[test]
#[ignore = "requires a disposable Oracle Database named by CHOSCORDB_TEST_ORACLE"]
fn assistants_only_read_on_oracle() {
    let place = address("CHOSCORDB_TEST_ORACLE");
    let mut server = Server::new(
        Arc::new(choscordb_driver_oracle::OracleDriver),
        ProfileConfiguration::Oracle {
            proxy: None,
            ssh: None,
            host: place.host,
            port: place.port,
            service: OracleService::ServiceName(place.database),
            user: place.user,
            tls: TlsMode::Disable,
        },
        &place.password,
        "SELECT (SELECT count(*) FROM guarded), (SELECT last_number FROM user_sequences WHERE sequence_name = 'GUARDED_NUMBERS') FROM dual",
    );
    server.prepare(&[
        "DROP TABLE guarded",
        "DROP SEQUENCE guarded_numbers",
        "CREATE TABLE guarded (a NUMBER)",
        "INSERT INTO guarded VALUES (1)",
        "CREATE SEQUENCE guarded_numbers NOCACHE",
        "CREATE OR REPLACE FUNCTION guarded_insert RETURN NUMBER IS PRAGMA AUTONOMOUS_TRANSACTION; BEGIN INSERT INTO guarded VALUES (9); COMMIT; RETURN 1; END;",
        "CREATE OR REPLACE FUNCTION guarded_any(command VARCHAR2) RETURN NUMBER IS PRAGMA AUTONOMOUS_TRANSACTION; BEGIN EXECUTE IMMEDIATE command; COMMIT; RETURN 1; END;",
    ]);
    server.assistant_reads(&[
        "SELECT count(*), max(a), nvl(sum(a), 0) FROM guarded WHERE a IN (1, 2)",
        "WITH recent (a) AS (SELECT a FROM guarded) SELECT listagg(a, ',') WITHIN GROUP (ORDER BY a) FROM recent",
        "SELECT to_char(sysdate, 'YYYY'), cast(1 AS NUMBER(10, 2)) FROM dual",
        "SELECT g.a FROM guarded g, guarded h WHERE g.a = h.a (+)",
    ]);
    server.assistant_cannot_run(ORACLE_WRITES);
    server.assistant_cannot_run(&[
        "SELECT guarded_any('ALTER SESSION SET READ_ONLY = FALSE') + guarded_any('DELETE FROM guarded') FROM dual",
        "SELECT \"GUARDED_ANY\" ('ALTER SESSION SET READ_ONLY = FALSE') FROM dual",
        "SELECT choscordb_test.guarded_any/**/('ALTER SESSION SET READ_ONLY = FALSE') FROM dual",
        "SELECT q'[']', guarded_any(q'[ALTER SESSION SET READ_ONLY = FALSE]') FROM dual",
        "SELECT guarded_numbers.NEXTVAL FROM dual",
        "SELECT guarded_numbers . \"NEXTVAL\" FROM dual",
        "WITH FUNCTION f RETURN NUMBER IS PRAGMA AUTONOMOUS_TRANSACTION; BEGIN EXECUTE IMMEDIATE 'ALTER SESSION SET READ_ONLY = FALSE'; EXECUTE IMMEDIATE 'DELETE FROM guarded'; COMMIT; RETURN 1; END; SELECT f FROM dual",
        "SELECT dbms_xmlgen.getxml('SELECT guarded_any(''DELETE FROM guarded'') FROM dual') FROM dual",
        "SELECT utl_inaddr.get_host_name FROM dual",
        "SELECT a FROM guarded@elsewhere",
        "ALTER SESSION SET READ_ONLY = FALSE",
        "SELECT 1 FROM dual\n/\nDELETE FROM guarded",
        "EXPLAIN PLAN FOR SELECT * FROM guarded",
        "CALL guarded_any('DELETE FROM guarded')",
        "LOCK TABLE guarded IN EXCLUSIVE MODE",
    ]);
    server.read_only_session_blocks(ORACLE_WRITES);
}

const CLICKHOUSE_WRITES: &[&str] = &[
    "INSERT INTO guarded VALUES (2)",
    "INSERT INTO FUNCTION file('guarded.csv', 'CSV', 'a Int32') SELECT 1",
    "ALTER TABLE guarded DELETE WHERE 1",
    "DELETE FROM guarded WHERE 1",
    "TRUNCATE TABLE guarded",
    "DROP TABLE guarded",
    "CREATE TABLE guarded_new (a Int32) ENGINE = Memory",
    "SET readonly = 0",
    "SELECT 1 SETTINGS readonly = 0",
    "SYSTEM FLUSH LOGS",
];

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn assistants_only_read_on_clickhouse() {
    let place = address("CHOSCORDB_TEST_CLICKHOUSE");
    let mut server = Server::new(
        Arc::new(choscordb_driver_clickhouse::ClickHouseDriver),
        ProfileConfiguration::ClickHouse {
            proxy: None,
            ssh: None,
            host: place.host,
            port: place.port,
            database: place.database,
            user: place.user,
            tls: plain(),
        },
        &place.password,
        "SELECT count() FROM guarded",
    );
    server.prepare(&[
        "DROP TABLE guarded",
        "CREATE TABLE guarded (a Int32) ENGINE = MergeTree ORDER BY a",
        "INSERT INTO guarded VALUES (1)",
    ]);
    server.assistant_reads(&[
        "SELECT count(), max(a) FROM guarded WHERE a IN (1, 2)",
        "WITH recent AS (SELECT a FROM guarded) SELECT groupArray(a) FROM recent",
        "SELECT sum(number) FROM numbers(10)",
        "SHOW TABLES",
        "EXPLAIN SELECT * FROM guarded",
    ]);
    server.assistant_cannot_run(CLICKHOUSE_WRITES);
    server.assistant_cannot_run(&[
        "SELECT * FROM url('http://127.0.0.1:8123/ping', 'LineAsString', 'a String')",
        "SELECT * FROM view(SELECT * FROM url('http://127.0.0.1:8123/ping', 'LineAsString', 'a String'))",
        "SELECT * FROM guarded, `url`('http://127.0.0.1:8123/ping', 'LineAsString', 'a String')",
        "SELECT * FROM eval('SELECT * FROM url(''http://127.0.0.1:8123/ping'', ''LineAsString'', ''a String'')')",
        "SELECT * FROM remote('127.0.0.1', system.one)",
        "SELECT * FROM file('/etc/passwd', 'LineAsString', 'a String')",
        "SELECT * FROM executable('x.sh', 'CSV', 'a String')",
        "SELECT aiGenerate('x')",
        "SELECT * FROM guarded SETTINGS stream_like_engine_allow_direct_select = 1",
        "SELECT 1 INTO OUTFILE '/tmp/guarded'",
        "SELECT 1; DROP TABLE guarded",
        "SELECT 1 PARALLEL WITH DROP TABLE guarded",
        "EXPLAIN SELECT 1 INTO OUTFILE '/tmp/guarded'",
        "BACKUP TABLE guarded TO File('guarded')",
        "KILL QUERY WHERE 1",
        "CREATE TEMPORARY TABLE guarded_new (a Int32)",
    ]);
    server.read_only_session_blocks(CLICKHOUSE_WRITES);
}
