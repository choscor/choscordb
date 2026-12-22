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
[Continuous integration and quality gates](docs/ci.md) gives the commands, the stages and the fixes.
If a tool is missing, `quality.py` shows its install command.
The feed signature tests need OpenSSL 3 on `PATH`. On macOS, install `openssl@3`.

- Never weaken a test to hide a race.
- Required tests run one time. Do not add a retry.
- If you remove a gate for a short time, record the reason and the tracking issue.

## Documentation

[Keep documentation current](docs/README.md#keep-documentation-current) gives the documentation rule for each change.

## Limits of desktop evidence

CTest uses `QT_QPA_PLATFORM=offscreen`.
It checks widget and model behavior.
It does not check a real window manager, accessibility, installers, packages, signatures or end-user performance.
A local pass does not prove that the GitHub jobs pass.
Keep this difference clear in pull requests, release notes and handoffs.
