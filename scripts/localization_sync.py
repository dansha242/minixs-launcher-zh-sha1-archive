from __future__ import annotations

import argparse
import json
import re
from collections import Counter
from pathlib import Path


_BASE_VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")
_ENV_TOKEN_RE = re.compile(r"\b(?:LARP|VICTORY|MINIVI)_[A-Z0-9_]+\b")
_PLACEHOLDER_RE = re.compile(r"\{[^{}]+\}")
_FILE_TOKEN_RE = re.compile(
    r"\b[A-Za-z0-9_.-]+\.(?:exe|dll|asi|json|toml|ini|log|txt|csv|zip|sh|bat|cmd|rs|tsx?|jsx?|css|html)\b",
    re.IGNORECASE,
)


def localized_version(base: str, revision: int) -> str:
    normalized = base.strip().removeprefix("v")
    if not _BASE_VERSION_RE.fullmatch(normalized):
        raise ValueError(f"invalid upstream base version: {base!r}")
    if revision < 1:
        raise ValueError("Chinese localization revision must be >= 1")
    return f"{normalized}-zh.{revision}"


def next_zh_revision(
    existing_tags: list[str], base: str, force: bool
) -> int | None:
    normalized = base.strip().removeprefix("v")
    if not _BASE_VERSION_RE.fullmatch(normalized):
        raise ValueError(f"invalid upstream base version: {base!r}")
    pattern = re.compile(rf"^v?{re.escape(normalized)}-zh\.(\d+)$")
    revisions = [
        int(match.group(1))
        for tag in existing_tags
        if (match := pattern.fullmatch(tag.strip()))
    ]
    if not revisions:
        return 1
    return max(revisions) + 1 if force else None


