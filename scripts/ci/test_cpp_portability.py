from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("cpp_portability.py")


class CppPortabilityTest(unittest.TestCase):
    def check(self, source):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "desktop/widgets/sample.cpp"
            path.parent.mkdir(parents=True)
            path.write_text(source, encoding="utf-8")
            return subprocess.run(
                [sys.executable, str(SCRIPT), "--root", str(root)],
                capture_output=True,
                text=True,
                check=False,
            )

    def test_rejects_a_local_or_parameter_that_hides_the_qwidget_data_member(self):
        result = self.check(
            "auto* data = new QMimeData;\n"
            "bool accepts(const QMimeData& data) const;\n"
            "const auto& data = *event->mimeData();\n"
        )
        self.assertEqual(result.returncode, 1)
        message = "a variable named data hides the QWidget::data member and fails MSVC C4458 (rename it)"
        self.assertEqual(
            result.stderr.splitlines(),
            [f"desktop/widgets/sample.cpp:{line}: {message}" for line in (1, 2, 3)],
        )

    def test_rejects_a_name_that_hides_a_using_declaration(self):
        source = (
            "using query_workspace_detail::text;\n"
            "const auto add = [this](const QString& text, bool enabled) {};\n"
            "const auto label = text(event.error);\n"
            "show(first, text(second));\n"
        )
        result = self.check(source)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(
            result.stderr.splitlines(),
            [
                "desktop/widgets/sample.cpp:2: a variable named text hides the name "
                "from the using declaration and fails MSVC C4459 (rename it)"
            ],
        )
        self.assertEqual(self.check(source.partition("\n")[2]).returncode, 0)

    def test_accepts_data_calls_and_other_names(self):
        result = self.check(
            "auto* mime = new QMimeData;\n"
            "mime->setData(type, item->data(0, Role).toByteArray());\n"
            "const auto value = index.data(Qt::DisplayRole);\n"
        )
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
