# Release rules and lessons

This page gives the release rules that come from earlier release failures.
Apply them to each release.
For the procedures, read [macOS release](macos.md) and [Windows and Linux release](windows-linux.md).

## Find platform failures before the tag

Do focused platform checks on a preparation branch before you select the release commit.
Keep diagnostic runs separate from release candidates.
After a fix, all three release packages must come from the same final tagged commit.
A passing diagnostic branch does not replace the native gates of that commit.

### Windows installer

Run the Windows installer rehearsal before the expensive macOS package and before the tag.
The workflow runs `scripts/release/test_windows_installer_integration.py` on each Windows job.
It covers first install, upgrade, failed startup, registration failure and rollback.

- Give each silent NSIS error dialog an explicit `/SD IDOK`.
- Keep the abort path and the rollback path.
- Leave the staging directory before you rename it, because Windows cannot rename the current directory.
- Treat a startup-failure case as tested only when the new executable really started.

### Production updater configuration

Check the production updater configuration before a long build.
The check must use the real pinned key and the canonical repository and feed URL.
Run `python -m unittest scripts/ci/test_windows_linux_updater_config.py`.
That test runs the real `cmake -P` validation.

- The CMake regex engine does not accept a `{43}` repetition.
- Validate a key with an explicit length check and an allowed-character and padding check.
- Keep the configuration regressions in `scripts/ci/test_windows_linux_updater_config.py`.

## Tags and assets

The verified macOS manifest, both candidate receipts and the remote tag must name one exact source commit.

- Replace an unpublished tag only when the user explicitly authorizes it.
- Use an exact `--force-with-lease` against the tag object that you observed.
- Then verify the peeled commit of the new tag.
- Build and verify fresh packages for all three platforms from the new commit.
- Never change a published tag.
- Never change the bytes of a published asset.
- Fix a problem in a published release with a new version.

`publish.py` owns the draft, asset and retry rules. Do not publish with manual `gh` commands.
GitHub can show a new draft some seconds late. `publish.py` waits for it for 30 seconds, and then stops. A retry is safe.
[Release scope](macos.md#release-scope) names the only three public assets.

## Complete the feed rollout

GitHub Release publication and Pages feed deployment are two separate steps.
The macOS appcast and the signed Windows and Linux JSON feeds are on GitHub Pages.
They refer to the immutable package URLs of the GitHub Release.
Advance all three feeds together, after you verify the public packages.
Until the deployment completes, an installed copy of ChoscorDB can show the previous feed entry as the newest version.

- Announce completion only when the public Release has exactly three verified package assets.
- All three live signed feeds must also show the selected version.
- If the Release and the feeds do not agree, report the gap explicitly.
- Report a partial rollout honestly.
- Keep a published Release separate from feeds that are not complete in the report.
- After a network failure, retry with the same verified inputs.

## Evidence

Record manual clean-machine checks and update checks separately from automated evidence.
A maintainer attestation is not an observed pass or a supplied log.
If a required check is not done, record it as pending.
Do not invent a pass or silently waive a check.
