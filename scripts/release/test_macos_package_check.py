import base64
from pathlib import Path
import plistlib
import tempfile
import unittest
from unittest.mock import patch

import macos_package_check as package_check


class PackageCheckTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.app = self.root / "ChoscorDB.app"
        (self.app / "Contents").mkdir(parents=True)

    def write_info(self, **changes):
        info = {
            "CFBundleIdentifier": package_check.BUNDLE_ID,
            "LSMinimumSystemVersion": "26.0",
            "SUFeedURL": package_check.FEED,
            "SUPublicEDKey": package_check.PUBLIC_KEY,
            **changes,
        }
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps(info))

    def test_the_check_never_uses_the_production_identity_or_feed(self):
        self.assertNotEqual(package_check.BUNDLE_ID, package_check.macos.ACCOUNT)
        self.assertNotEqual(
            package_check.FEED,
            package_check.macos.feed_url(package_check.macos.BASE_URL),
        )
        self.assertEqual(len(base64.b64decode(package_check.PUBLIC_KEY)), 32)
        self.assertEqual(package_check.AD_HOC_IDENTITY, "-")

    def test_wrong_bundle_metadata_is_rejected(self):
        self.write_info()
        package_check.check_metadata(self.app)
        for field in ("CFBundleIdentifier", "LSMinimumSystemVersion", "SUFeedURL"):
            with self.subTest(field=field):
                self.write_info(**{field: "wrong"})
                with self.assertRaisesRegex(ValueError, field):
                    package_check.check_metadata(self.app)

    def test_the_installed_copy_starts_after_the_volume_is_detached(self):
        steps = []

        def run(command, **_):
            steps.append(" ".join(map(str, command[:2])))

        with (
            patch.object(package_check.macos, "run", side_effect=run),
            patch.object(
                package_check, "smoke", side_effect=lambda app: steps.append("smoke")
            ),
        ):
            package_check.check_dmg(self.root / "check.dmg")
        self.assertEqual(
            [step if step == "smoke" else step.split("/")[0].strip() for step in steps],
            [
                "hdiutil verify",
                "hdiutil attach",
                "ditto",
                "hdiutil detach",
                "codesign --verify",
                "smoke",
            ],
        )

    def test_a_failed_copy_still_detaches_the_volume(self):
        steps = []

        def run(command, **_):
            steps.append(str(command[1]))
            if command[0] == "ditto":
                raise ValueError("copy failed")

        with (
            patch.object(package_check.macos, "run", side_effect=run),
            self.assertRaisesRegex(ValueError, "copy failed"),
        ):
            package_check.check_dmg(self.root / "check.dmg")
        self.assertEqual(steps[-1], "detach")

    def test_a_failure_returns_nonzero(self):
        with patch.object(
            package_check, "check", side_effect=ValueError("broken package")
        ):
            self.assertEqual(package_check.main(["--dependencies", str(self.root)]), 1)


if __name__ == "__main__":
    unittest.main()
