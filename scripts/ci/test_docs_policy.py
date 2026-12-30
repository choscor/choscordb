from pathlib import Path
import subprocess
import tempfile
import unittest

import docs_policy


class DocsPolicyTest(unittest.TestCase):
    def tree(self, files):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        files = {
            "CLAUDE.md": "# Rules\n",
            ".claude/skills/release/macos.md": "# macOS\n\n## Add a profile\n",
            **files,
        }
        for name, text in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        return root

    def rules(self, files):
        return [item["rule"] for item in docs_policy.violations(self.tree(files))]

    def test_rejects_each_type_of_loose_document(self):
        loose = [
            "NOTES",
            "crates/driver-sqlite/README.md",
            "desktop/guide.HTML",
            "docs/architecture.md",
            "examples/readme.rst",
            "specs/design.pdf",
            "todo.txt",
        ]
        found = docs_policy.violations(self.tree(dict.fromkeys(loose, "text\n")))
        self.assertEqual(
            [(item["path"], item["rule"]) for item in found],
            [(name, "loose document") for name in loose],
        )

    def test_keeps_agent_contribution_license_tool_and_vendored_files(self):
        kept = [
            ".claude/skills/release/SKILL.md",
            ".github/pull_request_template.md",
            "CHANGELOG.md",
            "CMakeLists.txt",
            "CONTRIBUTING.md",
            "LICENSE",
            "README.md",
            "crates/fuzz-targets/corpus/profile_store/history",
            "crates/driver-mysql/third_party/mysql_async/README.md",
            "desktop/design_system/CLAUDE.md",
            "desktop/resources/fonts/OFL.txt",
            "scripts/ci/requirements.txt",
        ]
        self.assertEqual(self.rules(dict.fromkeys(kept, "text\n")), [])

    def test_ignored_files_are_not_repository_pages(self):
        self.assertEqual(
            self.rules({".gitignore": "/build/\n", "build/report.md": "text\n"}), []
        )

    def test_rejects_missing_link_targets_paths_and_anchors(self):
        found = docs_policy.violations(
            self.tree(
                {
                    "README.md": "See [the guide](docs/missing.md).\n"
                    "Read `docs/gone.md` first.\n"
                    "See [profiles](.claude/skills/release/macos.md#remove-a-profile).\n"
                }
            )
        )
        self.assertEqual(
            [(item["path"], item["line"], item["rule"]) for item in found],
            [
                ("README.md", 1, "broken link"),
                ("README.md", 2, "broken link"),
                ("README.md", 3, "broken link"),
            ],
        )

    def test_accepts_existing_links_anchors_and_external_urls(self):
        self.assertEqual(
            self.rules(
                {
                    "README.md": "See [profiles](.claude/skills/release/macos.md#add-a-profile).\n"
                    "Read [Qt](https://www.qt.io).\n",
                    "CONTRIBUTING.md": "# Build\n\nSee [the index](README.md).\n",
                }
            ),
            [],
        )

    def test_rejects_long_descriptive_sentence_and_long_step(self):
        long = " ".join(["word"] * 26) + "."
        step = " ".join(["word"] * 21) + "."
        found = docs_policy.violations(
            self.tree(
                {
                    "CONTRIBUTING.md": f"# Build\n\n{long}\n\n1. {step}\n- {step}\n",
                }
            )
        )
        self.assertEqual(
            [(item["line"], item["rule"]) for item in found],
            [
                (3, "long sentence"),
                (5, "long step"),
                (6, "long step"),
            ],
        )

    def test_accepts_sentences_at_the_limits_and_skips_code_tables_and_headings(self):
        descriptive = " ".join(["word"] * 25) + "."
        step = " ".join(["word"] * 20) + "."
        many = " ".join(["word"] * 40)
        self.assertEqual(
            self.rules(
                {
                    "CONTRIBUTING.md": f"# {many}\n\n{descriptive} {descriptive}\n\n"
                    f"1. {step}\n\n```sh\n{many}\n```\n\n| {many} |\n|---|\n\n"
                    f"Run `{many}` now.\n"
                    f"Read [{' '.join(['word'] * 3)}](https://example.org/{'a/' * 30}).\n",
                }
            ),
            [],
        )

    def test_sentence_spans_lines_and_reports_its_first_line(self):
        found = docs_policy.violations(
            self.tree(
                {
                    "CONTRIBUTING.md": "# Build\n\n"
                    + " ".join(["word"] * 13)
                    + "\n"
                    + " ".join(["word"] * 13)
                    + ".\n"
                }
            )
        )
        self.assertEqual(
            [(item["line"], item["rule"]) for item in found], [(3, "long sentence")]
        )

    def test_marker_with_reason_exempts_line_and_marker_without_reason_fails(self):
        long = " ".join(["word"] * 26) + "."
        self.assertEqual(
            self.rules(
                {
                    "CONTRIBUTING.md": f"# Build\n\n<!-- docs-ok: quoted license text -->\n{long}\n\n"
                    f"{long} <!-- docs-ok: legal name of a standard -->\n",
                }
            ),
            [],
        )
        self.assertEqual(
            self.rules({"CONTRIBUTING.md": f"# Build\n\n<!-- docs-ok: -->\n{long}\n"}),
            ["marker without reason", "long sentence"],
        )

    def test_scans_nested_agent_guides_and_skill_pages(self):
        long = " ".join(["word"] * 26) + "."
        found = docs_policy.violations(
            self.tree(
                {
                    "desktop/design_system/CLAUDE.md": f"{long}\n",
                    ".claude/skills/release/SKILL.md": f"# Release\n\n{long}\n",
                    ".claude/skills/release/features/run.md": f"{long}\n",
                }
            )
        )
        self.assertEqual(
            [(item["path"], item["rule"]) for item in found],
            [
                (".claude/skills/release/SKILL.md", "long sentence"),
                (".claude/skills/release/features/run.md", "long sentence"),
                ("desktop/design_system/CLAUDE.md", "long sentence"),
            ],
        )

    def test_skill_front_matter_values_are_separate_sentences(self):
        at_limit = " ".join(["word"] * 25) + "."
        found = docs_policy.violations(
            self.tree(
                {
                    ".claude/skills/a/SKILL.md": "---\nname: a-skill\n"
                    f"description: {at_limit}\n---\n\n# A\n",
                    ".claude/skills/b/SKILL.md": "---\nname: b\n"
                    f"description: word {at_limit}\n---\n",
                }
            )
        )
        self.assertEqual(
            [(item["path"], item["line"]) for item in found],
            [(".claude/skills/b/SKILL.md", 3)],
        )

    def test_fenced_examples_may_name_new_doc_paths(self):
        self.assertEqual(
            self.rules({"CONTRIBUTING.md": "# Build\n\n```sh\nmkdir docs/new\n```\n"}),
            [],
        )


if __name__ == "__main__":
    unittest.main()
