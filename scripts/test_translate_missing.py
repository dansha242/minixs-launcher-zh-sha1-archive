from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from scripts.translate_missing import (
    build_translation_prompt,
    merge_translation_memory,
    parse_translation_response,
)


class TranslationQueueTests(unittest.TestCase):
    def test_prompt_contains_protected_glossary(self):
        prompt = build_translation_prompt(["Open GPU settings"], ["MiniXS", "GPU"])
        self.assertIn("MiniXS", prompt)
        self.assertIn("GPU", prompt)
        self.assertIn("Open GPU settings", prompt)

    def test_response_requires_every_key(self):
        with self.assertRaises(ValueError):
            parse_translation_response('{"Open settings":"打开设置"}', ["Open settings", "Close"])

    def test_response_accepts_json_fence_and_validates_tokens(self):
        response = """```json
{"Run MiniXS.exe using {path}":"使用 {path} 运行 MiniXS.exe"}
```"""
        parsed = parse_translation_response(
            response,
            ["Run MiniXS.exe using {path}"],
        )
        self.assertEqual(parsed["Run MiniXS.exe using {path}"], "使用 {path} 运行 MiniXS.exe")

    def test_response_rejects_lost_protected_tokens(self):
        with self.assertRaises(ValueError):
            parse_translation_response(
                '{"Run MiniXS.exe using {path}":"运行程序"}',
                ["Run MiniXS.exe using {path}"],
            )

    def test_merge_translation_memory_preserves_existing_entries(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "zh_final.json"
            path.write_text(json.dumps({"Existing": "已有"}), encoding="utf-8")
            merge_translation_memory(path, {"New": "新增"})
            self.assertEqual(
                json.loads(path.read_text(encoding="utf-8")),
                {"Existing": "已有", "New": "新增"},
            )


if __name__ == "__main__":
    unittest.main()
