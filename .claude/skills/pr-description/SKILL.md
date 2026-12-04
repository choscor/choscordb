---
name: pr-description
description: Draft or revise a ChoscorDB pull request title and body from the actual changes and verification evidence. Use when preparing a PR for review or updating its description after the diff changes.
---

# Pull request description

[CONTRIBUTING.md](../../../CONTRIBUTING.md) gives the title form. The [PR template](../../../.github/pull_request_template.md) gives the body sections.
Write for a reviewer who did not follow the work.

1. Read the actual base and diff, the changed tests and docs, and the related issue. If the base is unknown, name the range that you read. Do not describe unrelated working-tree changes.
2. Give the title one specific outcome. Use a scope that a contributor knows, such as `desktop`, `core`, `ci` or `docs`.
3. In the body, give the problem, then the behavior and design changes. Name tradeoffs, compatibility effects and where to focus review. Do not claim more than the diff does.
4. Give only verification that you know happened. Keep local results separate from CI. For desktop UI, say what you inspected visually and in which themes.
5. Remove the template prompts and the empty sections. Check the description again when the diff changes.

Return a title and a Markdown body that the user can paste. Create or edit a remote PR only when the user asks.
