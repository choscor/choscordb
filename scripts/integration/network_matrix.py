#!/usr/bin/env python3

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
import json
import os
from pathlib import Path
import pwd
import shutil
import socket
import subprocess
import tempfile
import time
import uuid


ROOT = Path(__file__).resolve().parents[2]
PASSWORD = "Choscordb_test1"
KEY_PASSWORD = "fixture-key-password"
CERTIFICATE_USER = "tls_client"
BATCH = 6
READY_SECONDS = 120
MANIFEST_VARIABLE = "CHOSCORDB_NETWORK_MATRIX"
TRUSTED_VARIABLE = "CHOSCORDB_NETWORK_MATRIX_TRUSTED"
MOUNT = "/fixture"
CA_CONFIG = """[ca]
default_ca = fixture
[fixture]
new_certs_dir = issued
database = index.txt
serial = serial
default_md = sha256
policy = any
unique_subject = no
copy_extensions = copy
[any]
commonName = supplied
"""


def run(*arguments, **options):
    result = subprocess.run(
        [str(argument) for argument in arguments],
        text=True,
        capture_output=True,
        **options,
    )
    if result.returncode:
        raise RuntimeError(
            f"{' '.join(map(str, arguments))} failed: {result.stderr.strip()}"
        )
    return result.stdout


class Authority:
    def __init__(self, directory, name):
        self.directory = directory / name
        (self.directory / "issued").mkdir(parents=True)
        (self.directory / "index.txt").write_text("")
        (self.directory / "serial").write_text("1000\n")
        (self.directory / "ca.cnf").write_text(CA_CONFIG)
        self.certificate = self.directory / "ca.crt"
        self.key = self.directory / "ca.key"
        run(
            *("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes"),
            *("-days", "2", "-subj", f"/CN=ChoscorDB disposable {name}"),
            *("-addext", "basicConstraints=critical,CA:TRUE"),
            *("-addext", "keyUsage=critical,keyCertSign,cRLSign"),
            *("-keyout", self.key, "-out", self.certificate),
        )

    def issue(self, name, common_name, usage, names=(), expired=False, expiry=None):
        certificate = self.directory / f"{name}.crt"
        key = self.directory / f"{name}.key"
        request = self.directory / f"{name}.csr"
        extensions = self.directory / f"{name}.cnf"
        lines = [
            "basicConstraints=critical,CA:FALSE",
            "keyUsage=critical,digitalSignature,keyEncipherment",
            f"extendedKeyUsage={usage}",
        ]
        if names:
            lines.append("subjectAltName=" + ",".join(names))
        extensions.write_text("\n".join(lines) + "\n")
        run(
            *("openssl", "req", "-new", "-newkey", "rsa:2048", "-nodes"),
            *("-subj", f"/CN={common_name}", "-keyout", key, "-out", request),
        )
        dates = (
            ("-startdate", "20200101000000Z", "-enddate", "20200201000000Z")
            if expired
            else ("-enddate", expiry.strftime("%Y%m%d%H%M%SZ"))
            if expiry
            else ("-days", "2")
        )
        run(
            *("openssl", "ca", "-batch", "-notext", "-config", "ca.cnf"),
            *("-cert", self.certificate, "-keyfile", self.key),
            *("-in", request, "-out", certificate, "-extfile", extensions, *dates),
            cwd=self.directory,
        )
        for path in (certificate, key):
            path.chmod(0o644)
        return certificate, key


@dataclass(frozen=True)
class Certificates:
    trusted: Authority
    other: Authority

    @classmethod
    def create(cls, directory):
        trusted = Authority(directory, "trusted")
        other = Authority(directory, "other")
        trusted.issue("server", "localhost", "serverAuth", ["DNS:localhost"])
        trusted.issue(
            "address",
            "node",
            "serverAuth,clientAuth",
            ["DNS:localhost", "IP:127.0.0.1"],
        )
        trusted.issue(
            "expired", "localhost", "serverAuth", ["DNS:localhost"], expired=True
        )
        trusted.issue("client", CERTIFICATE_USER, "clientAuth")
        trusted.issue("root", "root", "clientAuth")
        other.issue("client", CERTIFICATE_USER, "clientAuth")
        run(
            *("openssl", "pkcs8", "-topk8", "-v2", "aes-256-cbc"),
            *("-in", trusted.directory / "client.key"),
            *("-out", trusted.directory / "client-encrypted.key"),
            *("-passout", f"pass:{KEY_PASSWORD}"),
        )
        return cls(trusted, other)

    def manifest(self):
        client = self.trusted.directory
        return {
            "ca": str(self.trusted.certificate),
            "other_ca": str(self.other.certificate),
            "client_certificate": str(client / "client.crt"),
            "client_key": str(client / "client.key"),
            "client_encrypted_key": str(client / "client-encrypted.key"),
            "client_key_password": KEY_PASSWORD,
            "other_client_certificate": str(self.other.directory / "client.crt"),
            "other_client_key": str(self.other.directory / "client.key"),
        }


