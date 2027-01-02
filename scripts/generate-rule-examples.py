#!/usr/bin/env python3
"""Generate pass and fail examples for each archMonitor check."""

from __future__ import annotations

import json
import sys
from pathlib import Path

import go_kotlin_examples
import unused_code_examples
from example_output import BIN, run_example

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs-site" / "examples"

LANGUAGES = [
	("java", "Java"),
	("csharp", "C#"),
	("typescript", "TypeScript"),
	("javascript", "JavaScript"),
	("python", "Python"),
	("c", "C"),
	("cpp", "C++"),
	("rust", "Rust"),
	("go", "Go"),
	("kotlin", "Kotlin"),
	("stub", "Stub"),
]

FENCE = {
	"java": "java",
	"csharp": "csharp",
	"typescript": "ts",
	"javascript": "js",
	"python": "python",
	"c": "c",
	"cpp": "cpp",
	"rust": "rust",
	"go": "go",
	"kotlin": "kotlin",
	"stub": "text",
	"yaml": "yaml",
	"text": "text",
	"toml": "toml",
}


def fence(lang: str, code: str) -> str:
	return f"```{FENCE.get(lang, lang)}\n{code.rstrip()}\n```"


def config(rules: str, roots: str = "[src]", extra: str = "") -> str:
	body = f"version: 1\nroots: {roots}\nseverity: error\nrules:\n{rules.rstrip()}\n"
	if extra:
		body += extra.rstrip() + "\n"
	return body


def render(files: dict[str, str], note: str, result: str, lang: str) -> str:
	parts = [note, "", "Layout:", "", fence("text", "\n".join(sorted(files))), ""]
	if "archmonitor.yaml" in files:
		parts += ["`archmonitor.yaml`", "", fence("yaml", files["archmonitor.yaml"]), ""]
	if "Cargo.toml" in files:
		parts += ["`Cargo.toml`", "", fence("toml", files["Cargo.toml"]), ""]
	if "go.mod" in files:
		parts += ["`go.mod`", "", fence("text", files["go.mod"]), ""]
	for path, content in files.items():
		if path in {"archmonitor.yaml", "Cargo.toml", "go.mod"}:
			continue
		parts += [f"`{path}`", "", fence(lang, content), ""]
	parts.append(result)
	return "\n".join(parts).strip() + "\n"


def cargo() -> str:
	return '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n'


def java_source(package: str, name: str, body: str = "", imports: list[str] | None = None, kind: str = "class") -> tuple[str, str]:
	path = f"src/{package.replace('.', '/')}/{name}.java"
	lines = [f"package {package};", ""]
	if imports:
		lines.extend(f"import {item};" for item in imports)
		lines.append("")
	if body:
		lines.append(f"public {kind} {name} {{")
		lines.append(body.rstrip("\n"))
		lines.append("}")
	else:
		lines.append(f"public {kind} {name} {{}}")
	return path, "\n".join(lines) + "\n"


def csharp_source(
	namespace: str,
	name: str,
	body: str = "",
	usings: list[str] | None = None,
	kind: str = "class",
) -> tuple[str, str]:
	path = f"src/{namespace.replace('.', '/')}/{name}.cs"
	lines: list[str] = []
	if usings:
		lines.extend(f"using {item};" for item in usings)
	lines.append(f"namespace {namespace};")
	lines.append("")
	if body:
		lines.append(f"public {kind} {name} {{")
		lines.append(body.rstrip("\n"))
		lines.append("}")
	else:
		lines.append(f"public {kind} {name} {{}}")
	return path, "\n".join(lines) + "\n"


def unit(lang: str) -> tuple[str, str]:
	return {
		"java": java_source("api", "One"),
		"csharp": csharp_source("api", "One"),
		"typescript": ("src/api/one.ts", "export const one = 1;\n"),
		"javascript": ("src/api/one.js", "export const one = 1;\n"),
		"python": ("src/api/one.py", "VALUE = 1\n"),
		"c": ("src/api/one.c", "int one(void) { return 1; }\n"),
		"cpp": ("src/api/one.cpp", "int one() { return 1; }\n"),
		"rust": ("src/lib.rs", "pub fn one() {}\n"),
		"stub": ("src/api/one.stub", "one\n"),
	}[lang]


def extra_file(lang: str, name: str) -> tuple[str, str]:
	stem = name.lower()
	return {
		"java": java_source("api", name),
		"csharp": csharp_source("api", name),
		"typescript": (f"src/api/{stem}.ts", f"export const {stem} = 1;\n"),
		"javascript": (f"src/api/{stem}.js", f"export const {stem} = 1;\n"),
		"python": (f"src/api/{stem}.py", f"VALUE = 1\n"),
		"c": (f"src/api/{stem}.c", f"int {stem}(void) {{ return 1; }}\n"),
		"cpp": (f"src/api/{stem}.cpp", f"int {stem}() {{ return 1; }}\n"),
		"stub": (f"src/api/{stem}.stub", f"{stem}\n"),
	}[lang]


def with_base(lang: str, files: dict[str, str]) -> dict[str, str]:
	out = dict(files)
	if lang == "rust":
		out.setdefault("Cargo.toml", cargo())
	return out


def example(lang: str, files: dict[str, str], note: str, result: str) -> dict:
	files = with_base(lang, files)
	exit_code, output = run_example(files)
	return {
		"markdown": render(files, note, result, lang),
		"files": files,
		"output": output,
		"exit_code": exit_code,
	}


def na(lang: str, files: dict[str, str], reason: str) -> dict:
	return example(
		lang,
		files,
		reason,
		"**Result:** this language does not produce the facts this check reads, so the check reports no finding.",
	)


def width_files(lang: str, count: int) -> dict[str, str]:
	if lang == "rust":
		mods = [f"m{i}" for i in range(1, count + 1)]
		files = {
			"archmonitor.yaml": config("  max_package_width: 2"),
			"src/lib.rs": "pub fn root() {}\n" if not mods else "".join(f"mod {name};\n" for name in mods),
		}
		for name in mods:
			files[f"src/{name}.rs"] = f"pub fn {name}() {{}}\n"
		return files
	names = ["One", "Two", "Three"][:count]
	files = {"archmonitor.yaml": config("  max_package_width: 2")}
	path, content = unit(lang)
	files[path] = content
	for name in names[1:]:
		path, content = extra_file(lang, name)
		files[path] = content
	return files


def depth_files(lang: str, deep: bool) -> dict[str, str]:
	files = {"archmonitor.yaml": config("  max_package_depth: 2")}
	if lang == "java":
		pkg = "a.b.c.d" if deep else "a.b.c"
		path, content = java_source(pkg, "Leaf")
		files[path] = content
	elif lang == "csharp":
		pkg = "a.b.c.d" if deep else "a.b.c"
		path, content = csharp_source(pkg, "Leaf")
		files[path] = content
	elif lang == "rust":
		if deep:
			files["src/lib.rs"] = "mod a;\n"
			files["src/a.rs"] = "mod b;\n"
			files["src/a/b.rs"] = "mod c;\n"
			files["src/a/b/c.rs"] = "pub fn leaf() {}\n"
		else:
			files["src/lib.rs"] = "mod a;\n"
			files["src/a.rs"] = "mod b;\n"
			files["src/a/b.rs"] = "pub fn leaf() {}\n"
	elif lang == "stub":
		files["src/a/one.stub" if not deep else "src/a/b/one.stub"] = "one\n"
	else:
		ext = {"typescript": "ts", "javascript": "js", "python": "py", "c": "c", "cpp": "cpp"}[lang]
		body = {
			"typescript": "export const leaf = 1;\n",
			"javascript": "export const leaf = 1;\n",
			"python": "VALUE = 1\n",
			"c": "int leaf(void) { return 1; }\n",
			"cpp": "int leaf() { return 1; }\n",
		}[lang]
		files[f"src/a/leaf.{ext}" if not deep else f"src/a/b/leaf.{ext}"] = body
	return files


def fan_files(lang: str, count: int) -> dict[str, str]:
	files = {"archmonitor.yaml": config("  max_package_fan_out: 1")}
	targets = ["billing", "catalog", "shipping"][:count]
	if lang == "java":
		imports = [f"{name}.{name.capitalize()}" for name in targets]
		path, content = java_source("api", "Api", imports=imports)
		files[path] = content
		for name in targets:
			type_name = name.capitalize()
			path, content = java_source(name, type_name)
			files[path] = content
	elif lang == "csharp":
		usings = [name for name in targets]
		path, content = csharp_source("api", "Api", usings=usings)
		files[path] = content
		for name in targets:
			type_name = name.capitalize()
			path, content = csharp_source(name, type_name)
			files[path] = content
	elif lang == "typescript":
		imports = "".join(
			f'import {{ {name} }} from "../{name}/{name}";\n' for name in targets
		)
		files["src/api/api.ts"] = imports + "export const api = 1;\n"
		for name in targets:
			files[f"src/{name}/{name}.ts"] = f"export const {name} = 1;\n"
	elif lang == "javascript":
		imports = "".join(
			f'import {{ {name} }} from "../{name}/{name}.js";\n' for name in targets
		)
		files["src/api/api.js"] = imports + "export const api = 1;\n"
		for name in targets:
			files[f"src/{name}/{name}.js"] = f"export const {name} = 1;\n"
	elif lang == "python":
		imports = "".join(f"from {name}.item import ITEM\n" for name in targets)
		files["src/api/api.py"] = imports + "VALUE = 1\n"
		files["src/api/__init__.py"] = ""
		for name in targets:
			files[f"src/{name}/__init__.py"] = ""
			files[f"src/{name}/item.py"] = "ITEM = 1\n"
	elif lang == "c":
		includes = "".join(f'#include "../{name}/item.h"\n' for name in targets)
		files["src/api/api.c"] = includes + "int api(void) { return 1; }\n"
		for name in targets:
			files[f"src/{name}/item.h"] = "int item(void);\n"
	elif lang == "cpp":
		includes = "".join(f'#include "../{name}/item.hpp"\n' for name in targets)
		files["src/api/api.cpp"] = includes + "int api() { return 1; }\n"
		for name in targets:
			files[f"src/{name}/item.hpp"] = "int item();\n"
	elif lang == "rust":
		files["src/lib.rs"] = "mod api;\n"
		files["src/api/mod.rs"] = "".join(f"mod {name};\n" for name in targets) + "pub fn api() {}\n"
		for name in targets:
			files[f"src/api/{name}.rs"] = "pub fn item() {}\n"
	else:
		files["src/api/api.stub"] = "api\n"
		for name in targets:
			files[f"src/{name}/item.stub"] = "item\n"
	return files


