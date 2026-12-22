#!/usr/bin/env python3
"""Compile docs-site rule examples and report language-invalid trees."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "docs-site" / "examples"

JAVA_PACKAGE = re.compile(r"^\s*package\s+([A-Za-z_][\w.]*)\s*;", re.M)
JAVA_PUBLIC_TYPE = re.compile(
	r"^\s*public\s+(?:abstract\s+|final\s+|sealed\s+|non-sealed\s+)*"
	r"(?:class|interface|enum|record)\s+([A-Za-z_]\w*)",
	re.M,
)


def write_tree(files: dict[str, str], root: Path) -> None:
	for rel, content in files.items():
		path = root / rel
		path.parent.mkdir(parents=True, exist_ok=True)
		path.write_text(content, encoding="utf-8")


def run(cmd: list[str], cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
	return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, env=env)


def find_tsc() -> str | None:
	env = os.environ.get("TSC")
	if env:
		return env
	return shutil.which("tsc")


def java_layout_errors(files: dict[str, str]) -> list[str]:
	errors = []
	for path, content in files.items():
		if not path.endswith(".java"):
			continue
		rel = Path(path)
		expected_pkg = ".".join(rel.parts[1:-1]) if rel.parts and rel.parts[0] == "src" else ".".join(rel.parts[:-1])
		match = JAVA_PACKAGE.search(content)
		declared = match.group(1) if match else ""
		if declared != expected_pkg:
			errors.append(
				f"{path}: package {declared or '<none>'} does not match directory {expected_pkg or '<default>'}"
			)
		public_types = JAVA_PUBLIC_TYPE.findall(content)
		if len(public_types) > 1:
			errors.append(f"{path}: more than one public type: {public_types}")
		if public_types and public_types[0] != rel.stem:
			errors.append(f"{path}: public type {public_types[0]} does not match filename")
	return errors


def check_java(root: Path, files: dict[str, str]) -> list[str]:
	errors = java_layout_errors(files)
	sources = [str(path.relative_to(root)) for path in root.rglob("*.java")]
	if not sources:
		return errors
	out = root / "out"
	out.mkdir()
	proc = run(["javac", "-d", str(out), *sources], root)
	if proc.returncode != 0:
		errors.append("javac failed:\n" + (proc.stdout + proc.stderr).strip())
	return errors


def check_python(root: Path) -> list[str]:
	errors = []
	py_files = list(root.rglob("*.py"))
	for path in py_files:
		proc = run(["python3", "-m", "py_compile", str(path)], root)
		if proc.returncode != 0:
			errors.append(
				f"{path.relative_to(root)}: py_compile failed:\n{(proc.stdout + proc.stderr).strip()}"
			)
	src = root / "src"
	if not src.is_dir():
		return errors
	env = os.environ.copy()
	env["PYTHONPATH"] = str(src)
	modules = []
	for path in py_files:
		rel = path.relative_to(src)
		if rel.name == "__init__.py":
			mod = ".".join(rel.parts[:-1])
		else:
			mod = ".".join(rel.with_suffix("").parts)
		if mod:
			modules.append(mod)
	for mod in modules:
		proc = run(["python3", "-c", f"import {mod}"], root, env=env)
		if proc.returncode != 0:
			errors.append(f"import {mod} failed:\n{(proc.stdout + proc.stderr).strip()}")
	return errors


def check_js(root: Path) -> list[str]:
	errors = []
	js_files = list(root.rglob("*.js"))
	if not js_files:
		return errors
	(root / "package.json").write_text('{"type":"module"}\n', encoding="utf-8")
	for path in js_files:
		proc = run(["node", "--check", str(path)], root)
		if proc.returncode != 0:
			errors.append(
				f"{path.relative_to(root)}: node --check failed:\n{(proc.stdout + proc.stderr).strip()}"
			)
			continue
		proc = run(
			["node", "--input-type=module", "-e", f"await import({json.dumps(path.as_uri())})"],
			root,
		)
		if proc.returncode != 0:
			errors.append(
				f"{path.relative_to(root)}: import failed:\n{(proc.stdout + proc.stderr).strip()}"
			)
	return errors


def check_ts(root: Path) -> list[str]:
	ts_files = [str(path.relative_to(root)) for path in root.rglob("*.ts")]
	if not ts_files:
		return []
	tsc = find_tsc()
	if tsc is None:
		return ["tsc is required to check TypeScript examples"]
	proc = run(
		[
			tsc,
			"--strict",
			"--noEmit",
			"--module",
			"es2022",
			"--moduleResolution",
			"bundler",
			"--target",
			"es2022",
			"--skipLibCheck",
			*ts_files,
		],
		root,
	)
	if proc.returncode != 0:
		return ["tsc failed:\n" + (proc.stdout + proc.stderr).strip()]
	return []


def check_c_family(root: Path, lang: str) -> list[str]:
	errors = []
	compiler = "gcc" if lang == "c" else "g++"
	std = ["-std=c11"] if lang == "c" else ["-std=c++17"]
	sources = list(root.rglob("*.c" if lang == "c" else "*.cpp"))
	headers = list(root.rglob("*.h" if lang == "c" else "*.hpp"))
	for path in sources:
		proc = run([compiler, *std, "-c", str(path), "-o", str(path) + ".o"], root)
		if proc.returncode != 0:
			errors.append(
				f"{path.relative_to(root)}: compile failed:\n{(proc.stdout + proc.stderr).strip()}"
			)
	header_lang = "c" if lang == "c" else "c++"
	for path in headers:
		proc = run(
			[compiler, *std, "-x", header_lang, "-c", str(path), "-o", str(path) + ".o"],
			root,
		)
		if proc.returncode != 0:
			errors.append(
				f"{path.relative_to(root)}: header compile failed:\n{(proc.stdout + proc.stderr).strip()}"
			)
	return errors


def check_rust(root: Path) -> list[str]:
	if not (root / "Cargo.toml").is_file():
		return ["missing Cargo.toml"]
	proc = run(["cargo", "check", "--offline", "--quiet"], root)
	if proc.returncode != 0:
		proc = run(["cargo", "check", "--quiet"], root)
	if proc.returncode != 0:
		return ["cargo check failed:\n" + (proc.stdout + proc.stderr).strip()]
	return []


def check_csharp(root: Path) -> list[str]:
	sources = list(root.rglob("*.cs"))
	if not sources:
		return []
	dotnet = shutil.which("dotnet")
	if dotnet is None:
		return ["dotnet is required to check C# examples"]
	(root / "Example.csproj").write_text(
		"""<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <OutputType>Library</OutputType>
    <ImplicitUsings>disable</ImplicitUsings>
    <Nullable>disable</Nullable>
    <EnableDefaultCompileItems>true</EnableDefaultCompileItems>
  </PropertyGroup>
