# Continuous integration and quality gates

This page tells you how to run the quality gates of ChoscorDB and how to fix a finding.
The gate scripts own their rules. Each finding names its file, its line and the fix.

## Test levels

The checks become stricter as a change comes nearer to the users.

| Level | When | What must be green |
| --- | --- | --- |
| Light | Before a pull request goes into `next` | `quality.py light`, and the CTest targets that the change affects. They run on your computer. |
| Full | Before a batch goes into `main` | The full suite in [Batches](#batches) |
| Weekly | Each weekend, on `main` | The [slow checks](#weekly-checks) that no release waits for |
| Release | Before a release is public | The [release gate](#release-gate) on the release tag |

Put a new check in the lightest level where it is fast. Put a slow check in the full level. Put a check that takes more than 30 minutes in the weekly level.

## Run the gates

`scripts/ci/quality.py` is the one entry point.
It prints each command before it runs it.
If a tool is missing, it stops with exit code 2 and shows the install command.
Run it from the repository root:

```sh
python3 -m pip install -r scripts/ci/requirements.txt
python3 scripts/ci/quality.py light
python3 scripts/ci/quality.py fast
python3 scripts/ci/quality.py native-dependencies
python3 scripts/ci/quality.py full
```

To run one stage, give its name, for example `python3 scripts/ci/quality.py ui-policy`.
To run more stages, give more names.
`light` finds the files that differ from `origin/next`. To use a different base, add `--base <ref>`.
It runs each gate that needs no build. Then it runs these stages only for the crates that the change affects:

- Clippy for each changed crate and for each crate that depends on it.
- The tests of each changed crate.
- The TLA+ stages for a change in `specs/` or `crates/core`. `tla-faults` tests only the changed models.
- `cargo-deny` for a change of the Cargo dependencies.

`fast` runs the same gates and the Rust stages for the whole workspace.
`full` runs `fast`, then `tla-faults`, `native-build` and `native-tests`.
Run `native-dependencies` one time before `full`.
It installs the pinned Qt and QScintilla in `build/ci`, and the native stages never use `build/dev`.

## Fast stages

`fast` runs these stages in this order.
`test_quality.py` makes sure that this table and `FAST_STAGES` in `quality.py` agree.

| Stage | What it protects |
| --- | --- |
| `cpp-format` | `clang-format` style of the C++ files in `desktop/` and `tests/`. |
| `cpp-size` | The size limit of each C++ file. |
| `qt-test-policy` | Qt tests from race conditions and host settings. |
| `cpp-portability` | C++ names that fail on MSVC only. |
| `cpp-ownership` | The boundary between Rust behavior and C++ presentation. |
| `qss-lint` | Qt stylesheet rules. |
| `ui-policy` | The design system and the UI text rules in screen code. |
| `ui-consistency` | The census of UI control construction sites. |
| `perf-policy` | Code patterns that become slow with large data. |
| `layer-policy` | The layer order of desktop includes and crate dependencies. |
| `drop-policy` | Rust code that drops an error through a lint suppression or an underscore binding. |
| `panic-policy` | Rust library code that can panic and stop the app. |
| `wait-policy` | App code that waits for a fixed time. |
| `state-policy` | Stateful code that has no checked model. |
| `function-policy` | The length of each function, and the complexity of code that can change or lose data. |
| `source-inventory` | Dead and copied native code. |
| `docs-policy` | Documentation links, the code map and sentence length. |
| `comment-policy` | No comments in first-party code. |
| `python-lint` | `ruff check` on `scripts` and `examples`. |
| `python-format` | `ruff format --check` on `scripts` and `examples`. |
| `actionlint` | The workflow files. |
| `python-tests` | The `test_*.py` suites in `scripts/ci`, `scripts/design`, `scripts/performance` and `scripts/release`. |
| `rust-format` | `cargo fmt` style. |
| `rust-check` | `cargo check` on all workspace targets and features. |
| `rust-clippy` | `cargo clippy` on all targets and features, with warnings as errors. |
| `rust-tests` | `cargo test` on the workspace with all features. |
| `tla-check` | The TLA+ specs in `specs/` and their `transitions.json` tables. |
| `tla-traces` | The connection traces that `rust-tests` writes to `target/tla-traces`. |
| `cargo-deny` | Advisories, bans, licenses and sources of the Cargo graph. |

The Rust stages run these commands. Use them when you change only Rust code:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
```

## Markers and exceptions

Fix the finding before you add a marker.
Put a marker on the line or on the line above it.
A marker without a reason does not count.

| Gate | Marker | Exception list |
| --- | --- | --- |
| `ui-policy` | `// ui-ok: <reason>` | None |
| `perf-policy` | `// perf-ok: <reason>` | None |
| `layer-policy` | None | `INCLUDE_EXCEPTIONS` in `scripts/ci/layer_policy.py` |
| `drop-policy` | None | `scripts/ci/drop_policy_baseline.json` |
| `panic-policy` | None | `scripts/ci/panic_policy_baseline.json` |
| `wait-policy` | None | `scripts/ci/wait_policy_baseline.json` |
| `state-policy` | None | `scripts/ci/state_policy_baseline.json` |
| `function-policy` | None | `scripts/ci/function_policy_baseline.json` |
| `cpp-ownership` | `// ui-budget: <reason>` for a UI number that is equal to a Rust limit | `scripts/ci/cpp_ownership_exceptions.json` |
| `source-inventory` | None | `EXCEPTIONS` in `scripts/ci/source_inventory.py` |
| `docs-policy` | `<!-- docs-ok: <reason> -->` | None |
| `comment-policy` | The directives in `REASONED_DIRECTIVES` and the other directive patterns of `comment_policy.py` | None |

An exception that no longer matches a finding fails its gate.
Do not use `NOLINT`, directory exclusions, automatic retries or longer timeouts as a fix.
Put a clang-tidy exception in `.clang-tidy`. Refer to [clang-tidy](#clang-tidy).
Put a Rust lint exception in `#[allow(<lint>, reason = "<reason>")]` on the smallest item.

## Gates

Each gate prints one line for each finding.
To see the findings as JSON, add `--json` to `cpp_ownership.py`, `ui_consistency.py`, `perf_policy.py`, `layer_policy.py`, `drop_policy.py`, `panic_policy.py`, `wait_policy.py`, `state_policy.py`, `function_policy.py`, `source_inventory.py` or `docs_policy.py`.
`ui-policy` also makes sure that the design system builds each style sheet in `style/stylesheet.cpp`.

### cpp-size

Run `python3 scripts/ci/quality.py cpp-size`. CTest also runs it as `cpp-source-size`.
If a file is too large, split it by responsibility.
Do not split it into numbered parts, compress the format or include a `.cpp` file.
File size does not measure cohesion, so also keep each function short.

### qt-test-policy

Run `python3 scripts/ci/quality.py qt-test-policy`.
Each finding gives the wait or the call that the test must use.

### cpp-portability

Run `python3 scripts/ci/quality.py cpp-portability`.
Clang and GCC do not report the names that this gate rejects, so a macOS build does not find them.

### cpp-ownership

Run `python3 scripts/ci/cpp_ownership.py --json`.
Read [Architecture](architecture.md) for the rules and the limits of this gate.

### qss-lint

Run `python3 scripts/ci/quality.py qss-lint`.
Keep each Qt style rule in the QSS file of its component, and refer to tokens by name.

### ui-policy

Run `python3 scripts/ci/quality.py ui-policy`. CTest also runs it as `ui-source-policy`.
The icon rules accept no marker. Read [Design system](design-system.md) for the icon rules.

### ui-consistency

Run `python3 scripts/ci/ui_consistency.py --json` to see the full census.
The percentage is an estimate from the source text, not from the rendered UI.
If a new component uses a new construction pattern, extend the checker and add a regression test.

### perf-policy

Run `python3 scripts/ci/perf_policy.py --json`.
The gate follows helper calls from a hot path into `EngineAdapter`.

### layer-policy

Run `python3 scripts/ci/layer_policy.py --json`.
`DESKTOP_LAYERS` and `CRATE_LAYERS` give the layer order. Only `bridge` and the test crate `fuzz-targets` can depend on a `driver-*` crate.
The crate checks do not read `[dev-dependencies]`, because tests can create drivers.
If two layers need the same type, move the type down.

### drop-policy

Run `python3 scripts/ci/drop_policy.py --json`.
The gate counts two sites in each Rust file under `crates/`: a suppression of `let_underscore_must_use`, `unused_result_ok` or `let_underscore_future`, and a `let _name =` binding.
Clippy does not examine a `let _name =` binding, so it can drop a `Result` silently.
A file must not have more sites than `scripts/ci/drop_policy_baseline.json` permits. When you remove a site, lower the baseline.
Propagate the error with `?`. If a rollback fails after a first error, return the first error and keep the rollback error in it.

### Baselines that only go down

`drop-policy`, `panic-policy`, `wait-policy`, `state-policy` and `function-policy` use a baseline file.
The baseline records the sites that existed when the gate started.
A change must not add a site or make a recorded function larger.
When you remove a site or make a function smaller, the gate also fails until the baseline agrees.
Add `--lower` to the gate command to correct the baseline. For example, run `python3 scripts/ci/panic_policy.py --lower`.
`--lower` never raises a value and never adds a value.
If a merge makes a conflict in a baseline file, keep one side and run the gate with `--lower`.
If you move a recorded function to a different file, move its baseline entry by hand.

### panic-policy

Run `python3 scripts/ci/panic_policy.py --json`.
The gate counts `unwrap`, `expect`, panic macros and unchecked index operations in the library code of each crate.
It does not read tests. It cannot know that an index is always in range, so it counts each index.
Return a typed error with `?`. For a list or a string, use `get`, `first`, `strip_prefix` or an iterator.

### wait-policy

Run `python3 scripts/ci/wait_policy.py --json`.
A fixed wait is too short on a slow computer and too long on a fast computer.
Wait for the event: a signal, a channel, a `Condvar` or a process exit.
A time limit is not a fixed wait. Use `tokio::time::timeout`, or `sleep_until` with the deadline.
The gate also counts `processEvents`, because a nested event loop turn can delete the caller.

### state-policy

Run `python3 scripts/ci/state_policy.py --json`.
The gate finds these types of stateful code:

- A `<family>_machine.rs` file without a model in `specs/<family>`.
- A model whose `transitions.json` no Rust test loads. Such a model can become different from the code.
- An `enum` with a name that ends in `State` or `Phase`, outside a `*_machine.rs` file.
- A C++ file with more than 3 `bool` members. Two flags can disagree, but one state cannot.

Put the states and the step function in a Rust state machine. Then add its model, its table and its conformance test.
The gate reads names. It cannot find state that has a different name, so a reviewer must look for it.

### function-policy

Run `python3 scripts/ci/function_policy.py --json`.
A new function has a maximum of 60 lines. The rule comes from the NASA rule that a function fits on one page.
A function in `DATA_SAFETY_FILES` also has a maximum complexity of 15.
The list has the files for SQL safety, grid edits, import, restore and recovery. Add each new file of this type.
The complexity is one plus the number of branches: conditions, loops, match arms, `&&` and `||`.
The gate does not count the `?` operator of Rust.

### clang-tidy

The `choscordb-clang-tidy` target runs LLVM 23 clang-tidy on each first-party C++ file and accepts no finding.
`misc-no-recursion` rejects a function that calls itself. Use a loop with a list of the items to visit.
The configuration is in `.clang-tidy`. It turns off these checks:

| Check | Reason |
| --- | --- |
| `bugprone-easily-swappable-parameters` | It finds a parameter order, not a defect. |
| `bugprone-parent-virtual-call` | Three widgets must skip one Qt or design system class, for example to keep the layout of a message box. |
| `clang-analyzer-cplusplus.NewDeleteLeaks` | The analyzer does not know that a Qt parent deletes its children. |
| `clang-analyzer-optin.performance.Padding` and `performance-enum-size` | They save some bytes and do not find a defect. |
| `portability-avoid-pragma-once` | Each supported compiler has `#pragma once`. |

`tests/.clang-tidy` also turns off the null pointer and optional checks, because the analyzer does not know that `QVERIFY` stops a test.
It also permits an enum value that is out of range, because a test must send bad input.
It also permits an assignment in a condition, because `QTRY_VERIFY` must do the search again at each attempt.
It also permits a list that grows in a loop, because the speed of test data is not important.

### source-inventory

Run `python3 scripts/ci/source_inventory.py --json`.
Delete the dead code, or merge the copies into one shared helper.

### mutation

Run `python3 scripts/ci/quality.py mutation`. It is not a `fast` stage, because it takes a few minutes.
`cargo-mutants` changes one rule at a time in `safety.rs` and `reads_only.rs` of `sql-language`, and runs the tests again.
These files decide which SQL needs a confirmation and which SQL only reads.
Each `MISSED` line is a change that no test found. Add a test that fails on that change.
If no test can find the change, the code has no effect, so delete it.
When a new file gets a safety rule, add the file to `MUTATION_FILES` in `quality.py`.

### docs-policy

Run `python3 scripts/ci/docs_policy.py`.
On a pull request, CI also runs `docs_policy.py --changed --base origin/<base>`.
[Keep documentation current](README.md#keep-documentation-current) gives that rule and its escape line.
It checks the pages in `docs/`, the root pages, each `CLAUDE.md` and each skill page in `.claude/skills/`.
Read the [style guide](style-guide.md) for the rules of the text.

### comment-policy

Run `python3 scripts/ci/comment_policy.py`.
To delete the rejected comments, run `python3 scripts/ci/comment_policy.py --fix`.
Then run `cargo fmt --all`, `clang-format` and `ruff format`, and then `fast` again.
A deleted comment can change a lint result, for example `clippy::collapsible_if`.
The gate does not know shell heredocs, PowerShell here-strings or SQL dollar-quoted strings.
Do not put `#` or `--` lines in these constructs.

### crash-tests and crash-tests-long

These stages are not in `fast`. The full level runs `crash-tests`, and the weekly and release levels run `crash-tests-long` with more seeds.
They need Linux, `strace` and the permission to mount a small disk.
A failure names the seed, the system call and its number.
To repeat one seed, set `CHOSCORDB_CRASH_SEEDS`, for example `CHOSCORDB_CRASH_SEEDS=2 python3 scripts/ci/quality.py crash-tests`.
[Tests and fixtures](testing.md#crash-and-full-disk-tests) gives the rules that they check.

### tla-check, tla-traces and tla-faults

Install TLC one time with `python3 scripts/ci/tla.py install`.
Exit code 2 means that Java or the jar is missing. The message gives the install command.
Exit code 1 means that TLC found a violation, a table differs from its spec, or TLC rejected a trace.
`tla-faults` changes each model as `specs/<family>/faults.json` tells it, and TLC must reject each changed model.
If a model accepts a fault, its properties are too weak. Add the property that must find the fault.
Add one fault for each new property. `find` must match the model one time.
[Architecture](architecture.md#state-machines) gives the machines and the checks.

## Add a check for each new error

Each error that you find during work must have a deterministic check.

1. Find the gate or test that must find the error.
2. If a gate or test found it, fix the cause.
3. If no gate or test found it, write a check that fails on the error (red).
4. Fix the error. Make sure that the check passes (green).
5. Put the check in the correct location:
   - For an engine error, add a Rust test.
   - For a UI or bridge error, add a C++ test.
   - For a source, build or process error, add a gate in `scripts/ci/` with a `test_*.py` suite and a failing fixture.
6. Add a new gate to `FAST_STAGES` in `quality.py`, to the stage table and to [Gates](#gates).

A check gives the same result each time for the same files.
It does not use the network, the clock or random values.

### commit-policy

The CI workflow also checks the commit subjects of each pull request:

```sh
python3 scripts/ci/commit_policy.py --base origin/<base>
```

Each subject in `<base>..HEAD` must use Conventional Commits: `<type>(<scope>): <subject>` or `<type>: <subject>`.
The scope is optional. A `!` before the colon is permitted.
The permitted types are `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `style` and `test`.
A subject that starts with `Merge branch`, `Merge commit`, `Merge pull request` or `Merge remote-tracking branch` is permitted.
This check needs a base ref, so it is not a `fast` stage.

## Performance budgets

`scripts/performance/gate.py` measures the app and the engine, and compares them with `tests/performance/baseline.json`.
[Performance tests](testing.md#performance-tests) gives the scenarios.

| Level | Stage | What it checks |
| --- | --- | --- |
| Light | `rust-tests` | The load tests of `crates/core/tests/load` with small data. They fail when memory grows with the data. |
| Full | `performance-engine` | The instructions, the allocated memory and the peak memory of the engine |
| Full | `performance-app` | The memory of the app, a session with 30 tabs, and a limit of 100 ms for each event |
| Release | `performance-load` | The load tests with large data, and 32 PostgreSQL connections |
| Weekly | `performance-soak` and `performance-app-soak` | An engine session and an app session. Each has four hours, and they run at the same time. |

- The budgets do not use the elapsed time, because a shared computer does not give a stable time.
  Valgrind counts the instructions. The count changes less than 1% between two runs.
- `TOLERANCES` in `gate.py` gives the permitted increase for each metric. The gate ignores a difference of less than 1 MiB.
- The 100 ms limit uses the 90th percentile of the repeated actions, and the best of three runs. Thus one delay from the computer does not fail the gate.
- The limit becomes longer only on a computer that is slower than the baseline computer.
- If a budget fails, find the change that causes it.
- If the change explains the cost, record the new value with `--update` and give the reason in the pull request.
- If the gate prints `improved`, also record the new value. If not, a later change can lose the improvement.

Run the stages on Linux. The engine stage needs Valgrind, and the app stage needs `native-build`.

```sh
python3 scripts/ci/quality.py performance-engine
python3 scripts/ci/quality.py native-build performance-app
python3 scripts/performance/gate.py engine --update
```

## Batches

Each pull request goes into the branch `next` immediately, whatever its size. No workflow runs for it.
One pull request into `main` then runs the full suite one time for the batch.

| Pull request into | Checks that run |
| --- | --- |
| `next`, or another work branch | None. Run the light level on your computer first. |
| `main` | The full suite: each workflow in the table below that has a pull request trigger |

To merge a batch:

1. Merge the pull requests into `next`. Fix a conflict in the pull request.
2. Make a branch from the tip of `next`, and open a pull request from it into `main`.
   Thus `next` can take more changes, and they do not start the full suite again.
3. If a check fails, push the fix to the batch branch.
   Then merge the batch branch into `next`.
4. Merge the pull request with a merge commit. A squash makes the branches diverge.
5. Merge `main` into `next`.

- An urgent fix can go directly into `main`. It then runs the full suite alone.
- The batch finds a failure later than a check on each pull request. The commits on `next` show which change caused it.
- `Linux checks passed` is one result for all Linux jobs. It fails if a job fails, is cancelled or does not run.
- `scripts/ci/change_scope.py` skips the Rust and native Linux jobs only when a change touches documentation only.
- `test_workflows.py` makes sure that the Linux jobs run each fast stage. The exception is `rust-check`, because `rust-clippy` compiles the same targets.
- It also makes sure that a pull request or a push starts a workflow only on `main` or `master`.
- The full suite has no path filter, because a required check that does not start blocks the merge.
- Only a job that needs macOS runs on macOS, because GitHub gives few macOS runners. The other jobs run on Linux.
- The native Linux job also has a live PostgreSQL server, so the PostgreSQL tests of the app run there.
- Only a push to `main` writes the compiler cache, so a pull request cannot fill the cache storage.

## Release gate

`release-gate.yml` runs only the checks that no other run did for the release commit.
It builds the tagged packages, and it runs the heavy load, the crash tests and the dependency advisories.
It does not repeat the full suite or the [weekly checks](#weekly-checks). `release_evidence.py` makes sure that they are green:

- Each workflow of the full suite must have a green run on `main` for the exact release commit. If a run is in progress, the gate fails.
- The newest completed run of each weekly check on `main` must be green. It must not be older than 10 days.

Start it on the tag, not on a branch:

```sh
gh workflow run release-gate.yml --ref vX.Y.Z
```

- It refuses a ref that is not a stable `vX.Y.Z` tag on a commit of `main`.
- `Release gate passed` fails if one workflow fails, is cancelled or does not run.
- `publish.py` refuses a release when the newest gate run of the source commit is not green. A dry run does the same check.
- If `release_evidence.py` refuses the commit, it names the run. Fix the cause or run that workflow again. Then run the failed jobs of the gate again.
- A new push to `main` cancels the runs of the commit before it. Run the cancelled workflows again if that commit is the release commit.
- `test_workflows.py` makes sure that the gate calls each workflow, or that `release_evidence.py` requires its run.
- Only the macOS package needs a macOS runner. If GitHub drops that job, run the failed jobs of the gate again.
- The run also keeps the Windows and Linux candidates as artifacts.

## Weekly checks

These checks take too long for a batch or a release. They run each weekend on `main`:

| Workflow | Duration |
| --- | --- |
| `long-sessions.yml` | Four hours |
| `dynamic-analysis.yml` | Approximately one hour |
| `fuzz.yml` | Approximately one hour |

- The newest weekly run can be up to 10 days older than the release. Thus it does not always test the newest changes.
- For a release with a large change to memory, threads or file formats, start them on `main` before the tag:

```sh
gh workflow run long-sessions.yml --ref main
```

- A failed weekly check blocks the next release. After the fix is in `main`, start the workflow again.

## Workflows

`scripts/ci/test_workflows.py` checks the permissions, timeouts, pins, runners and live-server jobs of the workflows.

| Workflow | Triggers | Jobs |
| --- | --- | --- |
| `linux.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | Change scope, repository gates, Rust, native build and tests, app performance budgets, one result |
| `ci.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | macOS: Rust with the DuckDB integration, native build and tests. Linux: native static analysis |
| `database-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | PostgreSQL 17, MySQL 8.4 and MariaDB 11.4 integration |
| `coverage.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | Rust LCOV, C++ LCOV |
| `security.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, weekly, release gate, manual | Dependency review on pull requests, `cargo-deny` on the weekly, manual and release runs |
| `codeql.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, weekly, manual | CodeQL for Actions, C/C++, Python and Rust, without a build |
| `dynamic-analysis.yml` | Weekly, manual | ASan and UBSan, timing stress, on Linux |
| `crash-tests.yml` | Weekly, release gate, manual | Crash and full-disk tests with more seeds |
| `fuzz.yml` | Weekly, manual | Damaged input for each fuzz target, ten minutes each |
| `performance.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, weekly, release gate, manual | Engine performance budgets. The weekly run, the manual run and the release gate also run the heavy load. |
| `long-sessions.yml` | Weekly, manual | The engine session and the app session of four hours |
| `windows.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | Native build and tests on Windows |
| `oracle-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | Oracle 23ai Free integration |
| `sqlserver-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | SQL Server 2022 integration |
| `clickhouse-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | ClickHouse 26.12 integration |
| `network-matrix.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | SSL modes, SSH tunnels and network faults of each network driver, with real servers |
| `duckdb-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | DuckDB integration on Linux and Windows, with the engine that ChoscorDB downloads. On Linux, also AddressSanitizer |
| `compatible-servers-integration.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | CockroachDB, YugabyteDB and TiDB integration |
| `macos-package.yml` | Release gate, manual | Builds, installs and starts the macOS package on macOS 26 |
| `mutation.yml` | Pull requests into `main` or `master`, pushes to `main` or `master`, manual | Mutation tests of the SQL safety rules |
| `release-gate.yml` | Manual on a release tag | The packages, the short release checks, the green runs on `main`, one result |
| `cross-platform-release.yml` | Pull requests into `main` or `master`, release gate, manual with a tag | Windows x64 package, Linux x86_64 AppImage |

- The macOS Rust and native jobs set `MACOSX_DEPLOYMENT_TARGET=14.4`, the minimum of Qt 6.12. This does not prove that ChoscorDB starts on macOS 14.4.
- C++ coverage and static analysis run on Linux. They do not examine the Objective-C++ files (`*.mm`). The macOS native job compiles and tests those files.
- `.github/actions/duckdb-tests` runs the DuckDB integration tests. The macOS Rust job uses it too, so each batch needs only two macOS runners.
- `.github/actions/linux-native` installs the Linux build libraries, Qt and LLVM 23 for each native Linux job.
- In static analysis, `choscordb-clang-tidy` and `choscordb-header-check` block and `choscordb-iwyu` is advisory.
- `macos_package_check.py` uses an ad hoc signature and the rehearsal identity. It does not check the Developer ID signature or notarization.
- `coverage_policy.py` rejects line coverage below `scripts/ci/coverage_baseline.json`. Increase the minimum when coverage increases. Do not decrease it to get a green check.
- Do not add the Rust and C++ percentages together.
- The sanitizers in `dynamic-analysis.yml` instrument first-party C++ only. `duckdb-integration.yml` instruments the unsafe Rust code that calls DuckDB, and `fuzz.yml` instruments all Rust code of the fuzz targets.
- `fuzz.yml` names only the target that has a fault, because the logs are public. Read [Fuzz tests](testing.md#fuzz-tests) to find the fault on your computer.
- The timing stress job has four shards. Each shard takes each fourth CTest entry and repeats it 20 times.
- Read [Tests and fixtures](testing.md) to run the database fixtures on your computer.
- Read [Windows and Linux release](release-windows-linux.md) for the release workflow.
- On a pull request, CI also runs `commit_policy.py` against the base branch. It rejects a subject that is not a Conventional Commit.
  It permits the temporary merge commit that GitHub makes for a pull request. That commit does not go into a branch.
- CodeQL uses `build-mode: none`, so it does not build the app. Swift is out of scope, because the only Swift file is a verify helper script.
- CodeQL runs on `ubuntu-24.04`, because it needs no macOS tool. GitHub cancels a job that gets no macOS runner.

## Tool versions

| Tool | Where it is pinned |
| --- | --- |
| Rust | `rust-toolchain.toml` |
| Python, Java | Workflow files |
| Qt, LLVM, actionlint, cargo-deny, cargo-mutants | `scripts/ci/quality.py` |
| QScintilla | `scripts/ci/bootstrap_qscintilla.py` |
| aqtinstall, CMake, Ninja, Ruff | `scripts/ci/requirements.txt` |
| TLC (`tla2tools.jar`) | `scripts/ci/tla.py` |
| cargo-llvm-cov, lcov2xml | `coverage.yml` |

Dependabot proposes weekly updates for Cargo, pip and GitHub Actions. It never merges them automatically.

## QScintilla bootstrap

`scripts/ci/bootstrap_qscintilla.py` builds QScintilla from the pinned Riverbank source archive into an isolated prefix.
It does not change the system Qt installation.
To build it for a local Qt 6.12 or later, run:

```sh
python3 scripts/ci/bootstrap_qscintilla.py \
  --qmake /path/to/qt/bin/qmake \
  --prefix build/ci/qscintilla-local \
  --work build/ci/qscintilla-local-source \
  --jobs 2
```

## Native analysis on your computer

```sh
cmake --preset clang-tidy
cmake --build --preset clang-tidy --target choscordb-clang-tidy choscordb-header-check
cmake --preset sanitizers && cmake --build --preset sanitizers
ctest --preset sanitizers
cmake --preset coverage && cmake --build --preset coverage
cmake --build --preset coverage --target choscordb-cpp-coverage
cmake --preset iwyu && cmake --build --preset iwyu --target choscordb-iwyu
```

Clang also uses `-Wmissing-designated-field-initializers`, and macOS builds define the `unix` and `linux` macros.
Thus a macOS build finds some GCC errors before the Linux build does.
The Rust job in `linux.yml` runs Clippy, because the macOS jobs do not compile the Linux code.

## Dependency licenses

`deny.toml` owns the accepted Cargo licenses and the exceptions for each crate.
Do not expand the policy automatically.
The release notices must include the text of each reviewed license.
`cargo-deny` does not check Qt or QScintilla. QScintilla is GPL-3.0-only, and both stay dynamically linked.
