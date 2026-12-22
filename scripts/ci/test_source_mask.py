import unittest

from comment_policy import CPP, RUST
from source_mask import masked, without_test_items


class SourceMaskTest(unittest.TestCase):
    def test_masking_keeps_offsets_and_hides_strings(self):
        text = 'let a = "x[0]";\nlet b = r#"y.unwrap()"#; // z[1]\nlet c = d[2];\n'
        code = masked(text, RUST)
        self.assertEqual(len(code), len(text))
        self.assertEqual(code.count("\n"), text.count("\n"))
        self.assertNotIn("x[0]", code)
        self.assertNotIn("unwrap", code)
        self.assertNotIn("z[1]", code)
        self.assertIn("d[2]", code)

    def test_masking_keeps_a_rust_lifetime_and_hides_a_brace_character(self):
        code = masked("fn a<'a>(b: &'a str) { b.find('{') }", RUST)
        self.assertEqual(code.count("{"), 1)
        self.assertIn("<'a>", code)

    def test_masking_hides_a_raw_cpp_string(self):
        self.assertEqual(masked('f(R"(a{b)"); g();', CPP).count("{"), 0)

    def test_test_items_are_blank(self):
        code = without_test_items(
            "fn a() { b[0]; }\n#[cfg(test)]\nmod tests {\n fn c() { d[0]; }\n}\nfn e() {}\n"
        )
        self.assertIn("b[0]", code)
        self.assertNotIn("d[0]", code)
        self.assertIn("fn e()", code)
        self.assertEqual(code.count("\n"), 6)


if __name__ == "__main__":
    unittest.main()