@dataclass(frozen=True)
class Product:
    name: str
    driver: str
    image: str
    port: int
    user: str
    database: str
    command: object
    encrypted_sql: str
    ready: object = ()
    variants: tuple = ("ssl", "expired", "plain")
    environment: dict = field(default_factory=dict)
    prepare: object = None
    setup: object = None
    options: tuple = ()
    ready_log: str = ""
    client_certificates: bool = False
    password: str = PASSWORD
    system_trust: bool = False
    certificate: str = "server"
    requires_ssl: bool = False


def postgres_command(variant):
    copy = (
        "install -d -o postgres /certs && "
        f"install -o postgres -m 600 {MOUNT}/server.key {MOUNT}/server.crt {MOUNT}/ca.crt {MOUNT}/pg_hba.conf /certs && "
    )
    settings = "-c hba_file=/certs/pg_hba.conf"
    if variant != "plain":
        settings += (
            " -c ssl=on -c ssl_cert_file=/certs/server.crt"
            " -c ssl_key_file=/certs/server.key -c ssl_ca_file=/certs/ca.crt"
        )
    return [
        "bash",
        "-c",
        f"{copy} exec docker-entrypoint.sh postgres {settings}",
    ]


def prepare_postgres(files, variant):
    certificate_rule = (
        "" if variant == "plain" else f"hostssl all {CERTIFICATE_USER} all cert\n"
    )
    (files / "pg_hba.conf").write_text(
        f"local all all trust\n{certificate_rule}host all all all scram-sha-256\n"
    )


def mysql_command(variant):
    if variant == "plain":
        return ["--tls-version="]
    return [f"--ssl-ca={MOUNT}/ca.crt", *mysql_server_files()]


def mysql_server_files():
    return [f"--ssl-cert={MOUNT}/server.crt", f"--ssl-key={MOUNT}/server.key"]


def mariadb_command(variant):
    if variant == "plain":
        return ["--skip-ssl"]
    return mysql_command(variant)


def prepare_tidb(files, variant):
    security = (
        ""
        if variant == "plain"
        else (
            f'[security]\nssl-ca = "{MOUNT}/ca.crt"\nssl-cert = "{MOUNT}/server.crt"\n'
            f'ssl-key = "{MOUNT}/server.key"\n'
        )
    )
    (files / "tidb.toml").write_text(security)


def prepare_sqlserver(files, _variant):
    (files / "mssql.conf").write_text(
        f"[network]\ntlscert = {MOUNT}/server.crt\ntlskey = {MOUNT}/server.key\n"
        "tlsprotocols = 1.2\n"
    )


def sqlserver_command(_variant):
    return [
        "bash",
        "-c",
        f"cp {MOUNT}/mssql.conf /var/opt/mssql/mssql.conf && "
        "exec /opt/mssql/bin/sqlservr",
    ]


def clickhouse_command(variant):
    if variant == "plain":
        return []
    return [
        "--",
        "--http_port=8124",
        "--https_port=8123",
        f"--openSSL.server.certificateFile={MOUNT}/server.crt",
        f"--openSSL.server.privateKeyFile={MOUNT}/server.key",
        "--openSSL.server.verificationMode=none",
    ]


def prepare_joined_certificate(files, variant):
    if variant != "plain":
        (files / "server.pem").write_text(
            (files / "server.crt").read_text() + (files / "server.key").read_text()
        )


def mongodb_command(variant):
    if variant == "plain":
        return []
    return [
        "mongod",
        "--tlsMode=requireTLS",
        f"--tlsCertificateKeyFile={MOUNT}/server.pem",
        f"--tlsCAFile={MOUNT}/ca.crt",
        "--tlsAllowConnectionsWithoutCertificates",
    ]


def mongodb_ready(variant):
    tls = "" if variant == "plain" else "--tls --tlsAllowInvalidCertificates "
    return [
        "bash",
        "-c",
        '[ "$(cat /proc/1/comm)" = mongod ] && mongosh --quiet '
        f"{tls}-u matrix_user -p {PASSWORD} --eval 'db.runCommand({{ ping: 1 }})'",
    ]


