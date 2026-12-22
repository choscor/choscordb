from pathlib import Path
import tempfile


def findings(policy, files, baseline=None):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        for directory in ("crates", "desktop"):
            (root / directory).mkdir()
        for relative, text in files.items():
            path = root / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return [
            (item["path"], item["line"], item["rule"])
            for item in policy.violations(root, baseline or {})
        ]