def cycle_files(lang: str, cyclic: bool) -> dict[str, str]:
	files = {"archmonitor.yaml": config("  no_package_cycles: true")}
	if lang == "java":
		path, content = java_source(
			"api",
			"Api",
			"    Domain domain;",
			imports=["domain.Domain"],
		)
		files[path] = content
		if cyclic:
			path, content = java_source(
				"domain",
				"Domain",
				"    Api api;",
				imports=["api.Api"],
			)
		else:
			path, content = java_source("domain", "Domain")
		files[path] = content
	elif lang == "csharp":
		path, content = csharp_source(
			"api",
			"Api",
			"    Domain domain;",
			usings=["domain"],
		)
		files[path] = content
		if cyclic:
			path, content = csharp_source(
				"domain",
				"Domain",
				"    Api api;",
				usings=["api"],
			)
		else:
			path, content = csharp_source("domain", "Domain")
		files[path] = content
	elif lang == "typescript":
		files["src/api/api.ts"] = (
			'import { domain } from "../domain/domain";\n'
			"export function api(): number {\n"
			"  return 1;\n"
			"}\n"
			"export function readDomain(): number {\n"
			"  return domain();\n"
			"}\n"
		)
		files["src/domain/domain.ts"] = (
			'import { api } from "../api/api";\n'
			"export function domain(): number {\n"
			"  return 1;\n"
			"}\n"
			"export function readApi(): number {\n"
			"  return api();\n"
			"}\n"
			if cyclic
			else "export function domain(): number {\n  return 1;\n}\n"
		)
	elif lang == "javascript":
		files["src/api/api.js"] = (
			'import { domain } from "../domain/domain.js";\n'
			"export function api() {\n"
			"  return 1;\n"
			"}\n"
			"export function readDomain() {\n"
			"  return domain();\n"
			"}\n"
		)
		files["src/domain/domain.js"] = (
			'import { api } from "../api/api.js";\n'
			"export function domain() {\n"
			"  return 1;\n"
			"}\n"
			"export function readApi() {\n"
			"  return api();\n"
			"}\n"
			if cyclic
			else "export function domain() {\n  return 1;\n}\n"
		)
	elif lang == "python":
		files["src/api/__init__.py"] = ""
		files["src/domain/__init__.py"] = ""
		files["src/api/api.py"] = "import domain.domain\nAPI = 1\n"
		files["src/domain/domain.py"] = (
			"import api.api\nDOMAIN = 1\n" if cyclic else "DOMAIN = 1\n"
		)
	elif lang == "c":
		files["src/api/api.c"] = '#include "../domain/domain.h"\nint api(void) { return domain(); }\n'
		files["src/domain/domain.h"] = "int domain(void);\n"
		files["src/domain/domain.c"] = (
			'#include "../api/api.h"\nint domain(void) { return api(); }\n'
			if cyclic
			else "int domain(void) { return 1; }\n"
		)
		if cyclic:
			files["src/api/api.h"] = "int api(void);\n"
	elif lang == "cpp":
		files["src/api/api.cpp"] = '#include "../domain/domain.hpp"\nint api() { return domain(); }\n'
		files["src/domain/domain.hpp"] = "int domain();\n"
		files["src/domain/domain.cpp"] = (
			'#include "../api/api.hpp"\nint domain() { return api(); }\n'
			if cyclic
			else "int domain() { return 1; }\n"
		)
		if cyclic:
			files["src/api/api.hpp"] = "int api();\n"
	elif lang == "rust":
		files["src/lib.rs"] = "mod api;\nmod domain;\n"
		files["src/api.rs"] = "use crate::domain::domain;\npub fn api() { domain(); }\n"
		files["src/domain.rs"] = (
			"use crate::api::api;\npub fn domain() { api(); }\n" if cyclic else "pub fn domain() {}\n"
		)
	else:
		files["src/api/api.stub"] = "api\n"
		files["src/domain/domain.stub"] = "domain\n"
	return files


def direction_files(lang: str, bad: bool) -> dict[str, str]:
	files = {
		"archmonitor.yaml": config(
			"  package_dependency_direction:\n    layers: [api, domain]"
		)
	}
	# layers highest to lowest: api may depend on domain. domain may not depend on api.
	if lang == "java":
		path, content = java_source(
			"api",
			"Api",
			"    Domain domain;",
			imports=["domain.Domain"],
		)
		files[path] = content
		if bad:
			path, content = java_source(
				"domain",
				"Domain",
				"    Api api;",
				imports=["api.Api"],
			)
		else:
			path, content = java_source("domain", "Domain")
		files[path] = content
	elif lang == "csharp":
		path, content = csharp_source(
			"api",
			"Api",
			"    Domain domain;",
			usings=["domain"],
		)
		files[path] = content
		if bad:
			path, content = csharp_source(
				"domain",
				"Domain",
				"    Api api;",
				usings=["api"],
			)
		else:
			path, content = csharp_source("domain", "Domain")
		files[path] = content
	elif lang == "typescript":
		files["src/api/api.ts"] = (
			'import { domain } from "../domain/domain";\n'
			"export function api(): number {\n"
			"  return domain();\n"
			"}\n"
		)
		files["src/domain/domain.ts"] = (
			'import { api } from "../api/api";\n'
			"export function domain(): number {\n"
			"  return 1;\n"
			"}\n"
			"export function readApi(): number {\n"
			"  return api();\n"
			"}\n"
			if bad
			else "export function domain(): number {\n  return 1;\n}\n"
		)
	elif lang == "javascript":
		files["src/api/api.js"] = (
			'import { domain } from "../domain/domain.js";\n'
			"export function api() {\n"
			"  return domain();\n"
			"}\n"
		)
		files["src/domain/domain.js"] = (
			'import { api } from "../api/api.js";\n'
			"export function domain() {\n"
			"  return 1;\n"
			"}\n"
			"export function readApi() {\n"
			"  return api();\n"
			"}\n"
			if bad
			else "export function domain() {\n  return 1;\n}\n"
		)
	elif lang == "python":
		files["src/api/__init__.py"] = ""
		files["src/domain/__init__.py"] = ""
		files["src/api/api.py"] = "import domain.domain\nAPI = 1\n"
		files["src/domain/domain.py"] = "import api.api\nDOMAIN = 1\n" if bad else "DOMAIN = 1\n"
		if bad:
			files["src/api/api.py"] = "API = 1\n"
	elif lang == "c":
		files["src/api/api.c"] = '#include "../domain/domain.h"\nint api(void) { return 1; }\n'
		files["src/domain/domain.h"] = "int domain(void);\n"
		if bad:
			files["src/api/api.h"] = "int api(void);\n"
			files["src/domain/domain.c"] = '#include "../api/api.h"\nint domain(void) { return api(); }\n'
	elif lang == "cpp":
		files["src/api/api.cpp"] = '#include "../domain/domain.hpp"\nint api() { return 1; }\n'
		files["src/domain/domain.hpp"] = "int domain();\n"
		if bad:
			files["src/api/api.hpp"] = "int api();\n"
			files["src/domain/domain.cpp"] = '#include "../api/api.hpp"\nint domain() { return api(); }\n'
	elif lang == "rust":
		files["src/lib.rs"] = "mod api;\nmod domain;\n"
		files["src/api.rs"] = "use crate::domain::domain;\npub fn api() { domain(); }\n"
		files["src/domain.rs"] = (
			"use crate::api::api;\npub fn domain() { api(); }\n" if bad else "pub fn domain() {}\n"
		)
	else:
		files["src/api/api.stub"] = "api\n"
		files["src/domain/domain.stub"] = "domain\n"
	return files


def forbidden_files(lang: str, bad: bool) -> dict[str, str]:
	files = {
		"archmonitor.yaml": config(
			"  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: api"
			if lang in {"java", "csharp"}
			else "  forbidden_dependencies:\n    forbidden:\n      - from: src/domain\n        to: src/api"
			if lang != "rust"
			else "  forbidden_dependencies:\n    forbidden:\n      - from: demo::domain\n        to: demo::api"
		)
	}
	# reuse direction trees: pass has api -> domain, fail has domain -> api
	base = direction_files(lang, bad)
	base["archmonitor.yaml"] = files["archmonitor.yaml"]
	return base


