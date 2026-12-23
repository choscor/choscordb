import unittest

from policy_fixture import findings
from state_policy import POLICY

MACHINE = {"crates/core/src/lamp_machine.rs": "pub enum LampState { Off, On }\n"}
MODEL = {
    "specs/lamp/Lamp.cfg": "SPECIFICATION Spec\n",
    "specs/lamp/transitions.json": "{}\n",
}
LOADED = {"crates/core/tests/lamp.rs": 'fn a() { table::load("lamp"); }\n'}
INCLUDED = {
    "crates/core/tests/lamp.rs": 'include_str!("../../../specs/lamp/transitions.json")\n'
}
UNPROVEN = "new state machine without a checked model"
UNCOMPARED = "new model that no Rust test compares with the code"


class StatePolicyTest(unittest.TestCase):
    def rules(self, *parts):
        files = {path: text for part in parts for path, text in part.items()}
        return [rule for _, _, rule in findings(POLICY, files)]

    def test_accepts_a_machine_with_a_model_and_a_conformance_test(self):
        for test in (LOADED, INCLUDED):
            with self.subTest(test=test):
                self.assertEqual(self.rules(MACHINE, MODEL, test), [])

    def test_rejects_a_machine_without_a_model(self):
        self.assertEqual(self.rules(MACHINE), [UNPROVEN])
        self.assertEqual(self.rules(MACHINE, LOADED), [UNPROVEN])

    def test_rejects_a_model_that_no_test_compares(self):
        self.assertEqual(self.rules(MACHINE, MODEL), [UNPROVEN, UNCOMPARED])

    def test_rejects_a_model_that_tlc_does_not_check(self):
        unchecked = {"specs/lamp/transitions.json": "{}\n"}
        self.assertEqual(self.rules(MACHINE, unchecked, LOADED), [UNPROVEN, UNCOMPARED])

    def test_rejects_a_state_enum_outside_a_machine(self):
        for name in ("State", "JobState", "Phase"):
            with self.subTest(name=name):
                code = {"crates/core/src/a.rs": f"enum {name} {{ Idle, Busy }}\n"}
                self.assertEqual(
                    self.rules(code),
                    [f"{name}: new state enum outside a state machine"],
                )

    def test_accepts_a_state_enum_in_a_test_and_a_statement_enum(self):
        code = (
            "enum Statement { A }\n#[cfg(test)]\nmod tests {\n    enum State { A }\n}\n"
        )
        self.assertEqual(self.rules({"crates/core/src/a.rs": code}), [])

    def test_rejects_more_than_three_flags_in_cpp(self):
        flags = {
            "desktop/app/a.h": "class A {\n"
            "    bool busy_ = false, dirty_ = false;\n"
            "    bool open_{false};\n"
            "    bool ready_;\n"
            "};\n"
        }
        self.assertEqual(
            self.rules(flags), ["new state flag in C++ (4, the limit is 3)"] * 4
        )

    def test_accepts_three_flags_and_functions(self):
        flags = {
            "desktop/app/a.h": "class A {\n"
            "    bool busy_ = false, dirty_ = false;\n"
            "    bool open_ = false;\n"
            "    bool isOpen() const;\n"
            "    int count_ = 0;\n"
            "};\n"
        }
        self.assertEqual(self.rules(flags), [])

    def test_the_repository_matches_its_baseline(self):
        self.assertEqual(POLICY.violations(), [])


if __name__ == "__main__":
    unittest.main()
