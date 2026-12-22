import contextlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "screen_pictures", ROOT / "scripts/dev/screen_pictures.py"
)
screen_pictures = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(screen_pictures)


class ScreenPicturesTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.captured = Path(folder.name) / "captured"
        self.approved = Path(folder.name) / "approved"
        self.captured.mkdir()
        self.approved.mkdir()
        patch = mock.patch.object(screen_pictures, "APPROVED", self.approved)
        patch.start()
        self.addCleanup(patch.stop)

    def picture(self, name, content, approved=None, changed=False):
        (self.captured / f"{name}.png").write_text(content)
        if approved is not None:
            (self.approved / f"{name}.png").write_text(approved)
        if changed:
            (self.captured / f"{name}.changes.png").write_text("marked")

    def run_command(self, *arguments):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = screen_pictures.main([*arguments, "--from", str(self.captured)])
        return code, output.getvalue()

    def test_lists_only_new_and_changed_pictures(self):
        self.picture("light-start", "same", approved="same")
        self.picture("light-find", "new", approved="old", changed=True)
        self.picture("light-extra", "new")
        self.assertEqual(self.run_command("list"), (0, "light-extra\nlight-find\n"))

    def test_approves_the_named_picture_only(self):
        self.picture("light-start", "new", approved="old", changed=True)
        self.picture("light-find", "new", approved="old", changed=True)
        self.run_command("approve", "light-find")
        self.assertEqual((self.approved / "light-find.png").read_text(), "new")
        self.assertEqual((self.approved / "light-start.png").read_text(), "old")
        self.assertEqual(self.run_command("list"), (0, "light-start\n"))

    def test_refuses_an_unknown_name_and_a_missing_folder(self):
        with self.assertRaises(SystemExit):
            self.run_command("approve", "light-unknown")
        self.captured.rmdir()
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(self.run_command("list")[0], 1)


if __name__ == "__main__":
    unittest.main()
