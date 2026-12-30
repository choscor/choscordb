import re
import tomllib
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


class RustPolicyTests(unittest.TestCase):
    def test_workspace_denies_first_party_unsafe_and_debug_placeholders(self):
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())

        self.assertNotIn("rust-version", workspace["workspace"]["package"])
        self.assertEqual(workspace["workspace"]["lints"]["rust"]["unsafe_code"], "deny")
        self.assertEqual(workspace["workspace"]["lints"]["rust"]["warnings"], "deny")
        for lint in (
            "dbg_macro",
            "todo",
            "unimplemented",
            "allow_attributes_without_reason",
            "undocumented_unsafe_blocks",
            "unused_result_ok",
            "let_underscore_must_use",
        ):
            self.assertEqual(workspace["workspace"]["lints"]["clippy"][lint], "deny")

    def test_every_first_party_crate_inherits_workspace_lints(self):
        manifests = sorted((ROOT / "crates").glob("*/Cargo.toml"))
        self.assertTrue(manifests)
        for manifest in manifests:
            with self.subTest(manifest=manifest.relative_to(ROOT)):
                crate = tomllib.loads(manifest.read_text())
                self.assertEqual(crate.get("lints"), {"workspace": True})

    def test_every_sqlite_connection_turns_the_step_counters_off(self):
        opened = re.compile(r"\b(?:Connection|Db)::open(?:_in_memory|_with_flags)?\(")
        quiet = re.compile(r"\bquiet\b")
        found = 0
        for source in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
            text = source.read_text()
            if "rusqlite" not in text or "fuzz-targets" in source.parts:
                continue
            text = re.sub(r"^use .*?;$", "", text, flags=re.M | re.S)
            opens = len(opened.findall(text.split("#[cfg(test)]")[0]))
            found += opens
            with self.subTest(source=source.relative_to(ROOT)):
                self.assertLessEqual(opens, len(quiet.findall(text)))
        self.assertGreater(found, 0)

    def test_cargo_resolves_without_the_compiler_cache_script(self):
        config = tomllib.loads((ROOT / ".cargo" / "config.toml").read_text())
        cache = tomllib.loads((ROOT / ".cargo" / "compiler-cache.toml").read_text())

        self.assertNotIn("rustc-wrapper", config["build"])
        self.assertEqual(
            config["include"], [{"path": "compiler-cache.toml", "optional": True}]
        )
        wrapper = ROOT / cache["build"]["rustc-wrapper"]
        self.assertTrue(wrapper.is_file())


if __name__ == "__main__":
    unittest.main()
