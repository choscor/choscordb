#!/usr/bin/env python3

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import urllib.request

from network_matrix import (
    MANIFEST_VARIABLE,
    ROOT,
    TRUSTED_VARIABLE,
    Certificates,
    image_name,
    run,
)


IMAGE = "gvenzl/oracle-free:slim@sha256:48a3d9db7fa7c2a2fdbdf5fff7502c93e807349a2d625718fe61668cc3daa844"
WALLET_TOOL = (
    "https://repo1.maven.org/maven2/com/oracle/database/security/oraclepki/"
    "23.26.4.0.0/oraclepki-23.26.4.0.0.jar"
)
WALLET_TOOL_SHA256 = "d84b0dbb6880b1eef71f9271ce245b76e4d1df36baa72daf10f1bf1d490c8ae4"
PASSWORD = "Choscordb-test-1"
SERVICE = "FREEPDB1"
USER = "matrix"
READY_LOG = "DATABASE IS READY TO USE"
READY_SECONDS = 300
EXPIRY_SECONDS = 60
PORTS = {"plain": 1521, "ssl": 2484, "expired": 2485}
CLIENT_LIBRARIES = (
    "libclntsh.so.23.1",
    "libclntshcore.so.23.1",
    "libnnz.so",
    "fips.so",
    "legacy.so",
)
CLIENT_DATA = ("nls", "oracore/zoneinfo", "network/mesg", "rdbms/mesg")


def wallet_location(path):
    return (
        "SSL_CLIENT_AUTHENTICATION = FALSE\n"
        f"WALLET_LOCATION = (SOURCE=(METHOD=FILE)(METHOD_DATA=(DIRECTORY={path})))\n"
    )


def listener(name, addresses):
    entries = "".join(f"(DESCRIPTION=(ADDRESS={address}))" for address in addresses)
    return f"{name} = (DESCRIPTION_LIST={entries})\n"


class Wallets:
    def __init__(self, directory):
        self.directory = directory / "wallets"
        self.directory.mkdir()
        self.tool = directory / "oraclepki.jar"
        with urllib.request.urlopen(WALLET_TOOL, timeout=60) as response:
            content = response.read()
        digest = hashlib.sha256(content).hexdigest()
        if digest != WALLET_TOOL_SHA256:
            raise RuntimeError(f"The wallet tool has the digest {digest}")
        self.tool.write_bytes(content)

    def orapki(self, *arguments):
        run(
            *("java", "-cp", self.tool, "oracle.security.pki.textui.OraclePKITextUI"),
            *("wallet", *arguments, "-pwd", PASSWORD),
        )

    def create(self, name, authority, identity=None):
        wallet = self.directory / name
        self.orapki("create", "-wallet", wallet, "-auto_login")
        self.orapki("add", "-wallet", wallet, "-trusted_cert", "-cert", authority)
        if identity:
            certificate, key = identity
            bundle = self.directory / f"{name}.p12"
            run(
                *("openssl", "pkcs12", "-export", "-in", certificate, "-inkey", key),
                *("-certfile", authority, "-out", bundle),
                *("-passout", f"pass:{PASSWORD}"),
            )
            self.orapki(
                *("import_pkcs12", "-wallet", wallet),
                *("-pkcs12file", bundle, "-pkcs12pwd", PASSWORD),
            )
        for path in [wallet, *wallet.iterdir()]:
            path.chmod(0o755)
        return wallet