def internal_files(lang: str, bad: bool) -> dict[str, str]:
	files = {
		"archmonitor.yaml": config(
			"  no_internal_imports: true",
			extra=(
				"encapsulation:\n  internal_names: [internal, impl, hidden]"
				if lang in {"java", "csharp"}
				else ""
			),
		)
	}
	if lang == "java":
		path, content = java_source("api", "Api")
		files[path] = content
		if bad:
			path, content = java_source("api.hidden", "Secret")
			files[path] = content
			path, content = java_source(
				"app",
				"App",
				"    Secret secret;",
				imports=["api.hidden.Secret"],
			)
			files[path] = content
		else:
			path, content = java_source(
				"app",
				"App",
				"    Api api;",
				imports=["api.Api"],
			)
			files[path] = content
	elif lang == "csharp":
		path, content = csharp_source("api", "Api")
		files[path] = content
		if bad:
			path, content = csharp_source("api.hidden", "Secret")
			files[path] = content
			path, content = csharp_source(
				"app",
				"App",
				"    Secret secret;",
				usings=["api.hidden"],
			)
			files[path] = content
		else:
			path, content = csharp_source(
				"app",
				"App",
				"    Api api;",
				usings=["api"],
			)
			files[path] = content
	elif lang == "typescript":
		files["src/api/index.ts"] = "export const api = 1;\n"
		files["src/api/secret.ts"] = "export const secret = 1;\n"
		files["src/app/app.ts"] = (
			'import { secret } from "../api/secret";\nexport const app = secret;\n'
			if bad
			else 'import { api } from "../api/index";\nexport const app = api;\n'
		)
	elif lang == "javascript":
		files["src/api/index.js"] = "export const api = 1;\n"
		files["src/api/secret.js"] = "export const secret = 1;\n"
		files["src/app/app.js"] = (
			'import { secret } from "../api/secret.js";\nexport const app = secret;\n'
			if bad
			else 'import { api } from "../api/index.js";\nexport const app = api;\n'
		)
	elif lang == "python":
		files["src/api/__init__.py"] = "API = 1\n"
		files["src/api/secret.py"] = "SECRET = 1\n"
		files["src/app/__init__.py"] = ""
		files["src/app/app.py"] = (
			"from api.secret import SECRET\n" if bad else "from api import API\n"
		)
	elif lang == "c":
		files["src/api/api.h"] = "int api(void);\n"
		files["src/api/api.c"] = '#include "api.h"\nint api(void) { return 1; }\n'
		files["src/api/internal/secret.h"] = "int secret(void);\n"
		files["src/api/internal/secret.c"] = '#include "secret.h"\nint secret(void) { return 1; }\n'
		files["src/app/app.c"] = (
			'#include "../api/internal/secret.h"\nint app(void) { return secret(); }\n'
			if bad
			else '#include "../api/api.h"\nint app(void) { return api(); }\n'
		)
	elif lang == "cpp":
		files["src/api/api.hpp"] = "int api();\n"
		files["src/api/api.cpp"] = '#include "api.hpp"\nint api() { return 1; }\n'
		files["src/api/internal/secret.hpp"] = "int secret();\n"
		files["src/api/internal/secret.cpp"] = '#include "secret.hpp"\nint secret() { return 1; }\n'
		files["src/app/app.cpp"] = (
			'#include "../api/internal/secret.hpp"\nint app() { return secret(); }\n'
			if bad
			else '#include "../api/api.hpp"\nint app() { return api(); }\n'
		)
	elif lang == "rust":
		files["src/lib.rs"] = "pub mod api;\npub mod app;\n"
		files["src/api/mod.rs"] = (
			"pub mod internal;\npub fn api() {}\n" if bad else "pub fn api() {}\n"
		)
		if bad:
			files["src/api/internal.rs"] = "pub fn secret() {}\n"
		files["src/app.rs"] = (
			"use crate::api::internal::secret;\npub fn app() { secret(); }\n"
			if bad
			else "use crate::api::api;\npub fn app() { api(); }\n"
		)
	else:
		files["src/api/index.stub"] = "api\n"
		files["src/app/app.stub"] = "app\n"
	return files


def prod_test_files(lang: str, bad: bool) -> dict[str, str]:
	files = {"archmonitor.yaml": config("  no_production_depends_on_test: true")}
	if lang == "java":
		path, content = java_source("api", "Api")
		files[path] = content
		path, content = java_source("test", "Fixture")
		files[path] = content
		if bad:
			path, content = java_source(
				"app",
				"App",
				"    Fixture fixture;",
				imports=["test.Fixture"],
			)
		else:
			path, content = java_source(
				"app",
				"App",
				"    Api api;",
				imports=["api.Api"],
			)
		files[path] = content
	elif lang == "csharp":
		path, content = csharp_source("api", "Api")
		files[path] = content
		path, content = csharp_source("test", "Fixture")
		files[path] = content
		if bad:
			path, content = csharp_source(
				"app",
				"App",
				"    Fixture fixture;",
				usings=["test"],
			)
		else:
			path, content = csharp_source(
				"app",
				"App",
				"    Api api;",
				usings=["api"],
			)
		files[path] = content
	elif lang == "typescript":
		files["src/api/api.ts"] = "export const api = 1;\n"
		files["src/test/fixture.ts"] = "export const fixture = 1;\n"
		files["src/app/app.ts"] = (
			'import { fixture } from "../test/fixture";\nexport const app = fixture;\n'
			if bad
			else 'import { api } from "../api/api";\nexport const app = api;\n'
		)
	elif lang == "javascript":
		files["src/api/api.js"] = "export const api = 1;\n"
		files["src/test/fixture.js"] = "export const fixture = 1;\n"
		files["src/app/app.js"] = (
			'import { fixture } from "../test/fixture.js";\nexport const app = fixture;\n'
			if bad
			else 'import { api } from "../api/api.js";\nexport const app = api;\n'
		)
	elif lang == "python":
		files["src/api/__init__.py"] = ""
		files["src/api/api.py"] = "API = 1\n"
		files["src/test/__init__.py"] = ""
		files["src/test/fixture.py"] = "FIXTURE = 1\n"
		files["src/app/__init__.py"] = ""
		files["src/app/app.py"] = (
			"from test.fixture import FIXTURE\n" if bad else "from api.api import API\n"
		)
	elif lang == "c":
		files["src/api/api.h"] = "int api(void);\n"
		files["src/test/fixture.h"] = "int fixture(void);\n"
		files["src/app/app.c"] = (
			'#include "../test/fixture.h"\nint app(void) { return fixture(); }\n'
			if bad
			else '#include "../api/api.h"\nint app(void) { return api(); }\n'
		)
	elif lang == "cpp":
		files["src/api/api.hpp"] = "int api();\n"
		files["src/test/fixture.hpp"] = "int fixture();\n"
		files["src/app/app.cpp"] = (
			'#include "../test/fixture.hpp"\nint app() { return fixture(); }\n'
			if bad
			else '#include "../api/api.hpp"\nint app() { return api(); }\n'
		)
	elif lang == "rust":
		files["src/lib.rs"] = "mod api;\nmod app;\n" + ("mod fixture_test;\n" if bad else "")
		files["src/api.rs"] = "pub fn api() {}\n"
		if bad:
			files["src/fixture_test.rs"] = "pub fn fixture() {}\n"
		files["src/app.rs"] = (
			"use crate::fixture_test::fixture;\npub fn app() { fixture(); }\n"
			if bad
			else "use crate::api::api;\npub fn app() { api(); }\n"
		)
	else:
		files["src/api/api.stub"] = "api\n"
		files["src/test/fixture.stub"] = "fixture\n"
		files["src/app/app.stub"] = "app\n"
	return files


def contract_files(lang: str, implemented: bool) -> dict[str, str] | None:
	files = {"archmonitor.yaml": config("  min_interface_implementations:\n    min: 1")}
	if lang == "java":
		path, content = java_source("api", "Store", kind="interface")
		files[path] = content
		if implemented:
			files["src/api/MemoryStore.java"] = (
				"package api;\n\npublic class MemoryStore implements Store {}\n"
			)
	elif lang == "csharp":
		path, content = csharp_source("api", "Store", kind="interface")
		files[path] = content
		if implemented:
			files["src/api/MemoryStore.cs"] = (
				"namespace api;\n\npublic class MemoryStore : Store {}\n"
			)
	elif lang == "typescript":
		files["src/api/store.ts"] = "export interface Store { get(): void }\n"
		if implemented:
			files["src/api/memory.ts"] = 'import { Store } from "./store";\nexport class MemoryStore implements Store { get() {} }\n'
	elif lang == "python":
		files["src/api/store.py"] = "from abc import ABC, abstractmethod\n\nclass Store(ABC):\n    @abstractmethod\n    def get(self):\n        raise NotImplementedError\n"
		if implemented:
			files["src/api/memory.py"] = "from api.store import Store\n\nclass MemoryStore(Store):\n    def get(self):\n        return None\n"
	elif lang == "cpp":
		files["src/api/store.hpp"] = "class Store {\npublic:\n    virtual ~Store() = default;\n    virtual void get() = 0;\n};\n"
		if implemented:
			files["src/api/memory.hpp"] = '#include "store.hpp"\n\nclass MemoryStore : public Store {\npublic:\n    void get() override {}\n};\n'
	elif lang == "rust":
		files["src/lib.rs"] = "pub trait Store { fn get(&self); }\n"
		if implemented:
			files["src/lib.rs"] += "\npub struct MemoryStore;\n\nimpl Store for MemoryStore {\n    fn get(&self) {}\n}\n"
	else:
		return None
	return files