def cassandra_command(variant):
    changes = ["s/^authenticator: .*/authenticator: PasswordAuthenticator/"]
    if variant != "plain":
        factory = "org.apache.cassandra.security.PEMBasedSslContextFactory"
        changes += [
            "/^client_encryption_options:/,/keystore:/{"
            "s/enabled: false/enabled: true/;"
            f"s#keystore: .*#keystore: {MOUNT}/server.pem#}}",
            "s/^client_encryption_options:/&\\n  ssl_context_factory:"
            f"\\n    class_name: {factory}/",
        ]
    edits = " ".join(f"-e '{change}'" for change in changes)
    return [
        "bash",
        "-c",
        f"sed -i {edits} /etc/cassandra/cassandra.yaml && "
        "exec docker-entrypoint.sh cassandra -f",
    ]


def prepare_scylla(files, variant):
    digest = (
        "$6$choscordb$wVSSE4ZVpqlInh382RyvvRlPkx5llw35Re/3v1f"
        "gn5XogiLGP3W6JPgsXGRrYxNE/iPK/ux/BSbfq9p3oB/Rc0"
    )
    lines = [
        "auth_superuser_name: cassandra",
        f"auth_superuser_salted_password: '{digest}'",
    ]
    if variant != "plain":
        lines += [
            "client_encryption_options:",
            "  enabled: true",
            f"  certificate: {MOUNT}/server.crt",
            f"  keyfile: {MOUNT}/server.key",
        ]
    (files / "scylla.yaml").write_text("\n".join(lines) + "\n")


def scylla_command(_variant):
    return [
        "-c",
        f"cat {MOUNT}/scylla.yaml >> /etc/scylla/scylla.yaml; "
        "exec /docker-entrypoint.py --smp 1 --memory 512M --overprovisioned 1"
        " --developer-mode 1 --authenticator PasswordAuthenticator",
    ]


def cqlsh(variant, script):
    tls = "" if variant == "plain" else "SSL_VALIDATE=false "
    ssl = "" if variant == "plain" else "--ssl "
    login = '-u cassandra -p cassandra "$(hostname -i)"'
    return ("bash", "-c", f"({script}) | {tls}cqlsh {ssl}{login}")


def cql_ready(variant):
    return cqlsh(variant, "echo 'DESCRIBE KEYSPACES;'")


def cql_fixture(variant):
    rows = (
        "for i in $(seq {rows}); do echo "
        "\"INSERT INTO fixture.{table} (i, text) VALUES ($i, '$text');\"; done; "
    )
    text = "text=$(head -c {size} /dev/zero | tr '\\0' x); "
    create = (
        "CREATE KEYSPACE fixture WITH replication = "
        "{'class': 'NetworkTopologyStrategy', 'datacenter1': 1}; "
        "CREATE TABLE fixture.wide (i int PRIMARY KEY, text text); "
        "CREATE TABLE fixture.long (i int PRIMARY KEY, text text);"
    )
    return cqlsh(
        variant,
        f'echo "{create}"; '
        + text.format(size=400)
        + rows.format(rows=90, table="wide")
        + text.format(size=100_000)
        + rows.format(rows=40, table="long"),
    )


def influxdb_command(variant):
    certificate = "/tmp/server.pem"
    secure = (
        ""
        if variant == "plain"
        else f"install -m 600 {MOUNT}/server.pem {certificate}; "
        "export INFLUXDB_HTTP_HTTPS_ENABLED=true "
        f"INFLUXDB_HTTP_HTTPS_CERTIFICATE={certificate}; "
    )
    return ["bash", "-c", f"{secure}exec /entrypoint.sh influxd"]


def http_request(variant, script, user, request):
    scheme = "http" if variant == "plain" else "https"
    curl = "curl --insecure --silent --show-error --fail --output /dev/null"
    login = f"--user {user}:{PASSWORD}"
    return ("bash", "-c", f"{script}{curl} {login} {scheme}://127.0.0.1:{request}")


def influxdb_ready(variant):
    return http_request(variant, "", "matrix_user", "8086/query?q=SHOW+DATABASES")


def influxdb_fixture(variant):
    points = (
        "text=$(head -c {size} /dev/zero | tr '\\0' x); for i in $(seq {rows}); do "
        'echo "{name} text=\\"$text\\" $i"; done; '
    )
    script = (
        f"({points.format(size=400, rows=90, name='wide')}"
        f"{points.format(size=60_000, rows=60, name='long')}) | "
    )
    return http_request(
        variant, script, "matrix_user", "8086/write?db=fixture --data-binary @-"
    )


def prepare_elasticsearch(files, _variant):
    (files / "server.key").chmod(0o644)


def elasticsearch_command(variant):
    config = "/usr/share/elasticsearch/config"
    setting = "xpack.security.http.ssl"
    secure = (
        f"exec env {setting}.enabled=false"
        if variant == "plain"
        else f"cp {MOUNT}/server.crt {MOUNT}/server.key {config}; "
        f"exec env {setting}.enabled=true "
        f"{setting}.certificate={config}/server.crt {setting}.key={config}/server.key"
    )
    return ["bash", "-c", f"{secure} /usr/local/bin/docker-entrypoint.sh eswrapper"]


