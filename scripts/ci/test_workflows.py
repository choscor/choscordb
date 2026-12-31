from pathlib import Path
import re
import unittest

import quality
import release_evidence


ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"


def yaml_block(text, key, indent=0):
    lines = text.splitlines()
    header = f"{' ' * indent}{key}:"
    start = next(index for index, line in enumerate(lines) if line == header)
    end = len(lines)
    for index in range(start + 1, len(lines)):
        line = lines[index]
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        current_indent = len(line) - len(line.lstrip())
        if current_indent <= indent:
            end = index
            break
    return "\n".join(lines[start:end])


def require_values(block, values):
    active = "\n".join(
        line.partition(" #")[0]
        for line in block.splitlines()
        if not line.lstrip().startswith("#")
    )
    for value in values:
        if value not in active:
            raise AssertionError(f"missing {value!r} from YAML block")


def validate_change_triggers(text):
    triggers = yaml_block(text, "on")
    require_values(
        triggers,
        ("pull_request:", "push:", "branches: [main, master]", "workflow_dispatch:"),
    )


FULL_SUITE_WORKFLOWS = (
    "ci.yml",
    "clickhouse-integration.yml",
    "mongodb-integration.yml",
    "redis-integration.yml",
    "cassandra-integration.yml",
    "influxdb-integration.yml",
    "elasticsearch-integration.yml",
    "dynamodb-integration.yml",
    "codeql.yml",
    "compatible-servers-integration.yml",
    "coverage.yml",
    "cross-platform-release.yml",
    "database-integration.yml",
    "duckdb-integration.yml",
    "linux.yml",
    "mutation.yml",
    "network-matrix.yml",
    "oracle-integration.yml",
    "performance.yml",
    "sqlserver-integration.yml",
    "windows.yml",
)


def validate_full_suite_trigger(text):
    pull_request = yaml_block(yaml_block(text, "on"), "pull_request", 2)
    lines = [line.strip() for line in pull_request.splitlines() if line.strip()]
    if lines != ["pull_request:", "branches: [main, master]"]:
        raise AssertionError(
            "the full suite must run on each pull request into main, without a path filter"
        )


def validate_linux(linux):
    validate_change_triggers(linux)
    if set(re.findall(r"(?m)^\s+runs-on:\s*(.+)$", linux)) != {"ubuntu-24.04"}:
        raise AssertionError("Linux checks must not wait for macOS or Windows runners")
    stages = []
    for command in re.findall(
        r"quality\.py((?:\s+[a-z]+(?:-[a-z]+)*(?=\s|$))+)", linux
    ):
        stages += [name for name in command.split() if name in quality.STAGES]
    missing = set(quality.FAST_STAGES) - set(stages) - {"rust-check"}
    if missing:
        raise AssertionError(f"Linux checks must run {sorted(missing)}")
    require_values(
        yaml_block(linux, "native", 2),
        ("postgres_fixture.py start", "quality.py native-build native-tests"),
    )
    require_values(
        yaml_block(linux, "gates", 2),
        (
            'commit_policy.py --base "origin/$BASE_REF"',
            "actions/dependency-review-action@",
            "fail-on-severity: high",
        ),
    )
    if re.search(r"run:[^\n]*\$\{\{\s*github\.(?:event|base_ref)", linux):
        raise AssertionError("pull request data must reach scripts through env")
    require_values(
        yaml_block(linux, "result", 2),
        (
            "needs: [gates, rust, native]",
            "if: always()",
            "toJSON(needs.*.result)",
            'all(. == "success")',
        ),
    )
    if re.search(r"continue-on-error|retry|rerun-failed", linux, re.IGNORECASE):
        raise AssertionError("Linux checks must block and must not retry")


def validate_performance(performance, linux, gate, load):
    validate_change_triggers(performance)
    require_values(
        yaml_block(performance, "engine", 2),
        ("quality.py performance-engine", " valgrind"),
    )
    require_values(yaml_block(load, "on"), ("schedule:", "workflow_call:"))
    require_values(yaml_block(load, "load", 2), ("quality.py performance-load",))
    require_values(yaml_block(linux, "native", 2), ("quality.py performance-app",))
    require_values(
        yaml_block(gate, "load", 2), ("uses: ./.github/workflows/heavy-load.yml",)
    )
    if re.search(
        r"continue-on-error|retry|rerun-failed", performance + load, re.IGNORECASE
    ):
        raise AssertionError("the performance checks must block and must not retry")