def inject_files(lang: str, count: int) -> dict[str, str] | None:
	files = {"archmonitor.yaml": config("  max_injected_dependencies: 1")}
	names = ["Repo", "Clock"][:count]
	if lang == "java":
		for name in names:
			path, content = java_source("api", name)
			files[path] = content
		params = ", ".join(f"{name} {name.lower()}" for name in names)
		fields = "\n".join(f"    {name} {name.lower()};" for name in names)
		path, content = java_source(
			"api",
			"Service",
			f"{fields}\n    public Service({params}) {{}}",
		)
		files[path] = content
	elif lang == "csharp":
		for name in names:
			path, content = csharp_source("api", name)
			files[path] = content
		params = ", ".join(f"{name} {name.lower()}" for name in names)
		fields = "\n".join(f"    {name} {name.lower()};" for name in names)
		path, content = csharp_source(
			"api",
			"Service",
			f"{fields}\n    public Service({params}) {{}}",
		)
		files[path] = content
	elif lang == "typescript":
		params = ", ".join(f"private {name.lower()}: {name}" for name in names)
		files["src/api/service.ts"] = (
			"".join(f"class {name} {{}}\n" for name in names)
			+ f"\nexport class Service {{\n  constructor({params}) {{}}\n}}\n"
		)
	elif lang == "javascript":
		params = ", ".join(name.lower() for name in names)
		files["src/api/service.js"] = (
			"".join(f"class {name} {{}}\n" for name in names)
			+ f"\nexport class Service {{\n  constructor({params}) {{}}\n}}\n"
		)
	elif lang == "python":
		params = ", ".join(name.lower() for name in names)
		files["src/api/service.py"] = (
			f"class Service:\n    def __init__(self, {params}):\n        pass\n"
		)
	elif lang == "cpp":
		params = ", ".join(f"{name}* {name.lower()}" for name in names)
		files["src/api/service.hpp"] = (
			"".join(f"class {name} {{}};\n" for name in names)
			+ f"\nclass Service {{\npublic:\n    Service({params});\n}};\n"
		)
	elif lang == "rust":
		params = ", ".join(f"{name.lower()}: {name}" for name in names)
		files["src/lib.rs"] = (
			"".join(f"pub struct {name};\n" for name in names)
			+ f"\npub struct Service;\n\nimpl Service {{\n    pub fn new({params}) -> Self {{ Service }}\n}}\n"
		)
	else:
		return None
	return files


def nested_files(lang: str, nested: bool) -> dict[str, str] | None:
	files = {"archmonitor.yaml": config("  no_nested_types: true")}
	if lang == "java":
		if nested:
			path, content = java_source("api", "Reader", "    class State {}")
			files[path] = content
		else:
			path, content = java_source("api", "Reader")
			files[path] = content
			path, content = java_source("api", "State")
			files[path] = content
	elif lang == "csharp":
		if nested:
			path, content = csharp_source("api", "Reader", "    class State {}")
			files[path] = content
		else:
			path, content = csharp_source("api", "Reader")
			files[path] = content
			path, content = csharp_source("api", "State")
			files[path] = content
	elif lang == "typescript":
		files["src/api/reader.ts"] = (
			"export function reader() {\n  class State {}\n  return State;\n}\n"
			if nested
			else "export class Reader {}\nexport class State {}\n"
		)
	elif lang == "javascript":
		files["src/api/reader.js"] = (
			"export function reader() {\n  class State {}\n  return State;\n}\n"
			if nested
			else "export class Reader {}\nexport class State {}\n"
		)
	elif lang == "python":
		files["src/api/reader.py"] = (
			"class Reader:\n    class State:\n        pass\n" if nested else "class Reader:\n    pass\n\nclass State:\n    pass\n"
		)
	elif lang == "c":
		files["src/api/reader.c"] = (
			"struct Reader {\n    struct State { int n; } state;\n};\n"
			if nested
			else "struct Reader { int n; };\nstruct State { int n; };\n"
		)
	elif lang == "cpp":
		files["src/api/reader.hpp"] = (
			"class Reader {\n    class State {};\n};\n" if nested else "class Reader {};\nclass State {};\n"
		)
	elif lang == "rust":
		files["src/lib.rs"] = (
			"pub struct Reader;\n\nimpl Reader {\n    pub fn state() {\n        struct State;\n    }\n}\n"
			if nested
			else "pub struct Reader;\npub struct State;\n"
		)
	else:
		return None
	return files


def types_package_files(lang: str, count: int) -> dict[str, str] | None:
	if lang == "stub":
		return None
	files = {"archmonitor.yaml": config("  max_types_per_package: 1")}
	if lang == "java":
		path, content = java_source("api", "One")
		files[path] = content
		if count > 1:
			path, content = java_source("api", "Two")
			files[path] = content
	elif lang == "csharp":
		path, content = csharp_source("api", "One")
		files[path] = content
		if count > 1:
			path, content = csharp_source("api", "Two")
			files[path] = content
	elif lang == "typescript":
		files["src/api/types.ts"] = "export interface One { value: number }\n" + (
			"export interface Two { value: number }\n" if count > 1 else ""
		)
	elif lang == "javascript":
		files["src/api/types.js"] = "export class One {}\n" + ("export class Two {}\n" if count > 1 else "")
	elif lang == "python":
		files["src/api/types.py"] = "class One:\n    pass\n" + ("\nclass Two:\n    pass\n" if count > 1 else "")
	elif lang == "c":
		files["src/api/types.c"] = "struct One { int n; };\n" + ("struct Two { int n; };\n" if count > 1 else "")
	elif lang == "cpp":
		files["src/api/types.hpp"] = "class One {};\n" + ("class Two {};\n" if count > 1 else "")
	elif lang == "rust":
		files["src/lib.rs"] = "pub struct One;\n" + ("pub struct Two;\n" if count > 1 else "")
	return files


def types_file_files(lang: str, count: int) -> dict[str, str] | None:
	files = types_package_files(lang, count)
	if files is None:
		return None
	if lang == "java":
		files = {"archmonitor.yaml": files["archmonitor.yaml"]}
		if count > 1:
			# Two package-private types in one file is valid Java and trips the limit.
			files["src/api/Types.java"] = "package api;\n\nclass Types {}\n\nclass Extra {}\n"
		else:
			path, content = java_source("api", "One")
			files[path] = content
	if lang == "csharp":
		files = {"archmonitor.yaml": files["archmonitor.yaml"]}
		if count > 1:
			files["src/api/Types.cs"] = "namespace api;\n\nclass Types {}\n\nclass Extra {}\n"
		else:
			path, content = csharp_source("api", "One")
			files[path] = content
	if lang == "javascript":
		files["src/api/types.js"] = "export class One {}\n" + ("export class Two {}\n" if count > 1 else "")
	files["archmonitor.yaml"] = config("  max_types_per_file: 1")
	return files


def lines_file(lang: str, long: bool) -> dict[str, str]:
	files = {"archmonitor.yaml": config("  max_lines_per_file: 4")}
	path, short = unit(lang)
	if lang == "rust":
		path = "src/lib.rs"
	if lang == "stub":
		body = "one\n" if not long else "one\ntwo\nthree\nfour\nfive\nsix\n"
	elif long:
		body = long_file_body(lang)
	else:
		body = short
	files[path] = body
	return files


def long_file_body(lang: str) -> str:
	return {
		"java": (
			"package api;\n"
			"\n"
			"public class One {\n"
			"    int extra1 = 1;\n"
			"    int extra2 = 2;\n"
			"    int extra3 = 3;\n"
			"    int extra4 = 4;\n"
			"    int extra5 = 5;\n"
			"}\n"
		),
		"csharp": (
			"namespace api;\n"
			"\n"
			"public class One {\n"
			"    int extra1 = 1;\n"
			"    int extra2 = 2;\n"
			"    int extra3 = 3;\n"
			"    int extra4 = 4;\n"
			"    int extra5 = 5;\n"
			"}\n"
		),
		"typescript": "".join(f"export const extra{i} = {i};\n" for i in range(1, 7)),
		"javascript": "".join(f"export const extra{i} = {i};\n" for i in range(1, 7)),
		"python": "".join(f"EXTRA{i} = {i}\n" for i in range(1, 7)),
		"c": "int one(void) { return 1; }\n" + "".join(f"int extra{i} = {i};\n" for i in range(1, 6)),
		"cpp": "int one() { return 1; }\n" + "".join(f"int extra{i} = {i};\n" for i in range(1, 6)),
		"rust": "pub fn one() {}\n" + "".join(f"pub fn extra{i}() {{}}\n" for i in range(1, 6)),
	}[lang]


