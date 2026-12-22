from pathlib import Path
import re
import unittest

import quality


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
    "compatible-servers-integration.yml",
    "coverage.yml",
    "cross-platform-release.yml",
    "duckdb-integration.yml",
    "oracle-integration.yml",
    "sqlserver-integration.yml",
)


def validate_full_suite_trigger(text):
    pull_request = yaml_block(yaml_block(text, "on"), "pull_request", 2)
    lines = [line.strip() for line in pull_request.splitlines() if line.strip()]
    if lines != ["pull_request:", "branches: [main, master]"]:
        raise AssertionError(
            "the full suite must run on each pull request into main, without a path filter"
        )


def validate_quick(quick):
    triggers = yaml_block(quick, "on")
    require_values(
        triggers,
        ("branches-ignore: [main, master]", "branches: [next]", "workflow_dispatch:"),
    )
    if "paths" in triggers:
        raise AssertionError("a path filter leaves the required check without a result")
    if set(re.findall(r"(?m)^\s+runs-on:\s*(.+)$", quick)) != {"ubuntu-24.04"}:
        raise AssertionError("quick checks must not wait for macOS or Windows runners")
    stages = []
    for command in re.findall(
        r"quality\.py((?:\s+[a-z]+(?:-[a-z]+)*(?=\s|$))+)", quick
    ):
        stages += [name for name in command.split() if name in quality.STAGES]
    missing = set(quality.FAST_STAGES) - set(stages) - {"rust-check"}
    if missing:
        raise AssertionError(f"quick checks must run {sorted(missing)}")
    require_values(
        yaml_block(quick, "native", 2),
        ("quality.py native-build native-tests",),
    )
    require_values(
        yaml_block(quick, "gates", 2),
        (
            'docs_policy.py --changed --base "origin/$BASE_REF"',
            'commit_policy.py --base "origin/$BASE_REF"',
        ),
    )
    require_values(
        yaml_block(quick, "result", 2),
        (
            "needs: [scope, gates, rust, native]",
            "if: always()",
            '.scope.result == "success" and .gates.result == "success"',
        ),
    )
    if re.search(r"continue-on-error|retry|rerun-failed", quick, re.IGNORECASE):
        raise AssertionError("quick checks must block and must not retry")


def validate_action_pins(text):
    actions = re.findall(r"^\s*-?\s*uses:\s*([^\s#]+)", text, re.MULTILINE)
    if not actions or any(
        not re.fullmatch(r"[^@]+@[0-9a-f]{40}", item) for item in actions
    ):
        raise AssertionError("every action must use a full immutable commit")


def validate_ci(ci):
    validate_change_triggers(ci)
    quality = yaml_block(ci, "quality", 2)
    require_values(
        quality,
        (
            "quality.py fast",
            "github.com/rhysd/actionlint/cmd/actionlint@v1.7.7",
            'echo "$(go env GOPATH)/bin" >> "$GITHUB_PATH"',
            "cargo install cargo-deny --version 0.20.2 --locked",
            "brew install clang-format",
            "fetch-depth: 0",
            "if: github.event_name == 'pull_request'",
            'docs_policy.py --changed --base "origin/$BASE_REF"',
            'commit_policy.py --base "origin/$BASE_REF"',
            "PR_BODY: ${{ github.event.pull_request.body }}",
            "BASE_REF: ${{ github.base_ref }}",
        ),
    )
    if re.search(r"run:[^\n]*\$\{\{\s*github\.(?:event|base_ref)", quality):
        raise AssertionError("pull request data must reach scripts through env")

    platform = yaml_block(ci, "platform", 2)
    require_values(
        platform,
        (
            "macos-15",
            "RUSTFLAGS: -D warnings",
            "quality.py rust-check",
            "quality.py rust-clippy",
            "quality.py rust-tests",
            "quality.py native-dependencies",
            "quality.py native-build",
            "quality.py native-tests",
        ),
    )

    static = yaml_block(ci, "native-static-analysis", 2)
    require_values(
        static,
        (
            "brew install llvm include-what-you-use",
            "choscordb-clang-tidy",
            "choscordb-header-check",
            "choscordb-iwyu",
            "continue-on-error: true",
        ),
    )

    postgres = yaml_block(ci, "postgres-integration", 2)
    require_values(
        postgres,
        (
            "brew install postgresql@17",
            "max-parallel: 1",
            "postgres_fixture.py start",
            "--include-ignored --test-threads=1",
            "quality.py native-tests",
        ),
    )
    mysql = yaml_block(ci, "mysql-integration", 2)
    require_values(
        mysql,
        (
            "brew install mysql@8.4",
            "mysql_ci_fixture.py start",
            "mysql_ci_fixture.py stop",
        ),
    )
    mariadb = yaml_block(ci, "mariadb-integration", 2)
    require_values(
        mariadb,
        (
            "brew install mariadb@11.4",
            'CHOSCORDB_MARIADB_PORT: "33307"',
            "mysql_ci_fixture.py start --flavor mariadb",
            "--test mariadb",
            "if: failure()",
            "mysql_ci_fixture.py stop --flavor mariadb",
        ),
    )
    if "cargo audit" in ci or re.search(r"retry|rerun-failed", ci, re.IGNORECASE):
        raise AssertionError(
            "required gates must not be duplicated or automatically retried"
        )


