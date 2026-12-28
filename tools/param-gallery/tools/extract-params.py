#!/usr/bin/env python3
"""把 presets/registry/param_registry.toml 提取成 data/params.snapshot.json。

只读注册表；要求 125 条参数齐全且必填字段存在，缺了就报错退出（不写默认值）。
"""
import json
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
GALLERY = HERE.parent
ROOT = GALLERY.parents[1]  # tools/param-gallery -> 仓库根
REGISTRY = ROOT / "presets/registry/param_registry.toml"
OUT = GALLERY / "data/params.snapshot.json"

EXPECTED_PARAMS = 125
REQUIRED = ("key", "label", "desc", "section", "layout", "zeroSemantics")


def main() -> int:
    data = tomllib.loads(REGISTRY.read_text(encoding="utf-8"))
    tabs = []
    section_meta = {}
    for tab in data.get("tabs", []):
        sections = []
        for sec in tab.get("sections", []):
            sections.append({"id": sec["id"], "label": sec.get("label", "")})
            section_meta[sec["id"]] = {
                "tabId": tab["id"],
                "tabLabel": tab.get("label", ""),
                "sectionLabel": sec.get("label", ""),
            }
        tabs.append({"id": tab["id"], "label": tab.get("label", ""), "sections": sections})

    params = data.get("params", [])
    if len(params) != EXPECTED_PARAMS:
        print(f"ERROR: 期望 {EXPECTED_PARAMS} 条参数，实际 {len(params)} 条", file=sys.stderr)
        return 1

    out = []
    for i, p in enumerate(params):
        missing = [k for k in REQUIRED if k not in p]
        if missing:
            print(f"ERROR: 第 {i + 1} 条参数缺字段 {missing}: key={p.get('key')!r}", file=sys.stderr)
            return 1
        sid = p["layout"].get("sectionId")
        if sid not in section_meta:
            print(f"ERROR: {p['key']} 的 sectionId={sid!r} 不在任何 tab.sections 里", file=sys.stderr)
            return 1
        meta = section_meta[sid]
        choices = [
            {"label": c.get("label", ""), "value": c.get("value"), "deprecated": bool(c.get("deprecated", False))}
            for c in p.get("choices", [])
        ]
        out.append({
            "index": i,
            "key": p["key"],
            "configKey": p.get("configKey"),
            "tomlKey": p.get("tomlKey"),
            "label": p["label"],
            "desc": p["desc"],
            "valueType": p.get("valueType"),
            "uiComponent": p.get("uiComponent"),
            "defaultValue": p.get("defaultValue"),
            "min": p.get("min"),
            "max": p.get("max"),
            "step": p.get("step"),
            "unit": p.get("unit"),
            "choices": choices,
            "parentKey": p.get("parentKey"),
            "showWhen": p.get("showWhen"),
            "zeroSemantics": p["zeroSemantics"],
            "deprecated": bool(p.get("deprecated", False)),
            "scope": p.get("scope"),
            "section": p.get("section"),
            "sectionId": sid,
            "sectionLabel": meta["sectionLabel"],
            "tabId": meta["tabId"],
            "tabLabel": meta["tabLabel"],
            "order": p.get("layout", {}).get("order"),
            "tomlComment": p.get("tomlComment"),
            "hasMachineVariants": bool(p.get("machineVariants")),
            "hasMachineMinVariants": bool(p.get("machineMinVariants")),
            "hasMachineMaxVariants": bool(p.get("machineMaxVariants")),
        })

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({"tabs": tabs, "params": out}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"OK: {len(out)} params, {len(tabs)} tabs -> {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
