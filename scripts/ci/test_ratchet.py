from pathlib import Path
import unittest

from ratchet import Kind, Measure, Ratchet


def ratchet(values, limit=0):
    return Ratchet(
        title="Test policy",
        description="",
        failure="",
        baseline=Path("test_baseline.json"),
        kinds={"size": Kind("large item", "split it", limit)},
        measure=lambda _root: {
            path: {key: Measure(value, (7,)) for key, value in items.items()}
            for path, items in values.items()
        },
    )


class RatchetTest(unittest.TestCase):
    def rules(self, values, baseline, limit=0):
        return [
            (item["path"], item["line"], item["rule"])
            for item in ratchet(values, limit).violations(None, baseline)
        ]

    def test_a_new_site_fails(self):
        self.assertEqual(
            self.rules({"a": {"size": 1}}, {}), [("a", 7, "new large item")]
        )

    def test_a_recorded_site_passes(self):
        self.assertEqual(self.rules({"a": {"size": 2}}, {"a": {"size": 2}}), [])

    def test_growth_over_the_recorded_value_fails(self):
        self.assertEqual(
            self.rules({"a": {"f size": 71}}, {"a": {"f size": 70}}, 60),
            [("a", 7, "f: new large item (71, the limit is 70)")],
        )

    def test_a_shrunk_item_needs_a_lower_baseline(self):
        self.assertEqual(
            self.rules({"a": {"f size": 65}}, {"a": {"f size": 70}}, 60),
            [("a", 7, "stale baseline for f size")],
        )

    def test_a_removed_item_needs_no_baseline(self):
        self.assertEqual(
            self.rules({}, {"a": {"size": 1}}), [("a", 1, "stale baseline for size")]
        )

    def test_lowering_never_raises_or_adds_a_value(self):
        policy = ratchet(
            {"a": {"f size": 65, "g size": 90, "new size": 80, "small size": 50}}, 60
        )
        self.assertEqual(
            policy.lowered(
                None,
                {
                    "a": {"f size": 70, "g size": 80, "small size": 61},
                    "b": {"x size": 9},
                },
            ),
            {"a": {"f size": 65, "g size": 80}},
        )


if __name__ == "__main__":
    unittest.main()
