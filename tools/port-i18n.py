#!/usr/bin/env python3
"""Builds crates/app/locales/app.yml from the Svelte dictionaries (frontend/src/lib/i18n/*.ts).

    python3 tools/port-i18n.py SOURCE_DIR OUTPUT_FILE

One-shot tool of the Rust port (docs/port/01-bootstrap.md): delete it with the Go program.
Placeholders keep their `{name}` form; `i18n::tr_args` replaces them.
"""
import json
import re
import sys
from pathlib import Path

LOCALES = ["fr", "en", "de", "es", "it"]
ENTRY = re.compile(r'^\s*"((?:[^"\\]|\\.)+)":\s*("(?:[^"\\]|\\.)*"),?\s*$', re.S | re.M)


def read(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8")
    entries = {key: json.loads(value) for key, value in ENTRY.findall(text)}
    declared = len(re.findall(r'^\s*"[^"]+":', text, re.M))
    if declared != len(entries):
        sys.exit(f"{path}: {declared} keys declared, {len(entries)} understood")
    return entries


def main() -> None:
    source, output = Path(sys.argv[1]), Path(sys.argv[2])
    texts = {locale: read(source / f"{locale}.ts") for locale in LOCALES}
    lines = ["_version: 2", ""]
    for key in texts["fr"]:
        lines.append(f"{key}:")
        for locale in LOCALES:
            value = texts[locale].get(key)
            if value is None:
                print(f"missing {locale}: {key}")
            else:
                # A JSON string is a valid YAML double-quoted string.
                lines.append(f"  {locale}: {json.dumps(value, ensure_ascii=False)}")
    for locale in LOCALES[1:]:
        for key in texts[locale].keys() - texts["fr"].keys():
            print(f"unknown in fr, dropped ({locale}): {key}")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{output}: {len(texts['fr'])} keys")


if __name__ == "__main__":
    main()