</Project>
""",
		encoding="utf-8",
	)
	env = os.environ.copy()
	env["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1"
	env["DOTNET_SKIP_FIRST_TIME_EXPERIENCE"] = "1"
	env["DOTNET_NOLOGO"] = "1"
	proc = run([dotnet, "build", "--nologo", "-v", "q"], root, env=env)
	if proc.returncode != 0:
		return ["dotnet build failed:\n" + (proc.stdout + proc.stderr).strip()]
	return []


def check_go(root: Path) -> list[str]:
	if shutil.which("go") is None:
		return ["go is required to check Go examples"]
	proc = run(["go", "vet", "./..."], root)
	output = (proc.stdout + proc.stderr).strip()
	# The failing cycle example shows a tree that Go rejects as well.
	if proc.returncode != 0 and "import cycle not allowed" not in output:
		return ["go vet failed:\n" + output]
	return []


def check_kotlin(root: Path) -> list[str]:
	sources = [str(path.relative_to(root)) for path in root.rglob("*.kt")]
	if not sources:
		return []
	kotlinc = os.environ.get("KOTLINC") or shutil.which("kotlinc")
	if kotlinc is None:
		return ["kotlinc is required to check Kotlin examples"]
	proc = run([kotlinc, "-d", str(root / "out"), *sources], root)
	if proc.returncode != 0:
		return ["kotlinc failed:\n" + (proc.stdout + proc.stderr).strip()]
	return []


def check_case(lang: str, files: dict[str, str]) -> list[str]:
	with tempfile.TemporaryDirectory() as tmp:
		root = Path(tmp)
		write_tree(files, root)
		if lang == "java":
			return check_java(root, files)
		if lang == "csharp":
			return check_csharp(root)
		if lang == "python":
			return check_python(root)
		if lang == "javascript":
			return check_js(root)
		if lang == "typescript":
			return check_ts(root)
		if lang in {"c", "cpp"}:
			return check_c_family(root, lang)
		if lang == "rust":
			return check_rust(root)
		if lang == "go":
			return check_go(root)
		if lang == "kotlin":
			return check_kotlin(root)
		return []


def main() -> int:
	cases = []
	for path in sorted(EXAMPLES.glob("*.json")):
		payload = json.loads(path.read_text(encoding="utf-8"))
		for lang, pair in payload["languages"].items():
			for outcome in ("pass", "fail"):
				cases.append((payload["rule"], lang, outcome, pair[outcome]["files"]))
	# Each case starts a compiler, so leave some cores free.
	with ThreadPoolExecutor(max_workers=max(1, (os.cpu_count() or 2) // 2)) as pool:
		results = pool.map(lambda case: check_case(case[1], case[3]), cases)
		failures = [
			(rule, lang, outcome, errors)
			for (rule, lang, outcome, _files), errors in zip(cases, results)
			if errors
		]
	checked = len(cases)
	print(f"checked {checked}, invalid {len(failures)}")
	for rule, lang, outcome, errors in failures:
		print(f"\n=== {rule} {lang} {outcome} ===")
		for error in errors:
			print(error)
	return 1 if failures else 0


if __name__ == "__main__":
	sys.exit(main())