def elasticsearch_ready(variant):
    return http_request(
        variant, "", "elastic", "9200/_cluster/health?wait_for_status=yellow"
    )


def elasticsearch_fixture(variant):
    documents = (
        "text=$(head -c {size} /dev/zero | tr '\\0' x); for i in $(seq {rows}); do "
        'printf \'{{"index":{{"_index":"{name}"}}}}\\n{{"i":%s,"text":"%s"}}\\n\' '
        '"$i" "$text"; done; '
    )
    script = (
        f"({documents.format(size=400, rows=90, name='wide')}"
        f"{documents.format(size=60_000, rows=60, name='long')}) | "
    )
    return http_request(
        variant,
        script,
        "elastic",
        "9200/_bulk?refresh=true -H 'Content-Type: application/x-ndjson' --data-binary @-",
    )


def key_value_command(server):
    def command(variant):
        tls = (
            *("--port", "0", "--tls-port", "6379", "--tls-auth-clients", "no"),
            *("--tls-cert-file", f"{MOUNT}/server.crt"),
            *("--tls-key-file", f"{MOUNT}/server.key"),
            *("--tls-ca-cert-file", f"{MOUNT}/ca.crt"),
        )
        return [
            server,
            *(() if variant == "plain" else tls),
            *("--user", "matrix_user", "on", f">{PASSWORD}", "~*", "&*", "+@all"),
            *("--user", "default", "off"),
        ]

    return command


def sqlserver_sql(sql):
    return (
        *("/opt/mssql-tools18/bin/sqlcmd", "-b", "-C", "-Slocalhost", "-Usa"),
        *(f"-P{PASSWORD}", "-Q", sql),
    )


def prepare_cockroach(files, variant):
    if variant == "plain":
        return
    for source, name in (
        ("ca.crt", "ca.crt"),
        ("server.crt", "node.crt"),
        ("server.key", "node.key"),
        ("root.crt", "client.root.crt"),
        ("root.key", "client.root.key"),
    ):
        directory = files / "certs"
        directory.mkdir(exist_ok=True)
        shutil.copy(files / source, directory / name)
        (directory / name).chmod(0o600)


def cockroach_command(variant):
    security = "--insecure" if variant == "plain" else f"--certs-dir={MOUNT}/certs"
    return ["start-single-node", security, "--store=type=mem,size=1GiB"]


def cockroach_sql(variant, sql):
    security = "--insecure" if variant == "plain" else f"--certs-dir={MOUNT}/certs"
    return ("./cockroach", "sql", security, "--host=localhost", "-e", sql)


def cockroach_users(variant):
    if variant == "plain":
        return "CREATE USER matrix"
    return f"CREATE USER matrix PASSWORD '{PASSWORD}'; CREATE USER {CERTIFICATE_USER}"


def yugabyte_command(variant):
    start = "exec bin/yugabyted start --background=false"
    if variant == "plain":
        return ["bash", "-c", start]
    certificates = "/tmp/certs"
    flags = (
        "use_client_to_server_encryption=true,"
        f"certs_for_client_dir={certificates},cert_node_filename=yugabytedb"
    )
    return [
        "bash",
        "-c",
        f"mkdir {certificates} && cp {MOUNT}/ca.crt {certificates} && "
        f"install -m 600 {MOUNT}/server.crt {certificates}/node.yugabytedb.crt && "
        f"install -m 600 {MOUNT}/server.key {certificates}/node.yugabytedb.key && "
        f"{start} --tserver_flags={flags}",
    ]


MYSQL_CERTIFICATE_USER = (
    f"CREATE USER '{CERTIFICATE_USER}'@'%' IDENTIFIED BY '{PASSWORD}' REQUIRE X509;"
)
MYSQL_CIPHER = "SHOW STATUS LIKE 'Ssl_cipher'"
POSTGRES_SSL = "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()"