def validate_no_skipped_job(name, text):
    if "  pull_request:" not in yaml_block(text, "on").splitlines():
        return
    if set(re.findall(r"(?m)^    if:\s*(.+)$", text)) - {"always()"}:
        raise AssertionError(
            f"{name} must not have a job that a pull request shows as skipped; "
            "put that job in a workflow without a pull request trigger"
        )


def validate_release_gate(gate, files):
    jobs = re.findall(r"(?m)^  ([a-z]+):$", gate.partition("\njobs:\n")[2])
    called = re.findall(r"(?m)^    uses: \./\.github/workflows/(\S+)$", gate)
    pushed = set(release_evidence.MAIN_WORKFLOWS)
    weekly = set(release_evidence.WEEKLY_WORKFLOWS)
    missing = set(files) - {"release-gate.yml"} - set(called) - pushed - weekly
    if missing:
        raise AssertionError(
            f"release-gate.yml must call {sorted(missing)}, "
            "or release_evidence.py must require its run"
        )
    for names, trigger in ((pushed, "push"), (weekly, "schedule")):
        for name in sorted(names):
            if f"  {trigger}:" not in yaml_block(files[name], "on").splitlines():
                raise AssertionError(f"{name} must have the trigger {trigger}")
    require_values(
        yaml_block(gate, "evidence", 2),
        ("actions: read", "release_evidence.py --repo", "git rev-parse HEAD"),
    )
    passed = yaml_block(gate, "passed", 2)
    needs = re.search(r"(?m)^    needs: \[(.+)\]$", passed)
    if needs is None or needs.group(1).split(", ") != [
        job for job in jobs if job != "passed"
    ]:
        raise AssertionError("the release result must need each job of the gate")
    require_values(
        passed,
        ("name: Release gate passed", "if: always()", 'all(. == "success")'),
    )
    require_values(
        yaml_block(gate, "candidate", 2),
        ("refs/tags/v", "git merge-base --is-ancestor HEAD origin/main"),
    )
    if "continue-on-error" in gate:
        raise AssertionError("the release gate must not ignore a failure")


def validate_action_pins(text):
    actions = re.findall(r"^\s*-?\s*uses:\s*([^\s#]+)", text, re.MULTILINE)
    if any(
        not re.fullmatch(
            r"[^@]+@[0-9a-f]{40}|\./\.github/(?:workflows/[a-z-]+\.yml|actions/[a-z-]+)",
            item,
        )
        for item in actions
    ):
        raise AssertionError("every action must use a full immutable commit")


def validate_ci(ci):
    validate_change_triggers(ci)
    require_values(
        yaml_block(ci, "rust", 2),
        (
            "macos-15",
            "RUSTFLAGS: -D warnings",
            "brew install openssl@3",
            "quality.py python-tests",
            "quality.py rust-check",
            "quality.py rust-clippy",
            "quality.py rust-tests",
            "./.github/actions/duckdb-tests",
        ),
    )
    require_values(
        yaml_block(ci, "native", 2),
        (
            "macos-15",
            "RUSTFLAGS: -D warnings",
            "quality.py native-dependencies",
            "quality.py native-build",
            "quality.py native-tests",
        ),
    )
    require_values(
        yaml_block(ci, "native-static-analysis", 2),
        (
            "runs-on: ubuntu-24.04",
            "uses: ./.github/actions/linux-native",
            "llvm: 'true'",
            "choscordb-clang-tidy",
            "choscordb-header-check",
            "choscordb-iwyu",
            "continue-on-error: true",
        ),
    )
    if yaml_block(ci, "native-static-analysis", 2).count("continue-on-error") != 1:
        raise AssertionError("only IWYU can be advisory in the static analysis job")
    if "cargo audit" in ci or re.search(r"retry|rerun-failed", ci, re.IGNORECASE):
        raise AssertionError(
            "required gates must not be duplicated or automatically retried"
        )


