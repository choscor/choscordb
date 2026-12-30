from pathlib import Path
import re
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
FEATURES = ".claude/skills/verify-choscordb"
SOURCE_SUFFIXES = {".cpp", ".h", ".mm"}
ID_ARGUMENT = re.compile(r"--id\s+(\w+)")
STRING_LITERAL = re.compile(r'"(\w+)"')
DRIVER_PREFIX = "profileDriver"
SQL_REVIEW_SUFFIXES = ("Dismiss", "Review", "Cancel", "Apply")


def referenced_names(root):
    names = set()
    for page in (root / FEATURES).rglob("*.md"):
        names.update(ID_ARGUMENT.findall(page.read_text(encoding="utf-8")))
    return names


def source_literals(root):
    literals = set()
    for path in (root / "desktop").rglob("*"):
        if path.suffix in SOURCE_SUFFIXES:
            literals.update(STRING_LITERAL.findall(path.read_text(encoding="utf-8")))
    return literals


def exists(name, literals):
    if name in literals:
        return True
    if name.startswith(DRIVER_PREFIX) and DRIVER_PREFIX in literals:
        return name.removeprefix(DRIVER_PREFIX).lower() in literals
    return any(
        name.endswith(suffix) and name.removesuffix(suffix) in literals
        for suffix in SQL_REVIEW_SUFFIXES
    )


def missing_names(root):
    literals = source_literals(root)
    return sorted(name for name in referenced_names(root) if not exists(name, literals))


class SkillObjectNamesTest(unittest.TestCase):
    def tree(self, page, source):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        (root / FEATURES / "features").mkdir(parents=True)
        (root / FEATURES / "features/demo.md").write_text(page, encoding="utf-8")
        (root / "desktop").mkdir()
        (root / "desktop/demo.cpp").write_text(source, encoding="utf-8")
        return root

    def test_reports_a_name_that_no_desktop_source_sets(self):
        root = self.tree(
            "Run `$V ax press --id saveButton` and `$V wait --id goneButton`.",
            'button->setObjectName(QStringLiteral("saveButton"));',
        )
        self.assertEqual(missing_names(root), ["goneButton"])

    def test_accepts_a_sql_review_name_built_from_its_prefix(self):
        root = self.tree(
            "Run `$V ax press --id structureChangeApply`.",
            'reviewSql(window(), {QStringLiteral("structureChange")});',
        )
        self.assertEqual(missing_names(root), [])

    def test_accepts_a_driver_name_only_for_a_known_driver(self):
        root = self.tree(
            "Run `$V ax focus --id profileDriverSqlite` and `--id profileDriverAccess`.",
            'setObjectName(QStringLiteral("profileDriver") + name); driverIcon("sqlite");',
        )
        self.assertEqual(missing_names(root), ["profileDriverAccess"])

    def test_verify_skill_names_exist_in_desktop_sources(self):
        self.assertEqual(missing_names(ROOT), [])


if __name__ == "__main__":
    unittest.main()