PRODUCTS = (
    Product(
        name="postgres",
        driver="postgres",
        image="library/postgres:17@sha256:1b1eb5b6a5814539681da4115da7c68dba070af277f94e0a771b05d3b2ff4b3a",
        port=5432,
        user="postgres",
        database="postgres",
        command=postgres_command,
        prepare=prepare_postgres,
        environment={"POSTGRES_PASSWORD": PASSWORD},
        ready=(
            *("env", f"PGPASSWORD={PASSWORD}", "psql", "-h127.0.0.1"),
            *("-Upostgres", "-c", "SELECT 1"),
        ),
        setup=("psql", "-Upostgres", "-c", f"CREATE ROLE {CERTIFICATE_USER} LOGIN"),
        encrypted_sql=POSTGRES_SSL,
        client_certificates=True,
    ),
    Product(
        name="mysql",
        driver="mysql",
        image="library/mysql:8.4@sha256:40cbe63f35f4ebcf8261d4bf3eceabce8a7d0043fef38b36315206a0c91a60ea",
        port=3306,
        user="root",
        database="",
        command=mysql_command,
        environment={"MYSQL_ROOT_PASSWORD": PASSWORD},
        ready=(
            *("mysql", "--protocol=tcp", "--get-server-public-key"),
            *("-h127.0.0.1", "-uroot"),
            *(f"-p{PASSWORD}", "-e", "SELECT 1"),
        ),
        setup=("mysql", "-uroot", f"-p{PASSWORD}", "-e", MYSQL_CERTIFICATE_USER),
        encrypted_sql=MYSQL_CIPHER,
        client_certificates=True,
    ),
    Product(
        name="mariadb",
        driver="mariadb",
        image="library/mariadb:11.4@sha256:a106fece95d9c406df814614fb6c7922df0687a04b38810c794223e12758eca0",
        port=3306,
        user="root",
        database="",
        command=mariadb_command,
        environment={"MARIADB_ROOT_PASSWORD": PASSWORD},
        ready=(
            *("mariadb", "--skip-ssl", "--protocol=tcp", "-h127.0.0.1", "-uroot"),
            *(f"-p{PASSWORD}", "-e", "SELECT 1"),
        ),
        setup=(
            "mariadb",
            "--skip-ssl",
            "-uroot",
            f"-p{PASSWORD}",
            "-e",
            MYSQL_CERTIFICATE_USER,
        ),
        encrypted_sql=MYSQL_CIPHER,
        client_certificates=True,
    ),
    Product(
        name="sqlserver",
        driver="sqlserver",
        image="mcr.microsoft.com/mssql/server:2022-latest@sha256:aa8b3d8c1fcfbc2613c30c9f47df4cdb83cca7d1af3793809be23d9268dc8aff",
        port=1433,
        user="matrix_login",
        database="master",
        command=sqlserver_command,
        prepare=prepare_sqlserver,
        variants=("ssl", "expired"),
        environment={
            "ACCEPT_EULA": "Y",
            "MSSQL_PID": "Developer",
            "MSSQL_SA_PASSWORD": PASSWORD,
        },
        ready=sqlserver_sql("SELECT 1"),
        setup=sqlserver_sql(
            f"CREATE LOGIN matrix_login WITH PASSWORD = '{PASSWORD}'; "
            "ALTER SERVER ROLE sysadmin ADD MEMBER matrix_login"
        ),
        encrypted_sql=(
            "SELECT encrypt_option FROM sys.dm_exec_connections "
            "WHERE session_id = @@SPID"
        ),
        system_trust=True,
    ),
    Product(
        name="clickhouse",
        requires_ssl=True,
        driver="clickhouse",
        image="clickhouse/clickhouse-server:26.12@sha256:c52c6d004b4aa8e198b915b142604d6cd1f54a7507c8f506b8b22432b9c56507",
        port=8123,
        user="matrix_user",
        database="default",
        command=clickhouse_command,
        environment={
            "CLICKHOUSE_USER": "matrix_user",
            "CLICKHOUSE_PASSWORD": PASSWORD,
        },
        ready=(
            *("clickhouse-client", "--user", "matrix_user"),
            *("--password", PASSWORD, "--query", "SELECT 1"),
        ),
        encrypted_sql="",
    ),
    Product(
        name="mongodb",
        requires_ssl=True,
        driver="mongodb",
        image="mongo:8@sha256:34be06c7f5c32c92e765027e9a06b6dd7765906e724a809e3e988155695bf236",
        port=27017,
        user="matrix_user",
        database="test",
        command=mongodb_command,
        prepare=prepare_joined_certificate,
        variants=("ssl", "plain"),
        environment={
            "MONGO_INITDB_ROOT_USERNAME": "matrix_user",
            "MONGO_INITDB_ROOT_PASSWORD": PASSWORD,
        },
        ready=mongodb_ready,
        encrypted_sql="",
    ),
    Product(
        name="redis",
        requires_ssl=True,
        driver="redis",
        image="redis:8@sha256:1a83f8503a70bf0197c8a1dbf96a12ade5954714e9170955cc6e9159431b7a71",
        port=6379,
        user="matrix_user",
        database="0",
        command=key_value_command("redis-server"),
        variants=("ssl", "plain"),
        ready_log="Ready to accept connections",
        encrypted_sql="",
    ),
    Product(
        name="valkey",
        requires_ssl=True,
        driver="valkey",
        image="valkey/valkey:9@sha256:4f4df4329a2987d49cc51196136f523cbba2f8bd331cca23a7d85ca058e2d28d",
        port=6379,
        user="matrix_user",
        database="0",
        command=key_value_command("valkey-server"),
        variants=("ssl", "plain"),
        ready_log="Ready to accept connections",
        encrypted_sql="",
    ),
    Product(
        name="cassandra",
        requires_ssl=True,
        driver="cassandra",
        image="cassandra:5@sha256:f65a731d1f9cb554205ef5af05ee62b7607076b4b63e4606f52319e84b53db6f",
        port=9042,
        user="cassandra",
        password="cassandra",
        database="",
        command=cassandra_command,
        variants=("ssl", "plain"),
        prepare=prepare_joined_certificate,
        environment={"MAX_HEAP_SIZE": "512M", "HEAP_NEWSIZE": "100M"},
        ready=cql_ready,
        setup=cql_fixture,
        encrypted_sql="",
    ),
    Product(
        name="scylladb",
        requires_ssl=True,
        driver="scylladb",
        image="scylladb/scylla:2026.4.2@sha256:500bee6112c49bac6d5cd23b56bbd9edc6a9f389c3f41b8910563c8565876be5",
        port=9042,
        user="cassandra",
        password="cassandra",
        database="",
        command=scylla_command,
        prepare=prepare_scylla,
        variants=("ssl", "plain"),
        options=("--entrypoint", "bash"),
        ready=cql_ready,
        setup=cql_fixture,
        encrypted_sql="",
    ),
    Product(
        name="influxdb",
        requires_ssl=True,
        driver="influxdb",
        image="library/influxdb:1.12@sha256:1444e7fb9f73f41426cc8222ab8223382ff20f43487fa430ebbad39f0c582609",
        port=8086,
        user="matrix_user",
        database="fixture",
        command=influxdb_command,
        variants=("ssl", "plain"),
        prepare=prepare_joined_certificate,
        environment={
            "INFLUXDB_DB": "fixture",
            "INFLUXDB_HTTP_AUTH_ENABLED": "true",
            "INFLUXDB_ADMIN_USER": "matrix_user",
            "INFLUXDB_ADMIN_PASSWORD": PASSWORD,
        },
        ready=influxdb_ready,
        setup=influxdb_fixture,
        encrypted_sql="",
    ),
    Product(
        name="elasticsearch",
        requires_ssl=True,
        driver="elasticsearch",
        image="library/elasticsearch:9.2.3@sha256:f1eee5cad02476a967aa040406c38e6e176b9eea4e0b99e997dcf8079e8ca0c2",
        port=9200,
        user="elastic",
        database="",
        command=elasticsearch_command,
        variants=("ssl", "plain"),
        prepare=prepare_elasticsearch,
        environment={
            "discovery.type": "single-node",
            "cluster.routing.allocation.disk.threshold_enabled": "false",
            "ES_JAVA_OPTS": "-Xms512m -Xmx512m",
            "ELASTIC_PASSWORD": PASSWORD,
        },
        ready=elasticsearch_ready,
        setup=elasticsearch_fixture,
        encrypted_sql="",
    ),
    Product(
        name="cockroachdb",
        requires_ssl=True,
        driver="postgres",
        image="cockroachdb/cockroach:v26.4.3@sha256:e65ed42aecf4ff3090301a06c3bfcc1e7a079bc97878cefb844b7b811f40c764",
        port=26257,
        user="matrix",
        database="defaultdb",
        command=cockroach_command,
        prepare=prepare_cockroach,
        certificate="address",
        variants=("ssl", "plain"),
        ready=lambda variant: cockroach_sql(variant, "SELECT 1"),
        setup=lambda variant: cockroach_sql(variant, cockroach_users(variant)),
        encrypted_sql="",
        client_certificates=True,
    ),
    Product(
        name="yugabytedb",
        requires_ssl=True,
        driver="postgres",
        image="yugabytedb/yugabyte:2026.1.3.3-b0@sha256:5a7ac6780b76cc4953b5d1eabf9112c77d551a3eaf1af08742181c2e40919383",
        port=5433,
        user="yugabyte",
        password="yugabyte",
        database="yugabyte",
        command=yugabyte_command,
        variants=("ssl", "plain"),
        options=("--hostname", "yugabytedb"),
        ready=("bin/ysqlsh", "-hyugabytedb", "-c", "SELECT 1"),
        encrypted_sql=POSTGRES_SSL,
    ),
    Product(
        name="tidb",
        driver="mysql",
        image="pingcap/tidb:v8.5.0@sha256:490861bd4a2fa643dbe76b77ffecafcad66e6a42774e580b82f4ec2429a80e57",
        port=4000,
        user="root",
        password="",
        database="",
        command=lambda _variant: [f"--config={MOUNT}/tidb.toml", "--store=unistore"],
        prepare=prepare_tidb,
        variants=("ssl", "plain"),
        ready_log="server is running MySQL protocol",
        encrypted_sql=MYSQL_CIPHER,
    ),
)


