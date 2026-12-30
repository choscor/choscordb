# Repository instructions

ChoscorDB is a native SQL client. The Rust engine owns all behavior. The Qt 6 Widgets frontend in C++ owns only presentation.
The gates in `scripts/ci/` enforce the mechanical rules. This file gives only the rules that a gate cannot check.
Write this file in ASD-STE100 Simplified Technical English.

## Done

- Run `python3 scripts/ci/quality.py light`. Fix each finding that your change adds or touches. Report the older findings.
- For a native change, also build and run the applicable CTest targets.
- Before you push, run `python3 scripts/ci/commit_policy.py --base origin/next`.
- Open the pull request into `next`. `CONTRIBUTING.md` gives the test levels for `next`, `main` and a release.

## Source of truth

- The code is the only source of truth. Do not write documentation pages or code comments.
- Put the meaning in names, types, error messages and tests. Put the reason for a change in the commit message.
- `docs_policy.py` permits only the pages in its `KEPT_PAGES`. `comment_policy.py` permits only the directives that a tool reads.

## Ownership

- Put all behavior in safe Rust: rules, validation, limits, defaults, policy messages, stored data and the order of rows.
- C++ collects input, shows results and shows each Rust error. It does not check a Rust rule again.
- Existing engine behavior in C++ is migration work. Do not use it as an example. When you change it, move it to Rust.
- `cpp_ownership.py` finds only literal drift. Examine changed C++ for engine behavior that it cannot find.
- Screens, models and widgets use the Rust engine only through `EngineAdapter`.
- If two layers need the same type, move the type down to the lower layer.
- If new behavior needs a trait, add a Rust trait. Put the differences between drivers in Rust traits and DTOs.
- Do not add a feature to one driver only. If a driver cannot support it, return a typed Rust error.
- Use unsafe Rust only at an FFI boundary. Put it in one small module with a safe API and a test.

## Failures

- Return a typed error to the caller. Do not replace a failure with a default value, an empty result or a log line.
- Do not panic for a failure that can occur at run time. Do not let a panic cross the bridge.
- Do not show a success message for a failed or partial operation.
- If a gate or a test fails, find the cause. Do not retry it blindly or only increase a timeout.

## Consistency

- Give one feature the same UI, labels, shortcuts and behavior on each screen and for each driver.
- Before you add a screen, find a sibling screen. Use its pattern.
- Before you write code, search for an existing helper, component or Rust function. Use it.
- Write each rule in one location. If two copies have the same contract, merge them.
- Keep the object names, accessibility names, focus and signals.
- Work for each paint, keystroke or signal must not increase with the quantity of data.
