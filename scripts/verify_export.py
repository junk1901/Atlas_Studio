"""내보낸 폴더가 manifest와 같은지 앱 코드 없이 확인한다.

사용법: python scripts/verify_export.py <폴더>
표준 라이브러리만 쓴다.
"""

import hashlib
import json
import re
import struct
import sys
from pathlib import Path

MANIFEST = "asset-studio-manifest.json"
SCHEMA = Path(__file__).parent.parent / "docs/schemas/manifest-1.schema.json"


TYPES = {"object": dict, "array": list, "string": str, "integer": int, "number": (int, float), "null": type(None), "boolean": bool}
CHECKS = {
    "type": lambda v, want, _: isinstance(v, TYPES[want]) and isinstance(v, bool) == (want == "boolean"),
    "const": lambda v, want, _: v == want,
    "enum": lambda v, want, _: v in want,
    "pattern": lambda v, want, _: re.search(want, v),
    "minimum": lambda v, want, _: v >= want,
    "minLength": lambda v, want, _: len(v) >= want,
    "minItems": lambda v, want, _: len(v) >= want,
    "required": lambda v, want, _: set(want) <= set(v),
    "additionalProperties": lambda v, _, node: set(v) <= set(node["properties"]),
    "oneOf": lambda v, want, _: sum(not schema_errors(v, s, {}, "") for s in want) == 1,
}
HANDLED = {"$schema", "$defs", "title", "properties", "items", *CHECKS}


def schema_errors(value, node: dict, defs: dict, where: str) -> list[str]:
    """우리 스키마가 쓰는 규칙만 검사한다. 모르는 규칙이 있으면 KeyError로 멈춘다."""
    if "$ref" in node:
        node = defs[node["$ref"].removeprefix("#/$defs/")]
    if unknown := set(node) - HANDLED:
        raise KeyError(f"검사할 줄 모르는 규칙: {unknown}")
    for rule in (r for r in CHECKS if r in node):
        if not CHECKS[rule](value, node[rule], node):
            return [f"형식 {where or '전체'}: {rule} 규칙에 맞지 않습니다"]
    found = []
    if "properties" in node:
        for key, child in value.items():
            found += schema_errors(child, node["properties"][key], defs, f"{where}.{key}")
    if "items" in node:
        for i, child in enumerate(value):
            found += schema_errors(child, node["items"], defs, f"{where}[{i}]")
    return found


def problems(folder: Path) -> list[str]:
    manifest = json.loads((folder / MANIFEST).read_text(encoding="utf-8"))
    schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
    found = schema_errors(manifest, schema, schema["$defs"], "")
    if found:
        return found
    for item in manifest["items"]:
        path = folder / item["path"]
        if not path.is_file():
            found.append(f"{item['path']}: 파일이 없습니다")
            continue
        data = path.read_bytes()
        actual = {"sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}
        if "image" in item:
            actual["width"], actual["height"] = struct.unpack(">II", data[16:24])
        elif "model" in item:
            # GLB의 머리말에는 전체 길이가 있다.
            actual["size"] = struct.unpack("<I", data[8:12])[0]
        elif "font" in item:
            if data[:4] not in (b"\0\1\0\0", b"true", b"OTTO"):
                found.append(f"{item['path']}: 폰트가 아닙니다")
        else:
            # Vorbis의 첫 머리말에는 채널 수와 표본율이 있다.
            at = data.index(b"\x01vorbis") + 11
            actual["channels"], actual["sample_rate"] = struct.unpack("<BI", data[at : at + 5])
        for s in item.get("scales", []):
            big = folder / s["path"]
            if big.is_file() and struct.unpack(">II", big.read_bytes()[16:24]) != (s["width"], s["height"]):
                found.append(f"{s['path']}: 크기가 다릅니다")
            if [s["width"], s["height"]] != [v * s["scale"] for v in (actual["width"], actual["height"])]:
                found.append(f"{s['path']}: 원래 크기의 {s['scale']}배가 아닙니다")
        for t in [*item.get("textures", []), *item.get("engine_files", []), *item.get("scales", [])]:
            own = folder / t["path"]
            if not own.is_file():
                found.append(f"{t['path']}: 파일이 없습니다")
            elif hashlib.sha256(own.read_bytes()).hexdigest() != t["sha256"]:
                found.append(f"{t['path']}: 내용이 다릅니다")
        stated = {**item, **(item.get("image") or item.get("audio") or {})}
        found += [f"{item['path']}: {k} {stated[k]} != {v}" for k, v in actual.items() if stated[k] != v]
    found += [f"{n}: 파일이 없습니다" for n in manifest["notices"] if not (folder / n).is_file()]
    return found


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    result = problems(Path(sys.argv[1]))
    print("\n".join(result) or "manifest와 파일이 일치합니다")
    sys.exit(bool(result))