class Server:
    def __init__(self, product, variant, directory, certificates, mirror):
        self.product = product
        self.variant = variant
        self.certificates = certificates
        self.image = image_name(product.image, mirror)
        self.files = directory / f"{product.name}-{variant}"
        self.container = f"choscordb-network-{product.name}-{uuid.uuid4().hex[:10]}"
        self.port = 0
        self.last_error = None

    def start(self):
        product = self.product
        trusted = self.certificates.trusted.directory
        name = "expired" if self.variant == "expired" else product.certificate
        self.files.mkdir()
        for source, target in (
            ("ca.crt", "ca.crt"),
            (f"{name}.crt", "server.crt"),
            (f"{name}.key", "server.key"),
            ("root.crt", "root.crt"),
            ("root.key", "root.key"),
        ):
            shutil.copy(trusted / source, self.files / target)
        if product.prepare:
            product.prepare(self.files, self.variant)
        environment = [
            argument
            for name, value in product.environment.items()
            for argument in ("--env", f"{name}={value}")
        ]
        run(
            *("docker", "run", "--detach", "--name", self.container),
            *("--publish", f"127.0.0.1::{product.port}"),
            *("--volume", f"{self.files}:{MOUNT}", *environment, *product.options),
            *(self.image, *product.command(self.variant)),
        )
        self.wait()
        if product.setup:
            self.execute(product.setup)
        published = run("docker", "port", self.container, str(product.port))
        self.port = int(published.splitlines()[0].rsplit(":", 1)[1])

    def arguments(self, command):
        return command(self.variant) if callable(command) else command

    def execute(self, command):
        run("docker", "exec", self.container, *self.arguments(command))

    def is_ready(self):
        if self.product.ready_log:
            logs = subprocess.run(
                ["docker", "logs", self.container],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
            )
            return self.product.ready_log in logs.stdout
        try:
            self.execute(self.product.ready)
        except RuntimeError as error:
            self.last_error = error
            return False
        return True

    def wait(self):
        deadline = time.monotonic() + READY_SECONDS
        while not self.is_ready():
            state = run(
                *("docker", "inspect", "--format", "{{.State.Running}}"),
                self.container,
            )
            if state.strip() != "true" or time.monotonic() >= deadline:
                raise RuntimeError(
                    f"{self.product.name} ({self.variant}) did not start: {self.last_error}"
                )
            time.sleep(1)

    def logs(self):
        return subprocess.run(
            ["docker", "logs", "--tail", "12", self.container],
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        ).stdout

    def remove(self):
        subprocess.run(
            ["docker", "rm", "--force", "--volumes", self.container],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )


