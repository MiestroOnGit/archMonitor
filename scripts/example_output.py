"""Run archmonitor on an example tree and return what it prints."""

from __future__ import annotations

import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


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


def run_example(files: dict[str, str]) -> tuple[int, str]:
	with tempfile.TemporaryDirectory() as tmp:
		root = Path(tmp)
		for rel, content in files.items():
			path = root / rel
			path.parent.mkdir(parents=True, exist_ok=True)
			path.write_text(content, encoding="utf-8")
		proc = subprocess.run(
			[str(BIN), "check"],
			cwd=root,
			capture_output=True,
			text=True,
		)
		return proc.returncode, proc.stdout + proc.stderr