class OracleServer:
    def __init__(self, directory, mirror):
        self.directory = directory
        self.image = image_name(IMAGE, mirror)
        self.container = f"choscordb-network-oracle-{os.getpid()}"
        self.home = ""

    def shell(self, script):
        return run("docker", "exec", self.container, "bash", "-ec", script)

    def start(self):
        publish = [
            argument
            for port in PORTS.values()
            for argument in ("--publish", f"127.0.0.1::{port}")
        ]
        run(
            *("docker", "run", "--detach", "--name", self.container, *publish),
            *("--volume", f"{self.directory}:/fixture:ro"),
            *("--env", f"ORACLE_PASSWORD={PASSWORD}", "--env", f"APP_USER={USER}"),
            *("--env", f"APP_USER_PASSWORD={PASSWORD}", self.image),
        )
        self.home = self.shell("echo $ORACLE_HOME").strip()

    def wait(self):
        deadline = time.monotonic() + READY_SECONDS
        while True:
            logs = subprocess.run(
                ["docker", "logs", self.container],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
            ).stdout
            if READY_LOG in logs:
                return
            if time.monotonic() >= deadline:
                raise RuntimeError(f"Oracle did not start: {logs[-2000:]}")
            time.sleep(1)

    def serve_ssl(self):
        admin = f"{self.home}/network/admin"
        main = listener(
            "LISTENER",
            [
                "(PROTOCOL=IPC)(KEY=EXTPROC_FOR_FREE)",
                f"(PROTOCOL=TCP)(HOST=)(PORT={PORTS['plain']})",
                f"(PROTOCOL=TCPS)(HOST=)(PORT={PORTS['ssl']})",
            ],
        )
        expired = listener(
            "EXPIRED", [f"(PROTOCOL=TCPS)(HOST=)(PORT={PORTS['expired']})"]
        )
        trust = wallet_location("/tmp/wallets/server")
        self.shell(
            "mkdir /tmp/wallets /tmp/expired\n"
            "cp -r /fixture/wallets/server /fixture/wallets/expired /tmp/wallets\n"
            f"cat > {admin}/listener.ora <<'E'\n"
            f"{main}DEFAULT_SERVICE_LISTENER = FREE\n{trust}E\n"
            f"cat >> {admin}/sqlnet.ora <<'E'\n{trust}E\n"
            "cat > /tmp/expired/listener.ora <<'E'\n"
            f"{expired}{wallet_location('/tmp/wallets/expired')}E\n"
            "lsnrctl stop\nlsnrctl start\n"
            "TNS_ADMIN=/tmp/expired lsnrctl start EXPIRED\n"
            'echo "alter system register;" | sqlplus -s / as sysdba\n'
        )
        deadline = time.monotonic() + 30
        while SERVICE.lower() not in self.shell("lsnrctl status").lower():
            if time.monotonic() >= deadline:
                raise RuntimeError("The Oracle service did not register")
            time.sleep(0.5)

    def copy_client(self):
        home = self.directory / "client"
        library = home / "lib"
        library.mkdir(parents=True)
        for name in CLIENT_LIBRARIES:
            run(
                *("docker", "cp", "--follow-link"),
                *(f"{self.container}:{self.home}/lib/{name}", library / name),
            )
        for name in CLIENT_DATA:
            target = home / name
            target.parent.mkdir(parents=True, exist_ok=True)
            run("docker", "cp", f"{self.container}:{self.home}/{name}", target)
        (library / "libclntsh.so").symlink_to("libclntsh.so.23.1")
        run(
            *("docker", "cp", "--follow-link"),
            *(f"{self.container}:/lib64/libaio.so.1", library / "libaio.so.1"),
        )
        return home

    def ports(self):
        return {
            name: int(
                run("docker", "port", self.container, str(port))
                .splitlines()[0]
                .rsplit(":", 1)[1]
            )
            for name, port in PORTS.items()
        }

    def remove(self):
        subprocess.run(
            ["docker", "rm", "--force", "--volumes", self.container],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )


def run_tests(directory, server, home, wallets):
    path = directory / "manifest.json"
    path.write_text(
        json.dumps(
            {
                "service": SERVICE,
                "user": USER,
                "password": PASSWORD,
                "ports": server.ports(),
            }
        )
    )
    results = []
    for name, variables in (("trusted", {TRUSTED_VARIABLE: "1"}), ("other", {})):
        admin = directory / f"admin-{name}"
        admin.mkdir()
        (admin / "sqlnet.ora").write_text(wallet_location(wallets[name]))
        environment = {
            key: value for key, value in os.environ.items() if key != TRUSTED_VARIABLE
        } | {
            MANIFEST_VARIABLE: str(path),
            "ORACLE_HOME": str(home),
            "LD_LIBRARY_PATH": str(home / "lib"),
            "TNS_ADMIN": str(admin),
            **variables,
        }
        command = [
            *("cargo", "test", "-p", "choscordb-core", "--locked"),
            *("--test", "oracle_ssl", "--", "--include-ignored", "--nocapture"),
        ]
        results.append(subprocess.run(command, cwd=ROOT, env=environment).returncode)
    return max(results)


def main():
    parser = argparse.ArgumentParser(
        description="Test each SSL mode of the Oracle driver against a real TCPS listener."
    )
    parser.add_argument("--mirror", default="", help="Docker Hub mirror host")
    arguments = parser.parse_args()
    for tool in ("docker", "openssl", "cargo", "java"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    with tempfile.TemporaryDirectory(prefix="choscordb-oracle-") as temporary:
        directory = Path(temporary)
        directory.chmod(0o755)
        server = OracleServer(directory, arguments.mirror)
        try:
            certificates = Certificates.create(directory)
            trusted = certificates.trusted
            expiry = datetime.now(timezone.utc) + timedelta(seconds=EXPIRY_SECONDS)
            brief = trusted.issue(
                *("brief", "localhost", "serverAuth", ["DNS:localhost"]),
                expiry=expiry,
            )
            store = Wallets(directory)
            identity = tuple(
                trusted.directory / f"server.{suffix}" for suffix in ("crt", "key")
            )
            store.create("server", trusted.certificate, identity)
            store.create("expired", trusted.certificate, brief)
            wallets = {
                "trusted": store.create("trusted", trusted.certificate),
                "other": store.create("other", certificates.other.certificate),
            }
            server.start()
            server.wait()
            server.serve_ssl()
            home = server.copy_client()
            remaining = (expiry - datetime.now(timezone.utc)).total_seconds()
            time.sleep(max(0, remaining + 2))
            return run_tests(directory, server, home, wallets)
        finally:
            server.remove()


if __name__ == "__main__":
    raise SystemExit(main())