LIVE_SERVER_JOBS = {
    "PostgreSQL": (("ci.yml", "postgres-integration"),),
    "MySQL": (("ci.yml", "mysql-integration"), ("ci.yml", "mariadb-integration")),
    "MariaDB": (("ci.yml", "mariadb-integration"),),
    "Oracle": (("oracle-integration.yml", "oracle-integration"),),
    "SQL Server": (("sqlserver-integration.yml", "sqlserver-integration"),),
}

LINUX_SERVICE_WORKFLOWS = {
    "compatible-servers-integration.yml",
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


def validate_duckdb(workflow):
    validate_change_triggers(workflow)
    require_values(
        yaml_block(workflow, "duckdb-integration", 2),
        (
            "os: [ubuntu-24.04, macos-15, windows-2022]",
            "--test driver_engine --locked -- --include-ignored",
            "cargo test -p choscordb-driver-duckdb --locked -- --include-ignored",
            "--test duckdb --locked -- --include-ignored",
        ),
    )
    if re.search(r"retry|rerun-failed", workflow, re.IGNORECASE):
        raise AssertionError("the DuckDB job must not retry automatically")


def validate_security(security):
    validate_change_triggers(security)
    dependency = yaml_block(security, "dependency-review", 2)
    require_values(
        dependency, ("github.event_name == 'pull_request'", "fail-on-severity: high")
    )
    require_values(
        yaml_block(security, "advisories", 2),
        (
            "github.event_name == 'schedule'",
            "cargo install cargo-deny --version 0.20.2 --locked",
            "run: python3 scripts/ci/quality.py cargo-deny",
        ),
    )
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
                "actions/upload-artifact@",
                "if-no-files-found: error",
            ),
        )
    if re.search(r"fail-under|threshold", coverage, re.IGNORECASE):
        raise AssertionError("coverage is artifact-only during baseline collection")
    cpp = yaml_block(coverage, "cpp", 2)
    require_values(cpp, ("brew install llvm", "6.8.3/macos:"))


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
            "ci.yml": ci,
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
        for name, text in self.files.items():
            with self.subTest(workflow=name):
                validate_action_pins(text)

    def test_workflows_have_supply_chain_defaults(self):
        for name, text in self.files.items():
            with self.subTest(workflow=name):
                self.assertRegex(text, r"(?m)^permissions:\n  contents: read$")
                self.assertNotIn("permissions: write-all", text)
                self.assertEqual(text.count("runs-on:"), text.count("timeout-minutes:"))
                self.assertIn("concurrency:", text)
                self.assertIn("cancel-in-progress: true", text)
                for checkout in re.finditer(r"uses:\s*actions/checkout@", text):
                    nearby = text[checkout.start() : checkout.start() + 240]
                    self.assertIn("persist-credentials: false", nearby)

    def test_quality_keeps_arm_gates(self):
        for name, content in self.files.items():
            if name in (
                "codeql.yml",
                "cross-platform-release.yml",
                "duckdb-integration.yml",
                "quick.yml",
                "security.yml",
            ):
                continue
            if name in LINUX_SERVICE_WORKFLOWS:
                continue
            with self.subTest(workflow=name):
                runners = re.findall(r"(?m)^\s+runs-on:\s*(.+)$", content)
                self.assertTrue(runners)
                self.assertEqual(set(runners), {"macos-15"})
                self.assertNotIn("apt-get", content)
                self.assertNotIn("services:", content)

    def test_cross_platform_release_builds_candidates_without_publication(self):
        workflow = self.files["cross-platform-release.yml"]
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("pull_request:", workflow)
        self.assertNotIn("push:", workflow)
        self.assertIn("windows-2022", workflow)
        self.assertIn("ubuntu-24.04", workflow)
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

    def test_security_checks_run_on_each_pull_request(self):
        for name in ("codeql.yml", "security.yml"):
            with self.subTest(workflow=name):
                self.assertRegex(self.files[name], r"(?m)^  pull_request:\n  push:$")
        review = yaml_block(self.files["security.yml"], "dependency-review", 2)
        require_values(review, ("runs-on: ubuntu-24.04",))

    def test_quick_checks_cover_the_fast_stages_and_report_one_result(self):
        quick = self.files["quick.yml"]
        validate_quick(quick)
        for old, new in (
            ("cargo-deny\n      - name: Check that", "\n      - name: Check that"),
            (" tla-check", ""),
            (" native-tests", ""),
            ("if: always()\n    runs-on", "if: success()\n    runs-on"),
            ("runs-on: ubuntu-24.04", "runs-on: macos-15"),
            (
                "    branches-ignore: [main, master]\n",
                "    branches-ignore: [main, master]\n    paths: [crates/**]\n",
            ),
        ):
            with self.subTest(old=old):
                self.assertIn(old, quick)
                with self.assertRaises(AssertionError):
                    validate_quick(quick.replace(old, new, 1))

    def test_ci_has_required_blocking_and_advisory_jobs(self):
        validate_ci(self.files["ci.yml"])

    def test_sqlserver_runs_in_a_linux_service_container(self):
        validate_sqlserver(self.files["sqlserver-integration.yml"])

    def test_compatible_servers_run_in_pinned_containers(self):
        validate_compatible_servers(self.files["compatible-servers-integration.yml"])

    def test_duckdb_runs_on_each_platform_with_the_published_engine(self):
        validate_duckdb(self.files["duckdb-integration.yml"])

    def test_oracle_runs_in_a_linux_service_container_with_a_pinned_client(self):
        validate_oracle(self.files["oracle-integration.yml"])
        self.assertEqual(
            LINUX_SERVICE_WORKFLOWS,
            {
                name
                for name, text in self.files.items()
                if ("services:" in text or "docker run" in text)
                and name != "cross-platform-release.yml"
            },
        )
        unpinned = self.files["oracle-integration.yml"].replace(
            "sha256sum --check --strict", "true"
        )
        with self.assertRaisesRegex(AssertionError, "sha256sum"):
            validate_oracle(unpinned)

    def test_security_keeps_dependency_review_without_codeql(self):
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

    def test_macos_cmake_prefix_paths_use_platform_separator(self):
        for name in ("ci.yml", "coverage.yml", "dynamic-analysis.yml"):
            with self.subTest(workflow=name):
                values = re.findall(
                    r"^\s*CMAKE_PREFIX_PATH:\s*(.+)$", self.files[name], re.MULTILINE
                )
                self.assertTrue(values)
                for value in values:
                    self.assertIn("macos:${{ github.workspace }}", value)
                    self.assertNotIn("macos;${{ github.workspace }}", value)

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
        security = self.files["security.yml"].replace(
            "fail-on-severity: high", "fail-on-severity: critical"
        )
        with self.assertRaises(AssertionError):
            validate_security(security)
        unscheduled = self.files["security.yml"].replace(
            "github.event_name == 'schedule' || ", ""
        )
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
            "run: python scripts/ci/quality.py fast",
            "run: true # python scripts/ci/quality.py fast",
        )
        with self.assertRaises(AssertionError):
            validate_ci(commented_gate)
        unpinned = re.sub(
            r"(actions/dependency-review-action)@[0-9a-f]{40}",
            r"\1@v4",
            self.files["security.yml"],
        )
        self.assertIn("actions/dependency-review-action@v4", unpinned)
        with self.assertRaises(AssertionError):
            validate_action_pins(unpinned)


if __name__ == "__main__":
    unittest.main()