def function_files(lang: str, rule: str, failing: bool) -> dict[str, str] | None:
	if lang == "stub":
		return None
	limit = {"lines": 4, "nest": 1, "cyclo": 1}[rule]
	key = {"lines": "max_function_lines", "nest": "max_nesting_depth", "cyclo": "max_cyclomatic_complexity"}[rule]
	files = {"archmonitor.yaml": config(f"  {key}: {limit}")}
	if lang == "java":
		if not failing:
			inner = "    return n;\n"
		elif rule == "lines":
			inner = "    int a = 1;\n    int b = 2;\n    int c = 3;\n    return a + b + c + n;\n"
		elif rule == "nest":
			inner = "    if (n > 0) {\n      if (n > 1) {\n        return n;\n      }\n    }\n    return 0;\n"
		else:
			inner = "    if (n > 0) {\n      return n;\n    }\n    return 0;\n"
		files["src/api/Handler.java"] = (
			f"package api;\n\npublic class Handler {{\n  int handle(int n) {{\n{inner}  }}\n}}\n"
		)
	elif lang == "csharp":
		if not failing:
			inner = "    return n;\n"
		elif rule == "lines":
			inner = "    int a = 1;\n    int b = 2;\n    int c = 3;\n    return a + b + c + n;\n"
		elif rule == "nest":
			inner = "    if (n > 0) {\n      if (n > 1) {\n        return n;\n      }\n    }\n    return 0;\n"
		else:
			inner = "    if (n > 0) {\n      return n;\n    }\n    return 0;\n"
		files["src/api/Handler.cs"] = (
			f"namespace api;\n\npublic class Handler {{\n  int Handle(int n) {{\n{inner}  }}\n}}\n"
		)
	elif lang == "typescript":
		if not failing:
			inner = "  return n;\n"
		elif rule == "lines":
			inner = "  const a = 1;\n  const b = 2;\n  const c = 3;\n  return a + b + c + n;\n"
		elif rule == "nest":
			inner = "  if (n > 0) {\n    if (n > 1) {\n      return n;\n    }\n  }\n  return 0;\n"
		else:
			inner = "  if (n > 0) {\n    return n;\n  }\n  return 0;\n"
		files["src/api/handler.ts"] = f"export function handle(n: number): number {{\n{inner}}}\n"
	elif lang == "javascript":
		if not failing:
			inner = "  return n;\n"
		elif rule == "lines":
			inner = "  const a = 1;\n  const b = 2;\n  const c = 3;\n  return a + b + c + n;\n"
		elif rule == "nest":
			inner = "  if (n > 0) {\n    if (n > 1) {\n      return n;\n    }\n  }\n  return 0;\n"
		else:
			inner = "  if (n > 0) {\n    return n;\n  }\n  return 0;\n"
		files["src/api/handler.js"] = f"export function handle(n) {{\n{inner}}}\n"
	elif lang == "python":
		if not failing:
			inner = "    return n\n"
		elif rule == "lines":
			inner = "    a = 1\n    b = 2\n    c = 3\n    return a + b + c + n\n"
		elif rule == "nest":
			inner = "    if n > 0:\n        if n > 1:\n            return n\n    return 0\n"
		else:
			inner = "    if n > 0:\n        return n\n    return 0\n"
		files["src/api/handler.py"] = f"def handle(n):\n{inner}"
	elif lang == "c":
		if not failing:
			inner = "    return n;\n"
		elif rule == "lines":
			inner = "    int a = 1;\n    int b = 2;\n    int c = 3;\n    return a + b + c + n;\n"
		elif rule == "nest":
			inner = "    if (n > 0) {\n        if (n > 1) {\n            return n;\n        }\n    }\n    return 0;\n"
		else:
			inner = "    if (n > 0) {\n        return n;\n    }\n    return 0;\n"
		files["src/api/handler.c"] = f"int handle(int n) {{\n{inner}}}\n"
	elif lang == "cpp":
		if not failing:
			inner = "    return n;\n"
		elif rule == "lines":
			inner = "    int a = 1;\n    int b = 2;\n    int c = 3;\n    return a + b + c + n;\n"
		elif rule == "nest":
			inner = "    if (n > 0) {\n        if (n > 1) {\n            return n;\n        }\n    }\n    return 0;\n"
		else:
			inner = "    if (n > 0) {\n        return n;\n    }\n    return 0;\n"
		files["src/api/handler.cpp"] = f"int handle(int n) {{\n{inner}}}\n"
	elif lang == "rust":
		if not failing:
			inner = "    n\n"
		elif rule == "lines":
			inner = "    let a = 1;\n    let b = 2;\n    let c = 3;\n    a + b + c + n\n"
		elif rule == "nest":
			inner = "    if n > 0 {\n        if n > 1 {\n            return n;\n        }\n    }\n    0\n"
		else:
			inner = "    if n > 0 {\n        return n;\n    }\n    0\n"
		files["src/lib.rs"] = f"pub fn handle(n: i32) -> i32 {{\n{inner}}}\n"
	return files


def braces(head: str, step: str, tail: str, indent: str) -> str:
	"""A function that adds up the positive numbers."""
	lines = [f"{head} {{", f"    {step} {{", "        if (n > 0) {", "            sum += n;", "        }", "    }", "    return sum;", "}"]
	lines.insert(1, f"    {tail};")
	return "".join(f"{indent}{line}\n" for line in lines)


def duplicate_files(lang: str, failing: bool) -> dict[str, str]:
	"""Two files. In the failing tree, both hold the same function."""
	files = {"archmonitor.yaml": config("  no_duplicate_code:\n    min_tokens: 25")}
	if lang == "stub":
		files["src/api/one.stub"] = "one\n"
		return files
	if lang == "java":
		body = braces("static int total(int[] all)", "for (int n : all)", "int sum = 0", "    ")
		files["src/shop/Orders.java"] = f"package shop;\n\nclass Orders {{\n{body}}}\n"
		files["src/shop/Refunds.java"] = f"package shop;\n\nclass Refunds {{\n{body if failing else ''}}}\n"
	elif lang == "csharp":
		body = braces("static int Total(int[] all)", "foreach (int n in all)", "int sum = 0", "    ")
		files["src/shop/Orders.cs"] = f"namespace shop;\n\nclass Orders {{\n{body}}}\n"
		files["src/shop/Refunds.cs"] = f"namespace shop;\n\nclass Refunds {{\n{body if failing else ''}}}\n"
	elif lang in {"typescript", "javascript"}:
		ext, types = ("ts", (": number[]", ": number")) if lang == "typescript" else ("js", ("", ""))
		body = braces(f"function total(all{types[0]}){types[1]}", "for (const n of all)", "let sum = 0", "")
		files[f"src/shop/orders.{ext}"] = f"export {body}"
		files[f"src/shop/refunds.{ext}"] = f"export {body}" if failing else "export const refunds = [];\n"
	elif lang == "python":
		body = "def total(numbers):\n    result = 0\n    for n in numbers:\n        if n > 0:\n            result = result + n\n    return round(result, 2)\n"
		files["src/shop/orders.py"] = body
		files["src/shop/refunds.py"] = body if failing else "refunds = []\n"
	elif lang in {"c", "cpp"}:
		body = braces("static int total(const int *all, int count)", "for (int i = 0; i < count; i++)", "int sum = 0", "").replace("n > 0", "all[i] > 0").replace("+= n", "+= all[i]")
		files[f"src/shop/orders.{lang}"] = body
		files[f"src/shop/refunds.{lang}"] = body if failing else "int refunds = 0;\n"
	else:
		body = "pub fn total(all: &[i32]) -> i32 {\n    let mut sum = 0;\n    for n in all {\n        if *n > 0 {\n            sum += n;\n        }\n    }\n    sum\n}\n"
		files["src/lib.rs"] = "pub mod orders;\npub mod refunds;\n"
		files["src/orders.rs"] = body
		files["src/refunds.rs"] = body if failing else "pub const REFUNDS: i32 = 0;\n"
	return files


RULES = [
	"go_interface_ownership",
	"no_go_private_results",
	"go_package_contents",
	"max_go_exported_types",
	"no_go_blank_imports",
	"no_private_header_leaks",
	"independent_packages",
	"no_unresolved_project_imports",
	"max_package_fan_in",
	"no_file_cycles",
	"min_interface_implementations",
	"max_package_width",
	"max_package_depth",
	"max_injected_dependencies",
	"package_dependency_direction",
	"no_package_cycles",
	"max_package_fan_out",
	"no_internal_imports",
	"no_nested_types",
	"no_production_depends_on_test",
	"forbidden_dependencies",
	"no_duplicate_code",
	"no_unused_code",
	"max_types_per_package",
	"max_types_per_file",
	"max_lines_per_file",
	"max_function_lines",
	"max_nesting_depth",
	"max_cyclomatic_complexity",
	"protected_dependencies",
	"no_base_uses_derived",
	"no_type_cycles",
	"namespace_matches_folders",
	"no_undeclared_dependencies",
	"no_relative_package_imports",
	"no_private_python_imports",
	"no_duplicate_rust_loads",
	"no_unreachable_files",
]


def build_rule(rule: str) -> dict:
	languages = {}
	for lang, _label in LANGUAGES:
		languages[lang] = pair_for(rule, lang)
	return {"rule": rule, "languages": languages}