class SshServer:
    def __init__(self, directory):
        self.directory = directory / "ssh"
        self.process = None
        self.port = 0

    def start(self):
        program = shutil.which("sshd", path=f"{os.environ['PATH']}:/usr/sbin")
        if not program:
            raise RuntimeError("sshd is required: apt-get install openssh-server")
        self.directory.mkdir()
        self.directory.chmod(0o700)
        for name in ("host", "other_host", "identity", "other_identity"):
            path = self.directory / name
            run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", path)
        shutil.copy(self.directory / "identity.pub", self.directory / "authorized_keys")
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.port = probe.getsockname()[1]
        configuration = self.directory / "sshd_config"
        configuration.write_text(
            f"Port {self.port}\n"
            "ListenAddress 127.0.0.1\n"
            f"HostKey {self.directory}/host\n"
            f"AuthorizedKeysFile {self.directory}/authorized_keys\n"
            "StrictModes no\n"
            "PasswordAuthentication no\n"
            "KbdInteractiveAuthentication no\n"
            "PermitRootLogin prohibit-password\n"
            "AllowTcpForwarding yes\n"
            "MaxStartups 200\n"
            "PidFile none\n"
        )
        if os.geteuid() == 0:
            Path("/run/sshd").mkdir(exist_ok=True)
        log = (self.directory / "sshd.log").open("w")
        self.process = subprocess.Popen(
            [program, "-D", "-e", "-f", str(configuration)],
            stdout=log,
            stderr=log,
        )
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and self.process.poll() is None:
            try:
                socket.create_connection(("127.0.0.1", self.port), 1).close()
                return
            except OSError:
                time.sleep(0.05)
        raise RuntimeError(
            f"sshd did not start: {(self.directory / 'sshd.log').read_text()}"
        )

    def manifest(self):
        return {
            "port": self.port,
            "user": pwd.getpwuid(os.geteuid()).pw_name,
            "identity": str(self.directory / "identity"),
            "other_identity": str(self.directory / "other_identity"),
            "host_key": (self.directory / "host.pub").read_text(),
            "other_host_key": (self.directory / "other_host.pub").read_text(),
        }

    def remove(self):
        if self.process:
            self.process.terminate()
            self.process.wait()


