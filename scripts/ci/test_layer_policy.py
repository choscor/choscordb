from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import layer_policy

WORKSPACE = '[workspace]\nmembers = ["crates/*"]\n'


def crate(name, dependencies=(), dev=()):
    lines = [f'[package]\nname = "choscordb-{name}"\n', "[dependencies]"]
    lines += [f'choscordb-{item} = {{ path = "../{item}" }}' for item in dependencies]
    lines.append("[dev-dependencies]")
    lines += [f'choscordb-{item} = {{ path = "../{item}" }}' for item in dev]
    return "\n".join(lines) + "\n"


class LayerPolicyTest(unittest.TestCase):
    def findings(self, files):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for relative, text in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            with patch.dict(layer_policy.INCLUDE_EXCEPTIONS, clear=True):
                return layer_policy.violations(root)

    def rules(self, files):
        return [
            (item["path"], item["line"], item["rule"]) for item in self.findings(files)
        ]

    def test_rejects_include_of_a_higher_desktop_layer(self):
        self.assertEqual(
            self.rules(
                {
                    "desktop/bridge/adapter.h": '#pragma once\n#include "models/table.h"\n',
                    "desktop/widgets/dialog.cpp": '#include "app/controller.h"\n',
                    "desktop/design_system/theme.h": "#include <bridge/engine.h>\n",
                }
            ),
            [
                ("desktop/bridge/adapter.h", 2, "include of a higher desktop layer"),
                (
                    "desktop/design_system/theme.h",
                    1,
                    "include of a higher desktop layer",
                ),
                ("desktop/widgets/dialog.cpp", 1, "include of a higher desktop layer"),
            ],
        )

    def test_accepts_includes_of_the_same_or_a_lower_layer(self):
        self.assertEqual(
            self.rules(
                {
                    "desktop/app/main.cpp": (
                        '#include "tools/preview/window.h"\n#include "widgets/a.h"\n'
                        '#include "choscordb-bridge/src/lib.rs.h"\n#include <QWidget>\n'
                    ),
                    "desktop/models/table.h": '#include "bridge/cell.h"\n#include "table.h"\n',
                    "desktop/tools/preview.cpp": '#include "design_system/theme.h"\n',
                }
            ),
            [],
        )

    def test_rejects_engine_use_outside_the_bridge_directory(self):
        bridge = (
            'mod ffi {\n    extern "Rust" {\n        fn cancel(engine: &Engine);\n'
            "        fn pin_valid(pin: PinRecordDto) -> bool;\n    }\n}\n"
        )
        self.assertEqual(
            self.rules(
                {
                    "crates/bridge/src/lib.rs": bridge,
                    "desktop/app/pins.cpp": "bool ok = pin_valid(pin);\n",
                    "desktop/bridge/pins.cpp": "bool ok = pin_valid(pin);\n",
                    "desktop/models/pins.cpp": "store.pin_valid(pin);\ncancel();\n",
                    "desktop/widgets/pins.h": "rust::Vec<Pin> pins;\n",
                }
            ),
            [
                ("desktop/app/pins.cpp", 1, "engine use outside desktop/bridge"),
                ("desktop/widgets/pins.h", 1, "engine use outside desktop/bridge"),
            ],
        )

    def test_rejects_an_unranked_desktop_directory(self):
        self.assertEqual(
            self.rules({"desktop/plugins/loader.cpp": "int x;\n"}),
            [("desktop/plugins/loader.cpp", 1, "unranked desktop directory")],
        )

    def test_reviewed_exception_exempts_one_include_and_stale_entries_fail(self):
        with patch.dict(
            layer_policy.INCLUDE_EXCEPTIONS,
            {
                ("desktop/bridge/a.h", "models/table.h"): "debt",
                ("desktop/bridge/b.h", "models/gone.h"): "debt",
            },
            clear=True,
        ):
            with tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root / "desktop/bridge").mkdir(parents=True)
                (root / "desktop/bridge/a.h").write_text('#include "models/table.h"\n')
                (root / "desktop/bridge/b.h").write_text("#pragma once\n")
                found = layer_policy.violations(root)
        self.assertEqual(
            [(item["path"], item["rule"]) for item in found],
            [("desktop/bridge/b.h", "stale layer exception")],
        )

    def test_rejects_a_crate_that_depends_on_a_higher_layer(self):
        self.assertEqual(
            self.rules(
                {
                    "Cargo.toml": WORKSPACE,
                    "crates/driver-api/Cargo.toml": crate("driver-api", ["storage"]),
                    "crates/storage/Cargo.toml": crate("storage", ["core"]),
                    "crates/core/Cargo.toml": crate("core", ["bridge"]),
                    "crates/bridge/Cargo.toml": crate("bridge"),
                }
            ),
            [
                ("crates/core/Cargo.toml", 5, "crate depends on a higher layer"),
                ("crates/driver-api/Cargo.toml", 5, "crate depends on a higher layer"),
                ("crates/storage/Cargo.toml", 5, "crate depends on a higher layer"),
            ],
        )

    def test_only_bridge_depends_on_a_driver(self):
        self.assertEqual(
            self.rules(
                {
                    "Cargo.toml": WORKSPACE,
                    "crates/driver-api/Cargo.toml": crate("driver-api"),
                    "crates/driver-sqlite/Cargo.toml": crate(
                        "driver-sqlite", ["driver-api"]
                    ),
                    "crates/export/Cargo.toml": crate("export", ["driver-sqlite"]),
                    "crates/core/Cargo.toml": crate(
                        "core", ["driver-api", "export"], dev=["driver-sqlite"]
                    ),
                    "crates/bridge/Cargo.toml": crate(
                        "bridge", ["core", "driver-sqlite"]
                    ),
                }
            ),
            [("crates/export/Cargo.toml", 5, "only bridge depends on a driver")],
        )

    def test_rejects_a_core_dependency_on_a_driver(self):
        self.assertEqual(
            self.rules(
                {
                    "Cargo.toml": WORKSPACE,
                    "crates/driver-mysql/Cargo.toml": crate("driver-mysql"),
                    "crates/core/Cargo.toml": crate("core", ["driver-mysql"]),
                }
            ),
            [("crates/core/Cargo.toml", 5, "only bridge depends on a driver")],
        )

    def test_rejects_a_crate_dependency_cycle(self):
        found = self.findings(
            {
                "Cargo.toml": WORKSPACE,
                "crates/export/Cargo.toml": crate("export", ["pins"]),
                "crates/pins/Cargo.toml": crate("pins", dev=["export"]),
            }
        )
        self.assertEqual(
            [(item["path"], item["rule"]) for item in found],
            [("crates/export/Cargo.toml", "crate dependency cycle")],
        )
        self.assertIn("export, pins", found[0]["advice"])

    def test_resolves_renamed_and_excluded_workspace_crates(self):
        self.assertEqual(
            self.rules(
                {
                    "Cargo.toml": WORKSPACE + 'exclude = ["crates/vendored"]\n',
                    "crates/driver-api/Cargo.toml": (
                        '[package]\nname = "choscordb-driver-api"\n'
                        "[target.'cfg(unix)'.dependencies]\n"
                        'store = { package = "choscordb-storage", path = "../storage" }\n'
                    ),
                    "crates/storage/Cargo.toml": crate("storage"),
                    "crates/vendored/Cargo.toml": crate("bridge"),
                }
            ),
            [("crates/driver-api/Cargo.toml", 4, "crate depends on a higher layer")],
        )

    def test_repository_has_no_layer_findings(self):
        self.assertEqual(layer_policy.violations(), [])


if __name__ == "__main__":
    unittest.main()