def boundary_pair(rule, lang, trees):
	if trees is None:
		value = 2 if rule.startswith("max_") else "true"
		files = {"archmonitor.yaml": config(f"  {rule}: {value}")}
		if lang in go_kotlin_examples.LANGUAGES:
			files.update(go_kotlin_examples.tree(lang, ("api",)))
			if lang == "go":
				files["go.mod"] = go_kotlin_examples.GO_MOD
		else:
			path, content = unit(lang)
			files[path] = content
		skip = na(lang, files, "This check does not apply to this language.")
		return {"pass": skip, "fail": skip, "expect_pass": False, "expect_fail": False}
	ok, bad, note = trees
	return {
		"pass": example(lang, ok, note, "**Result:** the check reports no finding."),
		"fail": example(lang, bad, note, "**Result:** the check reports a finding."),
		"expect_pass": True,
		"expect_fail": True,
	}


def no_file_cycles_trees(lang):
	if lang not in {"typescript", "javascript", "python", "c", "cpp"}:
		return None
	ext, dep = {
		"typescript": ("ts", "import './{}';\n"),
		"javascript": ("js", "import './{}.js';\n"),
		"python": ("py", "from . import {}\n"),
		"c": ("h", '#include "{}.h"\n'),
		"cpp": ("hpp", '#include "{}.hpp"\n'),
	}[lang]
	ok = {"archmonitor.yaml": config("  no_file_cycles: true"), f"src/a.{ext}": dep.format("b"), f"src/b.{ext}": "\n"}
	return ok, {**ok, f"src/b.{ext}": dep.format("a")}, "The second import closes a loop inside one directory."


def package_tree(lang, imports):
	files = {}
	if lang == "go":
		files["go.mod"] = go_kotlin_examples.GO_MOD
	if lang == "rust":
		files["src/lib.rs"] = "".join(f"mod {p};\n" for p in imports)
	for name, target in imports.items():
		if lang in go_kotlin_examples.LANGUAGES:
			files.update(go_kotlin_examples.tree(lang, (name, target) if target else (name,)))
		elif lang in {"java", "csharp"}:
			decl = java_source if lang == "java" else csharp_source
			using = f"{target}.{target.capitalize()}" if target and lang == "java" else target
			path, text = decl(name, name.capitalize(), "", [using] if using else [])
			files[path] = text
		elif lang in {"c", "cpp"}:
			ext = "h" if lang == "c" else "hpp"
			files[f"src/{name}/api.{ext}"] = f'#include "../{target}/api.{ext}"\n' if target else "void save();\n"
		elif lang == "rust":
			files[f"src/{name}.rs"] = f"use crate::{target}::Item;\n" if target else "pub struct Item;\n"
		elif lang == "python":
			files[f"src/{name}/api.py"] = f"from {target}.api import value\n" if target else "value = 1\n"
		else:
			ext = "js" if lang == "javascript" else "ts"
			files[f"src/{name}/api.{ext}"] = f"import '../{target}/api.{ext}';\n" if target else "export const value = 1;\n"
	return files


def max_package_fan_in_trees(lang):
	if lang == "stub":
		return None
	def tree(extra):
		files = package_tree(lang, {"hub": None, "orders": "hub", "sales": extra})
		limit = 2 if lang == "rust" else 1
		files["archmonitor.yaml"] = config(f"  max_package_fan_in: {limit}")
		return files
	return tree(None), tree("hub"), "Adding a consumer takes the hub over its limit."


def no_unresolved_project_imports_trees(lang):
	if lang == "stub":
		return None
	def tree(target):
		files = package_tree(lang, {"orders": target})
		if lang == "rust" and target:
			files["src/orders.rs"] = "mod missing;\n"
		files["archmonitor.yaml"] = config("  no_unresolved_project_imports: {project_prefixes: [missing, 'crate', 'example.com/demo']}")
		return files
	return tree(None), tree("missing"), "The project declares no package called missing."


def independent_packages_trees(lang):
	if lang == "stub":
		return None
	def tree(peer):
		files = package_tree(lang, {"orders": peer, "sales": None})
		parent = "demo" if lang == "rust" else "src"
		files["archmonitor.yaml"] = config(f"  independent_packages: {{parents: [{parent}, '.']}}")
		return files
	return tree(None), tree("sales"), "Orders and sales are independent features."


def no_private_header_leaks_trees(lang):
	if lang not in {"c", "cpp"}:
		return None
	ext = "h" if lang == "c" else "hpp"
	ok = {"archmonitor.yaml": config("  no_private_header_leaks: true"), f"src/pub.{ext}": "void save();\n", f"src/impl.{ext}": "void write();\n"}
	return ok, {**ok, f"src/pub.{ext}": f'#include "impl.{ext}"\n'}, "A public header should hide its implementation."


def no_go_blank_imports_trees(lang):
	if lang != "go":
		return None
	def tree(package):
		return {"archmonitor.yaml": config("  no_go_blank_imports: true"), "src/app.go": f'package {package}\nimport _ "net/http/pprof"\n'}
	return tree("main"), tree("app"), "Only the main package may import another package just for its initialization."


def max_go_exported_types_trees(lang):
	if lang != "go":
		return None
	def tree(extra):
		return {"archmonitor.yaml": config("  max_go_exported_types: 1"), "src/types.go": f"package api\ntype User struct{{}}\n{extra}"}
	return tree("type helper int\n"), tree("type Role int\n"), "The limit is one exported type."


def go_package_contents_trees(lang):
	if lang != "go":
		return None
	def tree(kind):
		return {"archmonitor.yaml": config("  go_package_contents: {only: interfaces}"), "src/api.go": f"package ports\ntype Reader {kind}{{}}\n"}
	return tree("interface"), tree("struct"), "This package declares interfaces only."


def no_go_private_results_trees(lang):
	if lang != "go":
		return None
	def tree(name):
		return {"archmonitor.yaml": config("  no_go_private_results: true"), "src/api.go": f"package api\ntype {name} struct{{}}\nfunc Find() *{name} {{ return nil }}\n"}
	return tree("Row"), tree("row"), "Callers should be able to name the result type."


def go_interface_ownership_trees(lang):
	if lang != "go":
		return None
	def tree(ports):
		return {"archmonitor.yaml": config(f"  go_interface_ownership: {{ports: [{ports}]}}"), "go.mod": go_kotlin_examples.GO_MOD,
			"src/data/db.go": "package data\ntype Reader interface { Get() }\n",
			"src/app/app.go": 'package app\nimport "example.com/demo/src/data"\nfunc Run(r data.Reader) {}\n'}
	return tree("src/data"), tree("src/ports"), "The consumer imports an interface from a different package."


def protected_dependencies_trees(lang):
	if lang == "stub":
		return None
	def tree(consumer):
		files = package_tree(lang, {consumer: "data", "data": None})
		root = "demo::" if lang == "rust" else "" if lang in {"java", "kotlin", "csharp"} else "src/"
		files["archmonitor.yaml"] = config(f"  protected_dependencies: {{targets: [{{to: {root}data, allow: [{root}adapter]}}]}}")
		return files
	return tree("adapter"), tree("orders"), "Only the adapter may use the data package."


def no_type_cycles_trees(lang):
	if lang not in {"java", "csharp", "kotlin"}:
		return None
	config_file = {"archmonitor.yaml": config("  no_type_cycles: true")}

	def files(cycle):
		if lang == "kotlin":
			back = "(val order: Order)" if cycle else ""
			return {
				**config_file,
				"src/api/Order.kt": "package api\n\nclass Order(val line: Line)\n",
				"src/api/Line.kt": f"package api\n\nclass Line{back}\n",
			}
		source = java_source if lang == "java" else csharp_source
		order = source("api", "Order", "    public Line line;")
		line = source("api", "Line", "    public Order order;" if cycle else "")
		return {**config_file, **dict([order, line])}

	return files(False), files(True), "A reference from Line back to Order closes the cycle."


def no_base_uses_derived_trees(lang):
	if lang != "csharp":
		return None
	ok = {
		"archmonitor.yaml": config("  no_base_uses_derived: true"),
		"src/Base.cs": "namespace Shape;\npublic class Base {}\n",
		"src/Leaf.cs": "namespace Shape;\npublic class Leaf : Base {}\n",
	}
	bad = {**ok, "src/Base.cs": "namespace Shape;\npublic class Base { public Leaf Make() => new Leaf(); }\n"}
	return ok, bad, "The factory method couples Base to its subclass Leaf."


def namespace_matches_folders_examples(lang: str) -> dict:
	files = {"archmonitor.yaml": config("  namespace_matches_folders: true")}
	if lang != "csharp":
		if lang in go_kotlin_examples.LANGUAGES:
			files.update(go_kotlin_examples.tree(lang, ("api",)))
			if lang == "go":
				files["go.mod"] = go_kotlin_examples.GO_MOD
		else:
			path, content = unit(lang)
			files[path] = content
		skip = na(lang, files, "This check applies to C# projects.")
		return {"pass": skip, "fail": skip, "expect_pass": False, "expect_fail": False}
	files["src/Orders.csproj"] = '<Project Sdk="Microsoft.NET.Sdk" />\n'
	path = "src/Data/Item.cs"
	ok = {**files, path: "namespace Orders.Data;\npublic class Item {}\n"}
	bad = {**files, path: "namespace Views;\npublic class Item {}\n"}
	note = "The Data folder under Orders.csproj gives the namespace Orders.Data."
	return {
		"pass": example(lang, ok, note, "The check reports no finding."),
		"fail": example(lang, bad, note, "The check reports a namespace mismatch."),
		"expect_pass": True,
		"expect_fail": True,
	}


