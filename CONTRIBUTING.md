# Contributing to ChoscorDB

You can create an issue to report a bug or to suggest a change.
ChoscorDB does not accept external pull requests.
The maintainer makes the changes and opens the pull requests.

## Pull requests

- Keep each change small enough to explain and verify alone.
- Add tests for the behavior. Do not add unrelated cleanup.
- Write the title as `<type>(<scope>): <imperative summary>`, for example `fix(desktop): Keep SQL editor focus after reconnect`.
- Write the body with the [pull request template](.github/pull_request_template.md).
- The automated quality gates are the required review.

## Checks

Run `python3 scripts/ci/quality.py light` before each pull request.
For a C++ or desktop change, also build the app and run the CTest targets that the change affects.
Open the pull request into `next`. The full suite runs when a batch goes into `main`.
`python3 scripts/ci/quality.py --help` lists the stages. Each finding names its file, its line and the fix.
If a tool is missing, `quality.py` shows its install command.
The feed signature tests need OpenSSL 3 on `PATH`. On macOS, install `openssl@3`.

- Never weaken a test to hide a race.
- Required tests run one time. Do not add a retry.
- If you remove a gate for a short time, record the reason and the tracking issue.

## Source of truth

The code is the only source of truth. The repository has no documentation pages and no code comments.
`docs_policy.py` rejects a new page, and `comment_policy.py` rejects a new comment.
Put the meaning in names, types, error messages and tests. Put the reason for a change in the commit message.

## Build

You need CMake 3.28 or later, Ninja, a C++23 compiler and rustup.
On Linux, also install `pkg-config`, `libdbus-1-dev` and `libssl-dev`.
These commands install the pinned Qt and QScintilla in `build/ci`, then build and test the app:

```sh
python3 -m pip install -r scripts/ci/requirements.txt
python3 scripts/ci/quality.py native-dependencies
python3 scripts/ci/quality.py native-build native-tests
```

On macOS, you can also use the Homebrew libraries:

```sh
brew install qtbase qtsvg qscintilla2 ninja cmake
cmake --preset dev -DCMAKE_PREFIX_PATH=/opt/homebrew
cmake --build --preset dev
ctest --preset dev
open build/dev/choscordb.app
```

- To keep test data away from your data, set `CHOSCORDB_TEST_DATA_DIR` to an absolute folder path. Passwords still go to the system credential store.
- To make a sample SQLite database, run `python3 scripts/dev/demo_sqlite.py`.
- If `sccache` is on `PATH`, the build uses it. Do not share build directories between worktrees.

## Test levels

| Level | When | What must be green |
| --- | --- | --- |
| Light | Before a pull request goes into `next` | `quality.py light` and the CTest targets that the change affects. |
| Full | Before a batch goes into `main` | Each workflow that has a pull request trigger. |
| Weekly | Each weekend, on `main` | `dynamic-analysis.yml` and `fuzz.yml`. |
| Release | Before a release is public | `release-gate.yml` on the release tag. |

The live database tests have the `#[ignore]` attribute and need a server.
The scripts in `scripts/integration/` start one, and each `*-integration.yml` workflow gives the image, the variables and the test command.

## Merge a batch into main

1. Merge the pull requests into `next`. Fix a conflict in the pull request.
2. Make a branch from the tip of `next`, and open a pull request from it into `main`.
   Thus `next` can take more changes, and they do not start the full suite again.
3. If a check fails, push the fix to the batch branch.
   Then merge the batch branch into `next`.
4. Merge the pull request with a merge commit. A squash makes the branches diverge.
5. Merge `main` into `next`.

- An urgent fix can go directly into `main`. It then runs the full suite alone.

## Limits of desktop evidence

CTest uses `QT_QPA_PLATFORM=offscreen`.
It checks widget and model behavior.
It does not check a real window manager, accessibility, installers, packages, signatures or end-user performance.
A local pass does not prove that the GitHub jobs pass.
Keep this difference clear in pull requests, release notes and handoffs.