def rewrite_project_versions(root: Path, version: str) -> None:
    if not re.fullmatch(r"\d+\.\d+\.\d+-zh\.\d+", version):
        raise ValueError(f"invalid Chinese release version: {version!r}")

    for relative in ("package.json", "src-tauri/tauri.conf.json"):
        path = root / relative
        data = json.loads(path.read_text(encoding="utf-8"))
        if "version" not in data:
            raise ValueError(f"{relative} has no version field")
        data["version"] = version
        path.write_text(
            json.dumps(data, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
            newline="\n",
        )

    cargo_path = root / "src-tauri" / "Cargo.toml"
    cargo = cargo_path.read_text(encoding="utf-8")
    version_line = re.compile(r'(?m)^version\s*=\s*"[^"]+"$')
    matches = list(version_line.finditer(cargo))
    if len(matches) != 1:
        raise ValueError("src-tauri/Cargo.toml must contain exactly one package version line")
    cargo = version_line.sub(f'version = "{version}"', cargo, count=1)
    cargo_path.write_text(cargo, encoding="utf-8", newline="\n")


def _normalize_key(value: str) -> str:
    return re.sub(r"\s+", " ", value).strip()


def _looks_technical(value: str) -> bool:
    text = value.strip()
    if not re.search(r"[A-Za-z]", text):
        return True
    if "://" in text or text.startswith(("C:\\", "D:\\", "/", "./", "../")):
        return True
    if re.fullmatch(r"[A-Z][A-Z0-9_]*=[^\s]*", text):
        return True
    if re.fullmatch(r"(?:LARP|VICTORY|MINIVI)_[A-Z0-9_]+", text):
        return True
    if re.fullmatch(r"[A-Za-z0-9_.:/\\-]+\.(?:exe|dll|asi|json|toml|ini|log|txt|csv|zip|sh|bat|cmd|rs|tsx?|jsx?|css|html)", text, re.IGNORECASE):
        return True
    if re.fullmatch(r"[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)+", text):
        return True
    if re.fullmatch(r"[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+)+", text):
        return True
    return False


def _has_ui_context(line: str) -> bool:
    return bool(
        re.search(
            r"\b(?:aria-label|title|placeholder|label|hint|description|message|summary|tooltip)\b",
            line,
            re.IGNORECASE,
        )
    )


def _should_include(value: str, line: str) -> bool:
    text = _normalize_key(value)
    if len(text) < 3 or _looks_technical(text):
        return False
    letters = re.findall(r"[A-Za-z]{2,}", text)
    return len(letters) >= 2 or _has_ui_context(line)


def extract_added_ui_strings(diff_text: str) -> list[str]:
    current_file = ""
    found: list[str] = []
    seen: set[str] = set()
    for raw_line in diff_text.splitlines():
        if raw_line.startswith("+++ "):
            current_file = raw_line[4:].removeprefix("b/")
            continue
        if not raw_line.startswith("+") or raw_line.startswith("+++"):
            continue
        if not current_file.startswith(("src/", "src-tauri/src/")):
            continue
        if not current_file.endswith((".ts", ".tsx", ".rs")):
            continue
        line = raw_line[1:].strip()
        if not line or line.startswith(("//", "/*", "*")):
            continue

        candidates = [
            match.group(1).strip()
            for match in re.finditer(r">([^<>{}]+)<", line)
        ]
        candidates.extend(
            match.group(2)
            for match in re.finditer(r"([\"'`])(.*?)(?<!\\)\1", line)
        )
        for candidate in candidates:
            text = _normalize_key(candidate)
            if not _should_include(text, line) or text in seen:
                continue
            seen.add(text)
            found.append(text)
    return found


def load_translation_memory(path: Path) -> dict[str, str]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("translation memory must be a JSON object")
    if any(not isinstance(key, str) or not isinstance(value, str) for key, value in data.items()):
        raise ValueError("translation memory keys and values must be strings")
    return data


def missing_translations(strings: list[str], memory: dict[str, str]) -> list[str]:
    translated = {_normalize_key(key) for key in memory}
    missing: list[str] = []
    seen: set[str] = set()
    for value in strings:
        normalized = _normalize_key(value)
        if normalized in translated or normalized in seen:
            continue
        seen.add(normalized)
        missing.append(value)
    return missing


def validate_translation(source: str, target: str, glossary: list[str]) -> list[str]:
    errors: list[str] = []
    for token in glossary:
        if token in source and token not in target:
            errors.append(f"protected token missing: {token}")

    for token in _ENV_TOKEN_RE.findall(source):
        if token not in target:
            errors.append(f"environment token missing: {token}")

    for token in _FILE_TOKEN_RE.findall(source):
        if token not in target:
            errors.append(f"file token missing: {token}")

    source_placeholders = Counter(_PLACEHOLDER_RE.findall(source))
    target_placeholders = Counter(_PLACEHOLDER_RE.findall(target))
    for placeholder, count in source_placeholders.items():
        if target_placeholders[placeholder] != count:
            errors.append(f"placeholder changed: {placeholder}")
    for placeholder in target_placeholders.keys() - source_placeholders.keys():
        errors.append(f"unexpected placeholder: {placeholder}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)

    detect = subparsers.add_parser("detect-missing")
    detect.add_argument("--diff-file", required=True, type=Path)
    detect.add_argument("--memory", required=True, type=Path)
    detect.add_argument("--output", required=True, type=Path)

    rewrite = subparsers.add_parser("rewrite-version")
    rewrite.add_argument("--root", required=True, type=Path)
    rewrite.add_argument("--version", required=True)

    next_revision = subparsers.add_parser("next-revision")
    next_revision.add_argument("--base", required=True)
    next_revision.add_argument("--tags-file", required=True, type=Path)
    next_revision.add_argument("--force", action="store_true")

    args = parser.parse_args()
    if args.command == "detect-missing":
        strings = extract_added_ui_strings(args.diff_file.read_text(encoding="utf-8"))
        memory = load_translation_memory(args.memory)
        missing = missing_translations(strings, memory)
        args.output.write_text(
            json.dumps(missing, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
            newline="\n",
        )
        print(f"Detected {len(missing)} missing translations.")
        return 0
    if args.command == "rewrite-version":
        rewrite_project_versions(args.root, args.version)
        print(args.version)
        return 0
    if args.command == "next-revision":
        tags = [
            line.strip()
            for line in args.tags_file.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        revision = next_zh_revision(tags, args.base, args.force)
        print("" if revision is None else str(revision))
        return 0
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
