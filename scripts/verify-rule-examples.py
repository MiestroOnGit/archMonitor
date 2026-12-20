#!/usr/bin/env python3
"""Run generated rule examples through archmonitor and report mismatches."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "docs-site" / "examples"


def default_bin() -> Path:
	env = os.environ.get("ARCHMONITOR_BIN")
	if env:
		return Path(env)
	for candidate in (
		ROOT / "target" / "release" / "archmonitor",
		ROOT / "target" / "debug" / "archmonitor",
	):
		if candidate.is_file():
			return candidate
	return ROOT / "target" / "release" / "archmonitor"


BIN = default_bin()


def run_case(rule: str, files: dict[str, str]) -> tuple[int, str]:
	with tempfile.TemporaryDirectory() as tmp:
		root = Path(tmp)
		for rel, content in files.items():
			path = root / rel
			path.parent.mkdir(parents=True, exist_ok=True)
			path.write_text(content, encoding="utf-8")
		proc = subprocess.run(
			[str(BIN), "check", "--config", str(root / "archmonitor.yaml")],
			cwd=root,
			capture_output=True,
			text=True,
		)
		return proc.returncode, (proc.stdout + proc.stderr)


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
				_code, output = run_case(rule, pair[outcome]["files"])
				hits = findings_for(rule, output)
				expect_finding = outcome == "fail" and pair["expect_fail"]
				ok = bool(hits) if expect_finding else not hits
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
	report = ROOT / "example-verify.txt"
	lines = [f"checked {checked}", f"mismatches {len(mismatches)}", ""]
	for item in mismatches:
		lines.append(f"{item['rule']} {item['lang']} {item['outcome']} expect_finding={item['expect_finding']}")
		lines.append(item["output"] or "(no output)")
		lines.append("")
	report.write_text("\n".join(lines), encoding="utf-8")
	print(f"checked {checked}, mismatches {len(mismatches)}")
	return 1 if mismatches else 0


if __name__ == "__main__":
	sys.exit(main())
