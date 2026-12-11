from __future__ import annotations

import argparse
import json
import os
import re
import urllib.error
import urllib.request
from pathlib import Path

from scripts.localization_sync import validate_translation


SCRIPT_DIR = Path(__file__).resolve().parent
PROMPT_PATH = SCRIPT_DIR / "zh_translation_prompt.txt"
DEFAULT_GLOSSARY_PATH = SCRIPT_DIR / "localization_glossary.json"
DEFAULT_ENDPOINT = "https://models.github.ai/inference/chat/completions"


def _load_glossary(path: Path = DEFAULT_GLOSSARY_PATH) -> list[str]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, list) or any(not isinstance(item, str) for item in data):
        raise ValueError("localization glossary must be a JSON string array")
    return data


def build_translation_prompt(strings: list[str], glossary: list[str]) -> str:
    if not strings:
        raise ValueError("translation prompt requires at least one string")
    instructions = PROMPT_PATH.read_text(encoding="utf-8").strip()
    return (
        f"{instructions}\n\n"
        f"Protected glossary:\n{json.dumps(glossary, ensure_ascii=False, indent=2)}\n\n"
        f"UI strings to translate:\n{json.dumps(strings, ensure_ascii=False, indent=2)}"
    )


def parse_translation_response(text: str, expected: list[str]) -> dict[str, str]:
    cleaned = text.strip()
    if cleaned.startswith("```"):
        cleaned = re.sub(r"^```(?:json)?\s*", "", cleaned, flags=re.IGNORECASE)
        cleaned = re.sub(r"\s*```$", "", cleaned)
    start = cleaned.find("{")
    end = cleaned.rfind("}")
    if start < 0 or end < start:
        raise ValueError("translation response contains no JSON object")
    try:
        parsed = json.loads(cleaned[start : end + 1])
    except json.JSONDecodeError as error:
        raise ValueError(f"invalid translation JSON: {error}") from error
    if not isinstance(parsed, dict):
        raise ValueError("translation response must be a JSON object")
    expected_set = set(expected)
    actual_set = set(parsed)
    if missing := expected_set - actual_set:
        raise ValueError(f"translation response missing keys: {sorted(missing)!r}")
    if extra := actual_set - expected_set:
        raise ValueError(f"translation response has unexpected keys: {sorted(extra)!r}")

    glossary = _load_glossary()
    result: dict[str, str] = {}
    for source in expected:
        target = parsed[source]
        if not isinstance(target, str) or not target.strip():
            raise ValueError(f"translation for {source!r} must be a non-empty string")
        target = target.strip()
        errors = validate_translation(source, target, glossary)
        if errors:
            raise ValueError(f"translation for {source!r} failed validation: {'; '.join(errors)}")
        result[source] = target
    return result


def merge_translation_memory(path: Path, additions: dict[str, str]) -> None:
    current = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    if not isinstance(current, dict) or any(
        not isinstance(key, str) or not isinstance(value, str)
        for key, value in current.items()
    ):
        raise ValueError("translation memory must be a JSON string object")
    current.update(additions)
    path.write_text(
        json.dumps(dict(sorted(current.items())), ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def request_translations(
    strings: list[str],
    model: str,
    token: str,
    glossary: list[str],
    endpoint: str = DEFAULT_ENDPOINT,
) -> dict[str, str]:
    prompt = build_translation_prompt(strings, glossary)
    payload = json.dumps(
        {
            "model": model,
            "temperature": 0,
            "messages": [
                {
                    "role": "system",
                    "content": "Return only the requested JSON object. Never add Markdown fences.",
                },
                {"role": "user", "content": prompt},
            ],
        },
        ensure_ascii=False,
    ).encode("utf-8")
    request = urllib.request.Request(
        endpoint,
        data=payload,
        method="POST",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "Accept": "application/json",
            "User-Agent": "MiniXS-Launcher-ZH-Sync/1",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            body = json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")[:1000]
        raise RuntimeError(f"GitHub Models HTTP {error.code}: {detail}") from error
    except urllib.error.URLError as error:
        raise RuntimeError(f"GitHub Models request failed: {error}") from error
    try:
        content = body["choices"][0]["message"]["content"]
    except (KeyError, IndexError, TypeError) as error:
        raise RuntimeError(f"unexpected GitHub Models response: {body!r}") from error
    return parse_translation_response(content, strings)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", required=True, type=Path)
    parser.add_argument("--memory", required=True, type=Path)
    parser.add_argument("--glossary", type=Path, default=DEFAULT_GLOSSARY_PATH)
    parser.add_argument(
        "--model",
        default=os.environ.get("ZH_TRANSLATION_MODEL", "openai/gpt-4.1-mini"),
    )
    parser.add_argument(
        "--endpoint",
        default=os.environ.get("ZH_MODELS_ENDPOINT", DEFAULT_ENDPOINT),
    )
    parser.add_argument("--batch-size", type=int, default=40)
    args = parser.parse_args()

    strings = json.loads(args.input.read_text(encoding="utf-8"))
    if not isinstance(strings, list) or any(not isinstance(item, str) for item in strings):
        raise ValueError("--input must be a JSON string array")
    if not strings:
        print("No missing translations.")
        return 0

    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if not token:
        raise RuntimeError("GITHUB_TOKEN is required for GitHub Models")
    glossary = _load_glossary(args.glossary)
    additions: dict[str, str] = {}
    for offset in range(0, len(strings), args.batch_size):
        batch = strings[offset : offset + args.batch_size]
        additions.update(
            request_translations(batch, args.model, token, glossary, args.endpoint)
        )
    merge_translation_memory(args.memory, additions)
    print(f"Merged {len(additions)} translated UI strings.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
