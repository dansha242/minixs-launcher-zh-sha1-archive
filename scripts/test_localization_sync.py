from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from scripts.localization_sync import (
    extract_added_ui_strings,
    load_translation_memory,
    localized_version,
    missing_translations,
    next_zh_revision,
    rewrite_project_versions,
    validate_translation,
)


class VersionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        (self.root / "src-tauri").mkdir()
        (self.root / "package.json").write_text(
            json.dumps({"name": "minivi-launcher", "version": "0.2.17"}, indent=2) + "\n",
            encoding="utf-8",
        )
        (self.root / "src-tauri" / "Cargo.toml").write_text(
            '[package]\nname = "minivi-launcher"\nversion = "0.2.17"\n',
            encoding="utf-8",
        )
        (self.root / "src-tauri" / "tauri.conf.json").write_text(
            json.dumps({"productName": "MiniXS Launcher", "version": "0.2.17"}, indent=2)
            + "\n",
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        self.temp.cleanup()

    def assert_version(self, path: Path, expected: str) -> None:
        if path.suffix == ".json":
            self.assertEqual(json.loads(path.read_text(encoding="utf-8"))["version"], expected)
        else:
            self.assertIn(f'version = "{expected}"', path.read_text(encoding="utf-8"))

    def test_new_base_starts_at_zh_1(self):
        self.assertEqual(next_zh_revision(["v0.2.16-zh.3"], "0.2.17", False), 1)

    def test_existing_skip_and_force_increment(self):
        tags = ["v0.2.17-zh.1", "v0.2.17-zh.2"]
        self.assertIsNone(next_zh_revision(tags, "0.2.17", False))
        self.assertEqual(next_zh_revision(tags, "0.2.17", True), 3)

    def test_localized_version_uses_zh_revision(self):
        self.assertEqual(localized_version("0.2.17", 3), "0.2.17-zh.3")

    def test_rewrites_all_project_versions(self):
        rewrite_project_versions(self.root, "0.2.17-zh.1")
        self.assert_version(self.root / "package.json", "0.2.17-zh.1")
        self.assert_version(self.root / "src-tauri" / "Cargo.toml", "0.2.17-zh.1")
        self.assert_version(self.root / "src-tauri" / "tauri.conf.json", "0.2.17-zh.1")


class UiCoverageTests(unittest.TestCase):
    def test_extract_ignores_comments_paths_and_technical_values(self):
        diff = (
            "+++ b/src/components/Example.tsx\n"
            "+<span className=\"flat-row-title\">New launch option</span>\n"
            "+const label = \"Open advanced settings\";\n"
            "+// internal comment\n"
            "+const path = \"C:\\\\tmp\\\\cache\";\n"
            "+const env = \"LARP_CACHE_DIR\";\n"
            "+const url = \"https://example.com/settings\";\n"
        )
        self.assertEqual(
            extract_added_ui_strings(diff),
            ["New launch option", "Open advanced settings"],
        )

    def test_missing_translation_uses_normalized_memory_keys(self):
        memory = {"Already translated": "已翻译"}
        self.assertEqual(
            missing_translations(["Already   translated", "Needs work"], memory),
            ["Needs work"],
        )

    def test_translation_preserves_glossary_and_placeholders(self):
        glossary = ["MiniXS.exe", "LARP_CACHE_DIR"]
        self.assertEqual(
            validate_translation(
                "Run MiniXS.exe and set LARP_CACHE_DIR to {path}",
                "运行 MiniXS.exe 并将 LARP_CACHE_DIR 设为 {path}",
                glossary,
            ),
            [],
        )
        errors = validate_translation(
            "Run MiniXS.exe and set LARP_CACHE_DIR to {path}",
            "运行程序并将缓存目录设为别处",
            glossary,
        )
        self.assertTrue(any("MiniXS.exe" in error for error in errors))
        self.assertTrue(any("LARP_CACHE_DIR" in error for error in errors))
        self.assertTrue(any("{path}" in error for error in errors))

    def test_load_translation_memory_rejects_non_string_values(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "memory.json"
            path.write_text(json.dumps({"English": "中文", "bad": 1}), encoding="utf-8")
            with self.assertRaises(ValueError):
                load_translation_memory(path)

    def test_detect_missing_cli_writes_json_array(self):
        project_root = Path(__file__).resolve().parent.parent
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            diff = root / "change.patch"
            memory = root / "memory.json"
            output = root / "missing.json"
            diff.write_text(
                "+++ b/src/components/Example.tsx\n"
                "+<span>New launch option</span>\n",
                encoding="utf-8",
            )
            memory.write_text("{}", encoding="utf-8")
            subprocess.run(
                [
                    sys.executable,
                    str(project_root / "scripts" / "localization_sync.py"),
                    "detect-missing",
                    "--diff-file",
                    str(diff),
                    "--memory",
                    str(memory),
                    "--output",
                    str(output),
                ],
                cwd=project_root,
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertEqual(json.loads(output.read_text(encoding="utf-8")), ["New launch option"])


if __name__ == "__main__":
    unittest.main()