def validate_databases(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "postgres-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "postgresql-17",
            "postgres_fixture.py start",
            "-p choscordb-driver-postgres --locked -- --include-ignored --test-threads=1",
        ),
    )
    require_values(
        yaml_block(workflow, "mysql-integration", 2),
        ("runs-on: ubuntu-24.04", "image: mysql:8.4", "--include-ignored"),
    )
    require_values(
        yaml_block(workflow, "mariadb-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "image: mariadb:11.4",
            'CHOSCORDB_MARIADB_PORT: "33307"',
            "--test mariadb",
            "--include-ignored",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the database jobs must not retry automatically")


LIVE_SERVER_JOBS = {
    "PostgreSQL": (("database-integration.yml", "postgres-integration"),),
    "MySQL": (
        ("database-integration.yml", "mysql-integration"),
        ("database-integration.yml", "mariadb-integration"),
    ),
    "MariaDB": (("database-integration.yml", "mariadb-integration"),),
    "Oracle": (("oracle-integration.yml", "oracle-integration"),),
    "SQL Server": (("sqlserver-integration.yml", "sqlserver-integration"),),
    "ClickHouse": (("clickhouse-integration.yml", "clickhouse-integration"),),
}

LINUX_SERVICE_WORKFLOWS = {
    "clickhouse-integration.yml",
    "mongodb-integration.yml",
    "redis-integration.yml",
    "cassandra-integration.yml",
    "influxdb-integration.yml",
    "elasticsearch-integration.yml",
    "dynamodb-integration.yml",
    "compatible-servers-integration.yml",
    "database-integration.yml",
    "network-matrix.yml",
    "oracle-integration.yml",
    "sqlserver-integration.yml",
}


def validate_live_core_suites(workflows, suites):
    for stem, text in suites.items():
        for server, jobs in LIVE_SERVER_JOBS.items():
            if not re.search(
                rf'#\[ignore = "requires [^"]*disposable {server}\b', text
            ):
                continue
            for workflow, job in jobs:
                if not re.search(
                    rf"--test {re.escape(stem)}\b",
                    yaml_block(workflows[workflow], job, 2),
                ):
                    raise AssertionError(f"{job} must run the live suite {stem}")


def validate_oracle(workflow):
    validate_change_triggers(workflow)
    oracle = yaml_block(workflow, "oracle-integration", 2)
    require_values(
        oracle,
        (
            "runs-on: ubuntu-24.04",
            "image: gvenzl/oracle-free:slim",
            "--health-cmd healthcheck.sh",
            "CHOSCORDB_TEST_ORACLE: ",
            "@127.0.0.1:1521/FREEPDB1",
            "INSTANT_CLIENT_SHA256: ",
            "sha256sum --check --strict",
            "LD_LIBRARY_PATH=",
            "cargo test -p choscordb-driver-oracle --locked -- --include-ignored",
            "--test oracle",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the Oracle job must not retry automatically")


def validate_sqlserver(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "sqlserver-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "image: mcr.microsoft.com/mssql/server:2022-latest",
            "--health-cmd ",
            "CHOSCORDB_TEST_SQLSERVER: ",
            "CREATE DATABASE choscordb_test COLLATE Latin1_General_100_CI_AS_SC_UTF8",
            "cargo test -p choscordb-driver-mssql --locked -- --include-ignored",
            "--test sqlserver",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the SQL Server job must not retry automatically")


def validate_clickhouse(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "clickhouse-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "image: clickhouse/clickhouse-server:26.12",
            'CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT: "1"',
            "until curl --silent --fail http://127.0.0.1:8123/ping",
            "CHOSCORDB_TEST_CLICKHOUSE: ",
            "@127.0.0.1:8123/default",
            "cargo test -p choscordb-driver-clickhouse --locked -- --include-ignored",
            "--test clickhouse",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the ClickHouse job must not retry automatically")


def validate_mongodb(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "mongodb-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "image: mongo:8@sha256:",
            "MONGO_INITDB_ROOT_USERNAME: ",
            "until docker exec",
            "CHOSCORDB_TEST_MONGODB: ",
            "@127.0.0.1:27017/test",
            "cargo test -p choscordb-driver-mongodb --locked -- --include-ignored",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the MongoDB job must not retry automatically")


def validate_redis(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "redis-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "image: redis:8@sha256:",
            "image: valkey/valkey:9@sha256:",
            "until docker exec",
            "CHOSCORDB_TEST_REDIS: ",
            "CHOSCORDB_TEST_VALKEY: ",
            "cargo test -p choscordb-driver-redis --locked -- --include-ignored",
            "--test column_types --locked -- --include-ignored --test-threads=1 redis_shows valkey_shows",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the Redis job must not retry automatically")


def validate_started_servers(workflow, job, values):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, job, 2),
        ("runs-on: ubuntu-24.04", "docker run --detach", "timeout ", *values),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError(f"the {job} job must not retry automatically")


def validate_compatible_servers(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "compatible-servers-integration", 2),
        (
            "runs-on: ubuntu-24.04",
            "COCKROACHDB_IMAGE: cockroachdb/cockroach:v",
            "YUGABYTEDB_IMAGE: yugabytedb/yugabyte:2",
            "TIDB_IMAGE: pingcap/tidb:v",
            "@sha256:",
            "CHOSCORDB_TEST_COCKROACHDB: ",
            "CHOSCORDB_TEST_YUGABYTEDB: ",
            "CHOSCORDB_TEST_TIDB_PORT: ",
            "-p choscordb-driver-postgres -p choscordb-driver-mysql",
            "--test compatible_servers",
            "--include-ignored",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the compatible servers job must not retry automatically")


def validate_duckdb(workflow, action):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "duckdb-integration", 2),
        (
            "os: [ubuntu-24.04, windows-2022]",
            "./.github/actions/duckdb-tests",
            "-Zsanitizer=address",
        ),
    )
    require_values(
        action,
        (
            "--test driver_engine --locked -- --include-ignored",
            "cargo test -p choscordb-driver-duckdb --locked -- --include-ignored",
            "--test duckdb --locked -- --include-ignored",
            "--test column_types --locked -- --include-ignored --test-threads=1 duckdb_shows duckdb_copies",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow + action, re.IGNORECASE):
        raise AssertionError("the DuckDB job must not retry automatically")


def validate_security(security):
    triggers = yaml_block(security, "on")
    require_values(triggers, ("schedule:", "workflow_dispatch:", "workflow_call:"))
    require_values(
        yaml_block(security, "advisories", 2),
        (
            "runs-on: ubuntu-24.04",
            "cargo install cargo-deny --version 0.20.2 --locked",
            "run: python3 scripts/ci/quality.py cargo-deny",
        ),
    )
    if re.search(r"(?m)^    if:", security):
        raise AssertionError("the advisories must run in each run")
    if "codeql" in security.lower():
        raise AssertionError("CodeQL runs only in codeql.yml")


def validate_codeql(codeql):
    validate_change_triggers(codeql)
    require_values(yaml_block(codeql, "on"), ("schedule:",))
    analyze = yaml_block(codeql, "analyze", 2)
    require_values(
        analyze,
        (
            "security-events: write",
            "runs-on: ubuntu-24.04",
            "fail-fast: false",
            "language: [actions, c-cpp, python, rust]",
            "build-mode: none",
            "github/codeql-action/init@",
            "github/codeql-action/analyze@",
            "category: /language:${{ matrix.language }}",
        ),
    )
    if re.search(r"build-mode: (manual|autobuild)|swift", codeql):
        raise AssertionError("CodeQL must not build the app or scan Swift")


def validate_coverage(coverage):
    validate_change_triggers(coverage)
    for job, report in (("rust", "rust.lcov"), ("cpp", "cpp.lcov")):
        block = yaml_block(coverage, job, 2)
        require_values(
            block,
            (
                report,
                f"lcov2xml build/coverage/{report}",
                f"scripts/ci/coverage_policy.py {job} build/coverage/{report}",
                "actions/upload-artifact@",
                "if-no-files-found: error",
            ),
        )
    cpp = yaml_block(coverage, "cpp", 2)
    require_values(
        cpp,
        (
            "runs-on: ubuntu-24.04",
            "uses: ./.github/actions/linux-native",
            "llvm: 'true'",
            "6.12.1/gcc_64:",
        ),
    )


class WorkflowPolicyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.files = {path.name: path.read_text() for path in WORKFLOWS.glob("*.yml")}

    def test_each_live_core_suite_runs_in_its_server_jobs(self):
        suites = {
            path.stem: path.read_text()
            for path in (ROOT / "crates" / "core" / "tests").glob("*.rs")
        }
        validate_live_core_suites(self.files, suites)

    def test_a_live_core_suite_missing_from_its_job_fails(self):
        ci = (
            "jobs:\n"
            "  postgres-integration:\n"
            "    run: cargo test -p choscordb-core --test postgres_disconnect\n"
            "  mysql-integration:\n"
            "    run: cargo test -p choscordb-core --test mysql_features\n"
            "  mariadb-integration:\n"
            "    run: cargo test -p choscordb-core --test mariadb\n"
        )
        postgres = '#[ignore = "requires disposable PostgreSQL fixture environment"]'
        workflows = {
            "database-integration.yml": ci,
            "oracle-integration.yml": (
                "jobs:\n"
                "  oracle-integration:\n"
                "    run: cargo test -p choscordb-core --test oracle\n"
            ),
        }
        with self.assertRaisesRegex(AssertionError, "postgres_catalog"):
            validate_live_core_suites(workflows, {"postgres_catalog": postgres})
        mysql = '#[ignore = "requires disposable MySQL server on localhost:33306"]'
        with self.assertRaisesRegex(AssertionError, "mariadb-integration"):
            validate_live_core_suites(workflows, {"mysql_features": mysql})
        validate_live_core_suites(workflows, {"postgres_disconnect": postgres})
        oracle = '#[ignore = "requires a disposable Oracle server"]'
        validate_live_core_suites(workflows, {"oracle": oracle})
        with self.assertRaisesRegex(AssertionError, "oracle-integration"):
            validate_live_core_suites(workflows, {"oracle_catalog": oracle})

    def test_every_action_is_pinned_to_a_full_commit(self):
        shared = {
            path.parent.name: path.read_text()
            for path in (ROOT / ".github" / "actions").glob("*/action.yml")
        }
        for name, text in (self.files | shared).items():
            with self.subTest(workflow=name):
                validate_action_pins(text)
                if name in self.files:
                    self.assertRegex(text, r"(?m)^\s*-?\s*uses:")

    def test_workflows_have_supply_chain_defaults(self):
        for name, text in self.files.items():
            with self.subTest(workflow=name):
                self.assertRegex(text, r"(?m)^permissions:\n  contents: read$")
                self.assertNotIn("permissions: write-all", text)
                self.assertEqual(
                    text.count("runs-on:"),
                    len(re.findall(r"(?m)^    timeout-minutes:", text)),
                )
                self.assertIn("concurrency:", text)
                self.assertIn("cancel-in-progress: true", text)
                for checkout in re.finditer(r"uses:\s*actions/checkout@", text):
                    nearby = text[checkout.start() : checkout.start() + 240]
                    self.assertIn("persist-credentials: false", nearby)

    def test_quality_keeps_arm_gates(self):
        for name, content in self.files.items():
            if name in (
                "codeql.yml",
                "coverage.yml",
                "crash-tests.yml",
                "cross-platform-release.yml",
                "duckdb-integration.yml",
                "dynamic-analysis.yml",
                "fuzz.yml",
                "heavy-load.yml",
                "linux.yml",
                "mutation.yml",
                "performance.yml",
                "release-gate.yml",
                "security.yml",
                "windows.yml",
            ):
                continue
            if name in LINUX_SERVICE_WORKFLOWS:
                continue
            with self.subTest(workflow=name):
                if name == "ci.yml":
                    content = "".join(
                        yaml_block(content, job, 2) for job in ("rust", "native")
                    )
                runners = re.findall(r"(?m)^\s+runs-on:\s*(.+)$", content)
                self.assertTrue(runners)
                runner = "macos-26" if name == "macos-package.yml" else "macos-15"
                self.assertEqual(set(runners), {runner})
                self.assertNotIn("apt-get", content)
                self.assertNotIn("services:", content)

    def test_cross_platform_release_builds_candidates_without_publication(self):
        workflow = self.files["cross-platform-release.yml"]
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("pull_request:", workflow)
        self.assertNotIn("push:", workflow)
        self.assertIn("windows-2022", workflow)
        self.assertIn("ubuntu-24.04", workflow)
        self.assertNotIn("desktop.py test", workflow)
        self.assertNotIn("SIGNPATH", workflow)
        self.assertNotIn("  publish:", workflow)
        self.assertNotIn("contents: write", workflow)
        self.assertNotIn("inputs.publish", workflow)
        self.assertNotRegex(
            workflow, r"gh release|release upload|attach_platforms[.]py|publish[.]py"
        )
        self.assertIn("Assert exact candidate tag", workflow)
        self.assertIn("*.candidate.json", workflow)
        self.assertIn("*.sha256", workflow)

    def test_the_full_suite_runs_on_each_pull_request_into_main(self):
        for name in FULL_SUITE_WORKFLOWS:
            text = self.files[name]
            with self.subTest(workflow=name):
                validate_full_suite_trigger(text)
                for new in (
                    "    branches: [main, master]\n    paths: [crates/**]\n",
                    "    branches: [next]\n",
                ):
                    with self.assertRaises(AssertionError):
                        validate_full_suite_trigger(
                            text.replace("    branches: [main, master]\n", new, 1)
                        )

    def test_the_release_gate_requires_each_workflow_and_each_result(self):
        gate = self.files["release-gate.yml"]
        validate_release_gate(gate, self.files)
        self.assertEqual(yaml_block(gate, "on").split(), ["on:", "workflow_dispatch:"])
        with self.assertRaisesRegex(AssertionError, "new-check.yml"):
            validate_release_gate(gate, self.files | {"new-check.yml": ""})
        for name, trigger in (("linux.yml", "push"), ("fuzz.yml", "schedule")):
            text = self.files[name].replace(f"  {trigger}:\n", "", 1)
            with self.assertRaisesRegex(AssertionError, trigger):
                validate_release_gate(gate, self.files | {name: text})
        for old, new in (
            ("needs: [candidate, evidence, ", "needs: [candidate, "),
            ("release_evidence.py --repo", "true"),
            ("    if: always()\n", ""),
            ('all(. == "success")', 'all(. != "failure")'),
            ("git merge-base --is-ancestor HEAD origin/main", "true"),
        ):
            with self.subTest(old=old):
                self.assertIn(old, gate)
                with self.assertRaises(AssertionError):
                    validate_release_gate(gate.replace(old, new), self.files)

    def test_no_workflow_runs_for_a_branch_other_than_main(self):
        for name, text in self.files.items():
            with self.subTest(workflow=name):
                branches = re.findall(r"(?m)^    branches.*$", yaml_block(text, "on"))
                self.assertLessEqual(set(branches), {"    branches: [main, master]"})
                self.assertEqual(
                    name in FULL_SUITE_WORKFLOWS,
                    "  pull_request:" in yaml_block(text, "on").splitlines(),
                )

    def test_windows_checks_build_and_test_the_native_app(self):
        windows = self.files["windows.yml"]
        validate_change_triggers(windows)
        require_values(
            yaml_block(windows, "native", 2),
            ("runs-on: windows-2022", "desktop.py build", "desktop.py test"),
        )
        self.assertNotRegex(windows, r"continue-on-error|retry|rerun-failed")

    def test_a_pull_request_shows_no_skipped_job(self):
        for name, text in self.files.items():
            with self.subTest(workflow=name):
                validate_no_skipped_job(name, text)
        conditional = self.files["performance.yml"].replace(
            "  engine:\n", "  engine:\n    if: github.event_name == 'push'\n"
        )
        with self.assertRaisesRegex(AssertionError, "performance.yml"):
            validate_no_skipped_job("performance.yml", conditional)

    def test_linux_checks_cover_the_fast_stages_and_report_one_result(self):
        linux = self.files["linux.yml"]
        validate_linux(linux)
        for old, new in (
            ("cargo-deny\n      - name: Check Conv", "\n      - name: Check Conv"),
            (" tla-check", ""),
            (" native-tests", ""),
            ("fail-on-severity: high", "fail-on-severity: critical"),
            ('all(. == "success")', 'all(. != "failure")'),
            ("if: always()\n    runs-on", "if: success()\n    runs-on"),
            ("runs-on: ubuntu-24.04", "runs-on: macos-15"),
        ):
            with self.subTest(old=old):
                self.assertIn(old, linux)
                with self.assertRaises(AssertionError):
                    validate_linux(linux.replace(old, new, 1))

    def test_performance_budgets_block_and_the_release_runs_the_heavy_load(self):
        names = (
            "performance.yml",
            "linux.yml",
            "release-gate.yml",
            "heavy-load.yml",
        )
        texts = [self.files[name] for name in names]
        validate_performance(*texts)
        for index, old, new in (
            (0, "quality.py performance-engine", "true"),
            (1, "quality.py performance-app", "true"),
            (2, "heavy-load.yml", "crash-tests.yml"),
            (3, "quality.py performance-load", "true"),
        ):
            with self.subTest(old=old):
                self.assertIn(old, texts[index])
                changed = [*texts]
                changed[index] = changed[index].replace(old, new, 1)
                with self.assertRaises(AssertionError):
                    validate_performance(*changed)

    def test_ci_has_required_blocking_and_advisory_jobs(self):
        validate_ci(self.files["ci.yml"])

    def test_databases_run_on_linux(self):
        validate_databases(self.files["database-integration.yml"])

    def test_sqlserver_runs_in_a_linux_service_container(self):
        validate_sqlserver(self.files["sqlserver-integration.yml"])

    def test_clickhouse_runs_in_a_linux_service_container(self):
        validate_clickhouse(self.files["clickhouse-integration.yml"])

    def test_mongodb_runs_in_a_linux_service_container(self):
        validate_mongodb(self.files["mongodb-integration.yml"])

    def test_redis_and_valkey_run_in_linux_service_containers(self):
        validate_redis(self.files["redis-integration.yml"])

    def test_the_other_databases_without_sql_run_in_linux_containers(self):
        for name, package, images, variables in (
            (
                "cassandra",
                "cassandra",
                ("cassandra:5", "scylladb/scylla:2026.4.2"),
                ("CASSANDRA", "SCYLLADB"),
            ),
            (
                "influxdb",
                "influx",
                ("influxdb:1.12", "influxdb:2", "influxdb:3-core"),
                ("INFLUXDB1", "INFLUXDB2", "INFLUXDB3"),
            ),
            (
                "elasticsearch",
                "elastic",
                ("elasticsearch:9.2.3",),
                ("ELASTICSEARCH",),
            ),
            (
                "dynamodb",
                "dynamodb",
                ("amazon/dynamodb-local:latest",),
                ("DYNAMODB",),
            ),
        ):
            with self.subTest(name):
                validate_started_servers(
                    self.files[f"{name}-integration.yml"],
                    f"{name}-integration",
                    (
                        *(f" {image}@sha256:" for image in images),
                        *(f"CHOSCORDB_TEST_{variable}" for variable in variables),
                        f"cargo test -p choscordb-driver-{package} --locked -- --include-ignored",
                        f"--test column_types --locked -- --include-ignored --test-threads=1 {name}_shows",
                    ),
                )

    def test_compatible_servers_run_in_pinned_containers(self):
        validate_compatible_servers(self.files["compatible-servers-integration.yml"])

    def test_duckdb_runs_on_each_platform_with_the_published_engine(self):
        action = ROOT / ".github" / "actions" / "duckdb-tests" / "action.yml"
        validate_duckdb(self.files["duckdb-integration.yml"], action.read_text())

    def test_oracle_runs_in_a_linux_service_container_with_a_pinned_client(self):
        validate_oracle(self.files["oracle-integration.yml"])
        self.assertEqual(
            LINUX_SERVICE_WORKFLOWS,
            {
                name
                for name, text in self.files.items()
                if ("services:" in text or "docker run" in text or "_matrix.py" in text)
                and name != "cross-platform-release.yml"
            },
        )
        unpinned = self.files["oracle-integration.yml"].replace(
            "sha256sum --check --strict", "true"
        )
        with self.assertRaisesRegex(AssertionError, "sha256sum"):
            validate_oracle(unpinned)

    def test_the_network_matrix_runs_each_live_suite(self):
        workflow = self.files["network-matrix.yml"]
        validate_change_triggers(workflow)
        fixtures = {
            name: (ROOT / "scripts" / "integration" / f"{name}.py").read_text()
            for name in ("network_matrix", "oracle_ssl")
        }
        for name in fixtures:
            self.assertIn(f"run: python3 scripts/integration/{name}.py\n", workflow)
        text = "\n".join(fixtures.values())
        suites = [
            path.stem
            for path in (ROOT / "crates" / "core" / "tests").glob("*.rs")
            if "scripts/integration/" in path.read_text()
        ]
        self.assertEqual(
            sorted(suites),
            ["network_faults", "oracle_ssl", "ssh_tunnels", "ssl_matrix"],
        )
        for suite in suites:
            self.assertIn(f'"--test", "{suite}"', text)
        images = re.findall(r"(?mi)^\s*image\s*=\s*\(?\s*\"([^\"]+)\"", text)
        self.assertEqual(len(images), 16)
        for image in images:
            self.assertRegex(image, r"@sha256:[0-9a-f]{64}$")

    def test_security_checks_the_advisories_without_codeql(self):
        validate_security(self.files["security.yml"])

    def test_codeql_scans_four_languages_without_a_build(self):
        validate_codeql(self.files["codeql.yml"])

    def test_codeql_mutations_are_rejected(self):
        codeql = self.files["codeql.yml"]
        for old, new in (
            ("build-mode: none", "build-mode: manual"),
            ("[actions, c-cpp, python, rust]", "[actions, c-cpp, python, rust, swift]"),
            ("security-events: write", "security-events: read"),
            ("runs-on: ubuntu-24.04", "runs-on: macos-15"),
            ("  schedule:\n", "  "),
        ):
            with self.subTest(old=old), self.assertRaises(AssertionError):
                validate_codeql(codeql.replace(old, new))

    def test_coverage_is_parser_validated_and_separate(self):
        validate_coverage(self.files["coverage.yml"])

    def test_dynamic_analysis_is_scheduled_and_manual_only(self):
        dynamic = self.files["dynamic-analysis.yml"]
        triggers = yaml_block(dynamic, "on")
        require_values(triggers, ("schedule:", "workflow_dispatch:"))
        self.assertNotIn("pull_request:", triggers)
        self.assertEqual(
            set(re.findall(r"(?m)^\s+runs-on:\s*(.+)$", dynamic)), {"ubuntu-24.04"}
        )
        sanitizer = yaml_block(dynamic, "sanitizers", 2)
        require_values(sanitizer, ("address,undefined", "cmake --preset sanitizers"))
        stress = yaml_block(dynamic, "stress", 2)
        require_values(stress, ("--repeat until-fail:20", "stop on the first failure"))
        shards = re.search(r"shard: \[([\d, ]+)\]", stress)
        stride = re.search(
            r"--tests-information \$\{\{ matrix\.shard \}\},,(\d+)", stress
        )
        self.assertIsNotNone(shards)
        self.assertIsNotNone(stride)
        self.assertEqual(
            [int(shard) for shard in shards.group(1).split(",")],
            list(range(1, int(stride.group(1)) + 1)),
        )
        self.assertNotRegex(dynamic.lower(), r"retry|rerun-failed")

    def test_crash_tests_run_on_linux_with_more_seeds(self):
        crash = self.files["crash-tests.yml"]
        triggers = yaml_block(crash, "on")
        require_values(triggers, ("schedule:", "workflow_dispatch:", "workflow_call:"))
        self.assertNotIn("pull_request:", triggers)
        job = yaml_block(crash, "crash", 2)
        require_values(
            job, ("runs-on: ubuntu-24.04", "strace", "quality.py crash-tests-long")
        )
        self.assertNotRegex(crash.lower(), r"retry|rerun-failed")

    def test_unix_cmake_prefix_paths_use_platform_separator(self):
        for name in ("ci.yml", "coverage.yml", "dynamic-analysis.yml"):
            with self.subTest(workflow=name):
                values = re.findall(
                    r"^\s*CMAKE_PREFIX_PATH:\s*(.+)$", self.files[name], re.MULTILINE
                )
                self.assertTrue(values)
                for value in values:
                    self.assertRegex(value, r"/(macos|gcc_64):\$\{\{ github\.workspace")
                    self.assertNotIn(";", value)

    def test_dependabot_and_cargo_policy_cover_all_dependency_classes(self):
        dependabot = (ROOT / ".github" / "dependabot.yml").read_text()
        for ecosystem in ("cargo", "pip", "github-actions"):
            match = re.search(
                rf"(?ms)^  - package-ecosystem: {ecosystem}$.*?(?=^  - package-ecosystem:|\Z)",
                dependabot,
            )
            self.assertIsNotNone(match)
            require_values(match.group(), ("interval: weekly", "groups:"))
        deny = (ROOT / "deny.toml").read_text()
        require_values(
            deny,
            (
                "[advisories]",
                'yanked = "deny"',
                "[bans]",
                'multiple-versions = "warn"',
                "[licenses]",
                "[sources]",
                'unknown-registry = "deny"',
                'unknown-git = "deny"',
            ),
        )

    def test_mutations_of_material_policy_are_rejected(self):
        unscheduled = self.files["security.yml"].replace("  schedule:\n", "", 1)
        with self.assertRaises(AssertionError):
            validate_security(unscheduled)
        coverage = self.files["coverage.yml"].replace(
            "lcov2xml build/coverage/rust.lcov", "true # parser removed"
        )
        with self.assertRaises(AssertionError):
            validate_coverage(coverage)
        ci = self.files["ci.yml"].replace("choscordb-iwyu", "advisory-removed")
        with self.assertRaises(AssertionError):
            validate_ci(ci)
        commented_gate = self.files["ci.yml"].replace(
            "run: python scripts/ci/quality.py rust-tests",
            "run: true # python scripts/ci/quality.py rust-tests",
        )
        with self.assertRaises(AssertionError):
            validate_ci(commented_gate)
        unpinned = re.sub(
            r"(actions/dependency-review-action)@[0-9a-f]{40}",
            r"\1@v4",
            self.files["linux.yml"],
        )
        self.assertIn("actions/dependency-review-action@v4", unpinned)
        with self.assertRaises(AssertionError):
            validate_action_pins(unpinned)


if __name__ == "__main__":
    unittest.main()
