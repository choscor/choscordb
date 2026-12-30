---
name: release-new-version
disable-model-invocation: true
description: Release ChoscorDB with three verified platform packages from one tag, signed update feeds, and complete GitHub Release publication. Also resume a macOS build from its verified manifest.
---

# Release ChoscorDB

The procedure, the commands and the publication rules are in these pages. Follow them in order:

1. [macOS release](macos.md): version, package, verify, tag, notes and publisher.
2. [Windows and Linux release](windows-linux.md): candidates, clean-machine checks, update key and feed deployment.
3. [Release rules and lessons](lessons.md): checks before the tag, tag replacement and rollout report.

The scripts refuse most unsafe steps. Do not work around a refusal; find its cause.

## Scope and authorization

Find the requested version and the scope: preparation only, upload of an existing build, or the full release.
A request to release end to end authorizes the release commit, the upload, the tag push and the GitHub Release.
Carry it through without asking again for the same permission.
An upload-only request does not authorize a tag or a GitHub Release.
If the scope is missing, prepare the notes and the verified packages, then ask for the publication decision.

- Use the checked-out repository and its configured remote. Never write a maintainer path, account or private URL into this skill or into public files.
- Keep credentials in Keychain, tool configuration or environment variables, outside Git.
- Fetch the remote and check for divergence before a release change. Do not reset, stash, discard or commit unrelated work.
- Treat a network or authentication failure as an error, not as a missing tag or Release.
- Replace an unpublished tag only with explicit user approval. [Tags and assets](lessons.md#tags-and-assets) gives the procedure.

## New build or existing build

For a new build, draft the `## [X.Y.Z]` changelog section from the actual changes since the previous release tag.
Verify each claim against the diff. Do not paste raw commit bodies, private issues, database examples or internal notes.
Show the draft while the checks run, and apply the edits that the user gives.
Stage only the version, the lockfile, the changelog and release fixes, with explicit paths.

For an existing build, select its manifest explicitly.
Do not change its version, build it again or tag the current HEAD.
Use its `source_commit` and get quality evidence for that exact commit.

## Release gate

`release-gate.yml` runs only the checks that no other run did for the release commit.
It builds the tagged packages, and it runs the heavy load, the crash tests and the dependency advisories.
It does not repeat the full suite or the weekly checks (`dynamic-analysis.yml` and `fuzz.yml`). `release_evidence.py` makes sure that they are green:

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
- For a large change to memory, threads or file formats, start the two weekly workflows on `main` before the tag.

## Public content

`verify` checks only for local build paths. It is not a secret scanner.
Also inspect the tracked changes, the notes, the appcast and the bundled content for credentials, local paths, private endpoints and real connection data.
If you find a leak, fix the source and build again. Do not edit a signed package. Do not print a suspected secret.

## Release notes layout

Write the notes in an ignored file under `build/`, from the changelog at the manifest `source_commit`.
Do not change the format of `CHANGELOG.md`.

1. Start with `# X.Y.Z` alone, then `Released: YYYY-MM-DD` with the intended publication date.
2. Put user-facing changes under `## Features`, `## Improvements` and `## Fixes`, in that order.
3. Then add `## Security`, `## Upgrade notes` and `## Known issues`, in that order, only with verified content.
4. End with `## Downloads and requirements`: the platform requirements and the three versioned package links from the manifest release base URL.

- Features are new capabilities. Improvements change existing behavior or usability. Fixes correct unexpected behavior.
- Write short bullets about the user effect. Merge related changes. Give the platform or scope where it applies.
- Put each user action in Upgrade notes, also when a change above lists it.
- State that the Windows installer is unsigned and that Windows can warn about it or block it.
  State that the update signature gives no SmartScreen reputation.
- Add a DMG SHA-256 only when you verified it. Do not link to local or unpublished files.
- Do not publish an empty heading, a placeholder bullet, an unverified condition or a raw log.

The publisher does not check the text. Before the real publisher run, check the version, the date, the requirements and the links again.

## Report

Report these items:

- The version and the exact source commit.
- The checks, and the rollout evidence that is still pending.
- The links of the DMG, the Windows installer, the AppImage and the Pages feeds.
- The tag push result, and the GitHub Release link or its draft status.

Keep the completed steps separate from the incomplete steps.
Do not put credential names, private paths or raw provider diagnostics in the notes.