def image_name(image, mirror):
    return f"{mirror}/{image}" if mirror and image.count("/") == 1 else image


def manifest(servers, certificates, ssh):
    products = {}
    for server in servers:
        product = server.product
        entry = products.setdefault(
            product.name,
            {
                "driver": product.driver,
                "user": product.user,
                "password": product.password,
                "database": product.database,
                "encrypted_sql": product.encrypted_sql,
                "client_certificates": product.client_certificates,
                "certificate_user": CERTIFICATE_USER,
                "system_trust": product.system_trust,
                "login_always_encrypted": product.system_trust,
                "requires_ssl": product.requires_ssl,
                "certificate_names_address": product.certificate == "address",
                "ports": {},
            },
        )
        entry["ports"][server.variant] = server.port
    return {
        "certificates": certificates.manifest(),
        "products": products,
        "ssh": ssh.manifest(),
    }


def run_tests(servers, certificates, ssh):
    environment = {
        name: value
        for name, value in os.environ.items()
        if name not in ("SSL_CERT_FILE", "SSL_CERT_DIR", TRUSTED_VARIABLE)
    }
    environment[MANIFEST_VARIABLE] = json.dumps(manifest(servers, certificates, ssh))
    command = [
        *("cargo", "test", "-p", "choscordb-core", "--locked", "--no-fail-fast"),
        *("--test", "ssl_matrix", "--test", "network_faults"),
        *("--test", "ssh_tunnels"),
        *("--", "--include-ignored", "--test-threads=1", "--nocapture"),
    ]
    results = [subprocess.run(command, cwd=ROOT, env=environment).returncode]
    if any(server.product.system_trust for server in servers):
        trusted = dict(
            environment,
            SSL_CERT_FILE=str(certificates.trusted.certificate),
            **{TRUSTED_VARIABLE: "1"},
        )
        command[command.index("--test") : command.index("--")] = [
            *("--test", "ssl_matrix", "system_trust"),
        ]
        results.append(subprocess.run(command, cwd=ROOT, env=trusted).returncode)
    return max(results)


def run_batch(selected, mirror, hold):
    with tempfile.TemporaryDirectory(prefix="choscordb-network-") as temporary:
        directory = Path(temporary)
        directory.chmod(0o755)
        certificates = Certificates.create(directory)
        servers = [
            Server(product, variant, directory, certificates, mirror)
            for product in selected
            for variant in product.variants
        ]
        ssh = SshServer(directory)
        try:
            ssh.start()
            with ThreadPoolExecutor(len(servers)) as executor:
                started = [
                    (server, executor.submit(server.start)) for server in servers
                ]
            failures = [
                f"{server.product.name} ({server.variant}): {future.exception()}\n{server.logs()}"
                for server, future in started
                if future.exception()
            ]
            if failures:
                raise SystemExit("\n".join(failures))
            if hold:
                print("The servers run until you leave this shell.", flush=True)
                servers_for_tests = json.dumps(manifest(servers, certificates, ssh))
                subprocess.run(
                    [os.environ.get("SHELL", "sh")],
                    cwd=ROOT,
                    env=os.environ | {MANIFEST_VARIABLE: servers_for_tests},
                )
                return 0
            return run_tests(servers, certificates, ssh)
        finally:
            ssh.remove()
            with ThreadPoolExecutor(len(servers)) as executor:
                list(executor.map(Server.remove, servers))


def main():
    names = [product.name for product in PRODUCTS]
    parser = argparse.ArgumentParser(
        description="Test SSL, SSH and network faults of each driver against real servers."
    )
    parser.add_argument("products", nargs="*", metavar="product", help=", ".join(names))
    parser.add_argument("--mirror", default="", help="Docker Hub mirror host")
    parser.add_argument(
        "--hold",
        action="store_true",
        help="keep the servers, print the manifest path and wait for Enter",
    )
    arguments = parser.parse_args()
    unknown = set(arguments.products) - set(names)
    if unknown:
        parser.error(f"unknown products: {', '.join(sorted(unknown))}")
    for tool in ("docker", "openssl", "cargo", "ssh", "ssh-keygen", "ssh-keyscan"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    selected = [p for p in PRODUCTS if p.name in (arguments.products or names)]
    size = len(selected) if arguments.hold else BATCH
    return max(
        run_batch(selected[start : start + size], arguments.mirror, arguments.hold)
        for start in range(0, len(selected), size)
    )


if __name__ == "__main__":
    raise SystemExit(main())
