#!/usr/bin/env python3
"""Run generated rule examples through archmonitor and compare them with the recorded output."""

from __future__ import annotations

import json
import sys
from pathlib import Path

from example_output import BIN, run_example

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "docs-site" / "examples"


def findings_for(rule: str, output: str) -> list[str]:
	return [line for line in output.splitlines() if f" {rule} " in f" {line} " or line.startswith(("warn " + rule, "error " + rule))]


def main() -> int:
	if not BIN.is_file():
		print(f"missing archmonitor binary: {BIN}", file=sys.stderr)
		return 1
	mismatches = []
	checked = 0
	for path in sorted(EXAMPLES.glob("*.json")):
		payload = json.loads(path.read_text(encoding="utf-8"))
		rule = payload["rule"]
		for lang, pair in payload["languages"].items():
			for outcome in ("pass", "fail"):
				checked += 1
				code, output = run_example(pair[outcome]["files"])
				hits = findings_for(rule, output)
				expect_finding = outcome == "fail" and pair["expect_fail"]
				ok = bool(hits) if expect_finding else not hits
				recorded = (pair[outcome]["exit_code"], pair[outcome]["output"])
				ok = ok and recorded == (code, output)
				if not ok:
					mismatches.append(
						{
							"rule": rule,
							"lang": lang,
							"outcome": outcome,
							"expect_finding": expect_finding,
							"hits": hits,
							"output": output.strip(),
						}
					)
	print(f"checked {checked}, mismatches {len(mismatches)}")
	for item in mismatches:
		print(f"\n=== {item['rule']} {item['lang']} {item['outcome']} expect_finding={item['expect_finding']} ===")
		print(item["output"] or "(no output)")
	return 1 if mismatches else 0


if __name__ == "__main__":
	sys.exit(main())