def unsupported(lang: str, base: dict, message: str) -> dict:
	if lang in go_kotlin_examples.LANGUAGES:
		base.update(go_kotlin_examples.tree(lang, ("app",)))
		if lang == "go":
			base["go.mod"] = go_kotlin_examples.GO_MOD
	else:
		path, content = unit(lang)
		base[path] = content
	skip = na(lang, base, message)
	return {"pass": skip, "fail": skip, "expect_pass": False, "expect_fail": False}


def npm_pair(rule: str, lang: str) -> dict:
	base = {"archmonitor.yaml": config(f"  {rule}: true")}
	if lang not in {"javascript", "typescript"}:
		return unsupported(lang, base, "This check applies to JavaScript and TypeScript only.")
	ext = "js" if lang == "javascript" else "ts"
	if rule == "no_relative_package_imports":
		base.update({"src/app/package.json": '{}\n', "src/shop/package.json": '{"name":"shop","exports":"./index.js"}\n', "src/shop/index.js": "export {};\n"})
		ok = {**base, f"src/app/main.{ext}": "import 'shop';\n"}
		fail = {**base, f"src/app/main.{ext}": "import '../shop/index.js';\n"}
		return {
			"pass": example(lang, ok, "Use the package name.", "**Result:** the check reports no finding."),
			"fail": example(lang, fail, "A relative import leaves the package.", "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	base[f"src/app.{ext}"] = "import 'shop';\n"
	ok = {**base, "package.json": '{"dependencies":{"shop":"1"}}\n'}
	fail = {**base, "package.json": '{"devDependencies":{"shop":"1"}}\n'}
	return {
		"pass": example(lang, ok, "The application declares its runtime dependency.", "**Result:** the check reports no finding."),
		"fail": example(lang, fail, "The application uses a development dependency at runtime.", "**Result:** the check reports a finding."),
		"expect_pass": True,
		"expect_fail": True,
	}


def python_api_pair(rule: str, lang: str) -> dict:
	base = {"archmonitor.yaml": config(f"  {rule}: true")}
	if lang != "python":
		return unsupported(lang, base, "This check applies to Python only.")
	base["src/shop/_data.py"] = "value = 1\n"
	base["src/shop/__init__.py"] = "from ._data import value\n"
	ok = {**base, "src/client/main.py": "from shop import value\n"}
	fail = {**base, "src/client/main.py": "from shop._data import value\n"}
	return {
		"pass": example(lang, ok, "Import the re-exported name.", "**Result:** the check reports no finding."),
		"fail": example(lang, fail, "The client imports a private module.", "**Result:** the check reports a finding."),
		"expect_pass": True,
		"expect_fail": True,
	}


def reachability_pair(rule: str, lang: str) -> dict:
	layout = {
		"typescript": ("main.ts", "part.ts", "import './part';", "export {};"),
		"javascript": ("main.js", "part.js", "import './part.js';", "export {};"),
		"python": ("main.py", "part.py", "import part", "value = 1"),
		"rust": ("lib.rs", "part.rs", "mod part;", "pub struct Part;"),
		"c": ("main.c", "part.h", '#include "part.h"', 'struct Part { int x; };'),
		"cpp": ("main.cpp", "part.hpp", '#include "part.hpp"', 'struct Part { int x; };'),
	}
	if lang not in layout:
		base = {"archmonitor.yaml": config(f"  {rule}: false")}
		return unsupported(lang, base, "This rule requires file-level dependencies in a supported language.")
	entry, other, use, source = layout[lang]
	base = {
		"archmonitor.yaml": config(f"  {rule}:\n    entry_files: [src/{entry}]"),
		f"src/{other}": source + "\n",
	}
	ok = {**base, f"src/{entry}": use + "\n"}
	fail = {**base, f"src/{entry}": "\n"}
	return {
		"pass": example(lang, ok, "The entry file loads the other file.", "**Result:** the check reports no finding."),
		"fail": example(lang, fail, "The entry file loads nothing.", "**Result:** the check reports a finding."),
		"expect_pass": True,
		"expect_fail": True,
	}


def rust_load_pair(rule: str, lang: str) -> dict:
	base = {"archmonitor.yaml": config(f"  {rule}: true")}
	if lang != "rust":
		return unsupported(lang, base, "This check applies to Rust only.")
	base["src/common.rs"] = "pub struct Item;\n"
	ok = {**base, "src/lib.rs": "pub mod common;\npub use common as copy;\n"}
	fail = {**base, "src/lib.rs": 'pub mod common;\n#[path = "common.rs"]\npub mod copy;\n'}
	return {
		"pass": example(lang, ok, "Re-export one module under another name.", "**Result:** the check reports no finding."),
		"fail": example(lang, fail, "Two modules load the same source file.", "**Result:** the check reports a finding."),
		"expect_pass": True,
		"expect_fail": True,
	}


def pair_for(rule: str, lang: str) -> dict:
	if rule == "go_interface_ownership":
		return boundary_pair(rule, lang, go_interface_ownership_trees(lang))
	if rule == "no_go_private_results":
		return boundary_pair(rule, lang, no_go_private_results_trees(lang))
	if rule == "go_package_contents":
		return boundary_pair(rule, lang, go_package_contents_trees(lang))
	if rule == "max_go_exported_types":
		return boundary_pair(rule, lang, max_go_exported_types_trees(lang))
	if rule == "no_go_blank_imports":
		return boundary_pair(rule, lang, no_go_blank_imports_trees(lang))
	if rule == "no_private_header_leaks":
		return boundary_pair(rule, lang, no_private_header_leaks_trees(lang))
	if rule == "independent_packages":
		return boundary_pair(rule, lang, independent_packages_trees(lang))
	if rule == "no_unresolved_project_imports":
		return boundary_pair(rule, lang, no_unresolved_project_imports_trees(lang))
	if rule == "max_package_fan_in":
		return boundary_pair(rule, lang, max_package_fan_in_trees(lang))
	if rule == "no_file_cycles":
		return boundary_pair(rule, lang, no_file_cycles_trees(lang))
	if rule == "protected_dependencies":
		return boundary_pair(rule, lang, protected_dependencies_trees(lang))
	if rule == "no_base_uses_derived":
		return boundary_pair(rule, lang, no_base_uses_derived_trees(lang))
	if rule == "no_type_cycles":
		return boundary_pair(rule, lang, no_type_cycles_trees(lang))
	if rule == "namespace_matches_folders":
		return namespace_matches_folders_examples(lang)
	if rule == "no_duplicate_rust_loads":
		return rust_load_pair(rule, lang)
	if rule == "no_unreachable_files":
		return reachability_pair(rule, lang)
	if rule == "no_private_python_imports":
		return python_api_pair(rule, lang)
	if rule in {"no_undeclared_dependencies", "no_relative_package_imports"}:
		return npm_pair(rule, lang)
	if lang in go_kotlin_examples.LANGUAGES:
		return go_kotlin_examples.pair(rule, lang, config, example)
	note = "This example lowers the limit so the files stay short."
	if rule == "max_package_width":
		pass_note = (
			"`src/lib.rs` is the only child of the crate, so its width is 1."
			if lang == "rust"
			else note
		)
		fail_note = (
			"The crate has three child modules and `src/lib.rs`, so its width is 4."
			if lang == "rust"
			else note
		)
		return {
			"pass": example(lang, width_files(lang, 0 if lang == "rust" else 2), pass_note, "**Result:** the check reports no finding."),
			"fail": example(lang, width_files(lang, 3), fail_note, "**Result:** the check reports a finding because the package is wider than the limit."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_package_depth":
		if lang not in {"java", "csharp", "rust"}:
			note += " The project directory has depth 0 and `src` has depth 1."
		return {
			"pass": example(lang, depth_files(lang, False), note, "**Result:** the check reports no finding."),
			"fail": example(lang, depth_files(lang, True), note, "**Result:** the check reports a finding because the package is deeper than the limit."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_package_fan_out":
		if lang == "stub":
			return {
				"pass": na(lang, fan_files(lang, 1), "Stub emits no dependency edges."),
				"fail": na(lang, fan_files(lang, 3), "Stub emits no dependency edges, so fan-out stays 0."),
				"expect_pass": False,
				"expect_fail": False,
			}
		fan_note = (
			"Rust `mod` edges count as package dependencies. The crate root depends on one module, and that module stays within the limit."
			if lang == "rust"
			else note
		)
		fan_fail = (
			"Rust `mod` edges count as package dependencies."
			if lang == "rust"
			else note
		)
		return {
			"pass": example(lang, fan_files(lang, 1), fan_note, "**Result:** the check reports no finding."),
			"fail": example(lang, fan_files(lang, 3), fan_fail, "**Result:** the check reports a finding because the package depends on more packages than the limit."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "no_package_cycles":
		if lang == "stub":
			return {
				"pass": na(lang, cycle_files(lang, False), "Stub emits no dependency edges."),
				"fail": na(lang, cycle_files(lang, True), "Stub emits no dependency edges, so it cannot form a package cycle."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, cycle_files(lang, False), "The passing tree depends in one direction.", "**Result:** the check reports no finding."),
			"fail": example(lang, cycle_files(lang, True), "The failing tree depends in both directions.", "**Result:** the check reports a package cycle."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "package_dependency_direction":
		if lang == "stub":
			return {
				"pass": na(lang, direction_files(lang, False), "Stub emits no dependency edges."),
				"fail": na(lang, direction_files(lang, True), "Stub emits no dependency edges, so direction cannot fail."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, direction_files(lang, False), "Layers are ordered `api`, then `domain`. `api` may depend on `domain`.", "**Result:** the check reports no finding."),
			"fail": example(lang, direction_files(lang, True), "Layers are ordered `api`, then `domain`. `domain` may not depend on `api`.", "**Result:** the check reports a finding for the upward dependency."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "forbidden_dependencies":
		if lang == "stub":
			return {
				"pass": na(lang, forbidden_files(lang, False), "Stub emits no dependency edges."),
				"fail": na(lang, forbidden_files(lang, True), "Stub emits no dependency edges, so a forbidden pair cannot match."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, forbidden_files(lang, False), "The forbidden pair is domain to api. The passing tree depends the other way.", "**Result:** the check reports no finding."),
			"fail": example(lang, forbidden_files(lang, True), "The forbidden pair is domain to api.", "**Result:** the check reports a finding for that edge."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "no_duplicate_code":
		if lang == "stub":
			reason = "Stub reports no tokens, so its files are not compared."
			return {
				"pass": na(lang, duplicate_files(lang, False), reason),
				"fail": na(lang, duplicate_files(lang, True), reason),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, duplicate_files(lang, False), note, "**Result:** the check reports no finding."),
			"fail": example(lang, duplicate_files(lang, True), note, "**Result:** the check reports the block once, with all of its places."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "no_unused_code":
		pair = {}
		for outcome, unused_note, result in (
			("pass", unused_code_examples.PASS_NOTE, "**Result:** the check reports no finding."),
			("fail", unused_code_examples.FAIL_NOTES.get(lang, unused_code_examples.FAIL_NOTE), "**Result:** the check reports the function that nothing calls, with its full declaration."),
		):
			files = {"archmonitor.yaml": config("  no_unused_code: true"), **unused_code_examples.files(lang, outcome == "fail")}
			pair[outcome] = (
				na(lang, files, "Stub reports no uses, so the rule skips its files.")
				if lang == "stub"
				else example(lang, files, unused_note, result)
			)
		return {**pair, "expect_pass": lang != "stub", "expect_fail": lang != "stub"}
	if rule == "no_internal_imports":
		if lang == "stub":
			return {
				"pass": na(lang, internal_files(lang, False), "Stub emits no dependency edges."),
				"fail": na(lang, internal_files(lang, True), "Stub emits no dependency edges, so an internal import cannot be recorded."),
				"expect_pass": False,
				"expect_fail": False,
			}
		internal_fail = (
			"The failing import targets a module named `internal`. A Rust module file with no `mod.rs` entry is otherwise treated as public."
			if lang == "rust"
			else "The failing import targets `api.hidden.Secret` in the nested `hidden` package."
			if lang == "java"
			else "The failing `using` targets the nested `api.hidden` namespace."
			if lang == "csharp"
			else "The failing import targets an internal unit."
		)
		return {
			"pass": example(lang, internal_files(lang, False), "The passing import targets the package entry." if lang in {"typescript", "javascript", "python"} else "The passing import targets the public package.", "**Result:** the check reports no finding."),
			"fail": example(lang, internal_files(lang, True), internal_fail, "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "no_production_depends_on_test":
		if lang == "stub":
			return {
				"pass": na(lang, prod_test_files(lang, False), "Stub emits no dependency edges."),
				"fail": na(lang, prod_test_files(lang, True), "Stub emits no dependency edges, so a production import of test code cannot be recorded."),
				"expect_pass": False,
				"expect_fail": False,
			}
		test_fail = (
			"Production code depends on `fixture_test.rs`. A file stem that ends with `_test` is a test path. `src/test.rs` is not. The check reports both the `mod` line that declares the module and the `use` line."
			if lang == "rust"
			else "Production code depends on a path under `test`."
		)
		return {
			"pass": example(lang, prod_test_files(lang, False), "Production code depends on production code.", "**Result:** the check reports no finding."),
			"fail": example(lang, prod_test_files(lang, True), test_fail, "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "min_interface_implementations":
		files = contract_files(lang, True)
		if files is None:
			empty = {"archmonitor.yaml": config("  min_interface_implementations:\n    min: 1")}
			path, content = unit(lang)
			empty[path] = content
			reason = {
				"javascript": "Plain JavaScript has no interface contracts. This check skips JavaScript.",
				"c": "C has no interface contracts. This check skips C.",
				"stub": "Stub emits no types, so this check has no contract to score.",
			}[lang]
			return {
				"pass": na(lang, empty, reason),
				"fail": na(lang, empty, reason),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, contract_files(lang, True), "The contract has one concrete implementation.", "**Result:** the check reports no finding."),
			"fail": example(lang, contract_files(lang, False), "The contract has no concrete implementation.", "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_injected_dependencies":
		if inject_files(lang, 1) is None:
			empty = {"archmonitor.yaml": config("  max_injected_dependencies: 1")}
			path, content = unit(lang)
			empty[path] = content
			reason = "This language emits no injection facts."
			return {
				"pass": na(lang, empty, reason),
				"fail": na(lang, empty, reason),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, inject_files(lang, 1), note, "**Result:** the check reports no finding."),
			"fail": example(lang, inject_files(lang, 2), note, "**Result:** the check reports a finding because one site takes more collaborators than the limit."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "no_nested_types":
		if nested_files(lang, False) is None:
			empty = {"archmonitor.yaml": config("  no_nested_types: true"), "src/api/one.stub": "one\n"}
			return {
				"pass": na(lang, empty, "Stub emits no types."),
				"fail": na(lang, empty, "Stub emits no types."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, nested_files(lang, False), "Each type is declared at the top level.", "**Result:** the check reports no finding."),
			"fail": example(lang, nested_files(lang, True), "One type is declared inside another type or function.", "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_types_per_package":
		files = types_package_files(lang, 1)
		if files is None:
			empty = {"archmonitor.yaml": config("  max_types_per_package: 1"), "src/api/one.stub": "one\n"}
			return {
				"pass": na(lang, empty, "Stub emits no types, so the package type count stays 0."),
				"fail": na(lang, empty, "Stub emits no types, so the package type count stays 0."),
				"expect_pass": False,
				"expect_fail": False,
			}
		type_note = note
		if lang == "typescript":
			type_note = "This example lowers the limit so the files stay short. Interfaces count as one type each."
		return {
			"pass": example(lang, types_package_files(lang, 1), type_note, "**Result:** the check reports no finding."),
			"fail": example(lang, types_package_files(lang, 2), type_note, "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_types_per_file":
		files = types_file_files(lang, 1)
		if files is None:
			empty = {"archmonitor.yaml": config("  max_types_per_file: 1"), "src/api/one.stub": "one\n"}
			return {
				"pass": na(lang, empty, "Stub emits no types, so the file type count stays 0."),
				"fail": na(lang, empty, "Stub emits no types, so the file type count stays 0."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, types_file_files(lang, 1), note, "**Result:** the check reports no finding."),
			"fail": example(lang, types_file_files(lang, 2), note, "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule == "max_lines_per_file":
		return {
			"pass": example(lang, lines_file(lang, False), note, "**Result:** the check reports no finding."),
			"fail": example(lang, lines_file(lang, True), note, "**Result:** the check reports a finding because the file is longer than the limit."),
			"expect_pass": True,
			"expect_fail": True,
		}
	if rule in {"max_function_lines", "max_nesting_depth", "max_cyclomatic_complexity"}:
		kind = {"max_function_lines": "lines", "max_nesting_depth": "nest", "max_cyclomatic_complexity": "cyclo"}[rule]
		if function_files(lang, kind, False) is None:
			limit = {"lines": 4, "nest": 1, "cyclo": 1}[kind]
			key = {"lines": "max_function_lines", "nest": "max_nesting_depth", "cyclo": "max_cyclomatic_complexity"}[kind]
			empty = {"archmonitor.yaml": config(f"  {key}: {limit}"), "src/api/one.stub": "one\n"}
			return {
				"pass": na(lang, empty, "Stub emits no functions, so function-limit checks skip stub."),
				"fail": na(lang, empty, "Stub emits no functions, so function-limit checks skip stub."),
				"expect_pass": False,
				"expect_fail": False,
			}
		return {
			"pass": example(lang, function_files(lang, kind, False), note, "**Result:** the check reports no finding."),
			"fail": example(lang, function_files(lang, kind, True), note, "**Result:** the check reports a finding."),
			"expect_pass": True,
			"expect_fail": True,
		}
	raise KeyError(rule)


def main() -> int:
	if not BIN.is_file():
		print(f"missing archmonitor binary: {BIN}", file=sys.stderr)
		return 1
	OUT.mkdir(parents=True, exist_ok=True)
	for rule in RULES:
		payload = build_rule(rule)
		(OUT / f"{rule}.json").write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
	print(f"wrote {len(RULES)} example files to {OUT}")
	return 0


if __name__ == "__main__":
	sys.exit(main())
