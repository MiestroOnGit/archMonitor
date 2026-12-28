"""Pass and fail trees for the Go and Kotlin rule examples.

The Rust test matrix in `crates/archmonitor-cli/tests/language_checks` reads the
generated JSON, so each tree here is also a test case.
"""

from __future__ import annotations

import unused_code_examples

LANGUAGES = {"go", "kotlin"}

MODULE = "example.com/demo"
GO_MOD = f"module {MODULE}\n\ngo 1.21\n"

NO_FINDING = "**Result:** the check reports no finding."
FINDING = "**Result:** the check reports a finding."
SMALL_LIMIT = "This example lowers the limit so the files stay short."


def last(package: str) -> str:
	return package.replace("/", ".").rsplit(".", 1)[-1]


def go(package: str, body: str = "", imports: tuple[str, ...] = ()) -> str:
	lines = [f"package {package}\n"]
	lines += [f'import "{MODULE}/src/{name}"\n' for name in imports]
	if body:
		lines.append(body)
	return "\n".join(lines)


def kt(package: str, body: str, imports: tuple[str, ...] = ()) -> str:
	header = f"package {package}\n\n"
	if imports:
		header += "".join(f"import {name}\n" for name in imports) + "\n"
	return header + body


def go_uses(package: str, *targets: str) -> str:
	"""A Go file that calls `Run` of each target, because unused imports do not compile."""
	calls = "".join(f"\t{last(target)}.Run()\n" for target in targets)
	body = f"func Run() {{\n{calls}}}\n" if calls else "func Run() {}\n"
	return go(last(package), body, targets)


def kt_uses(package: str, *targets: str) -> str:
	names = [last(name).capitalize() for name in targets]
	fields = "".join(f"    val {name.lower()} = {name}()\n" for name in names)
	own = last(package).capitalize()
	body = f"class {own} {{\n{fields}}}\n" if fields else f"class {own}\n"
	return kt(package, body, tuple(f"{t}.{n}" for t, n in zip(targets, names)))


def tree(lang: str, *edges: tuple[str, ...]) -> dict[str, str]:
	"""Packages under src. Each edge tuple is a package and what it depends on."""
	files = {}
	for package, *targets in edges:
		if lang == "go":
			files[f"src/{package}/{last(package)}.go"] = go_uses(package, *targets)
		else:
			names = [name.replace("/", ".") for name in (package, *targets)]
			files[f"src/{package}/{last(package).capitalize()}.kt"] = kt_uses(*names)
	return files


def types(lang: str, *names: str) -> str:
	if lang == "go":
		return go("api", "\n".join(f"type {name} struct{{}}\n" for name in names))
	return kt("api", "\n".join(f"class {name}\n" for name in names))


def width(lang: str, count: int) -> dict[str, str]:
	names = ["One", "Two", "Three"][:count]
	ext = "go" if lang == "go" else "kt"
	return {
		f"src/api/{name.lower() if lang == 'go' else name}.{ext}": types(lang, name)
		for name in names
	}


def contract(lang: str, implemented: bool) -> dict[str, str]:
	if lang == "go":
		files = {"src/api/store.go": go("api", "type Store interface {\n\tGet(id string) (string, error)\n}\n")}
		if implemented:
			files["src/api/memory.go"] = go(
				"api",
				"type MemoryStore struct{}\n\nfunc (m *MemoryStore) Get(id string) (string, error) {\n\treturn id, nil\n}\n",
			)
		return files
	files = {"src/api/Store.kt": kt("api", "interface Store {\n    fun get(id: String): String\n}\n")}
	if implemented:
		files["src/api/MemoryStore.kt"] = kt(
			"api", "class MemoryStore : Store {\n    override fun get(id: String) = id\n}\n"
		)
	return files


def injection(lang: str, count: int) -> dict[str, str]:
	names = ["Repo", "Clock"][:count]
	if lang == "go":
		declared = "".join(f"type {name} struct{{}}\n\n" for name in names)
		fields = "".join(f"\t{name.lower()} *{name}\n" for name in names)
		params = ", ".join(f"{name.lower()} *{name}" for name in names)
		values = ", ".join(name.lower() for name in names)
		body = (
			f"{declared}type Service struct {{\n{fields}}}\n\n"
			f"func NewService({params}) *Service {{\n\treturn &Service{{{values}}}\n}}\n"
		)
		return {"src/api/service.go": go("api", body)}
	declared = "".join(f"class {name}\n\n" for name in names)
	params = ", ".join(f"private val {name.lower()}: {name}" for name in names)
	return {"src/api/Service.kt": kt("api", f"{declared}class Service({params})\n")}


def nested(lang: str, inside: bool) -> dict[str, str]:
	if lang == "go":
		body = (
			"func Read() int {\n\ttype state struct{ value int }\n\treturn state{1}.value\n}\n"
			if inside
			else "type Reader struct{}\n\ntype State struct{}\n"
		)
		return {"src/api/reader.go": go("api", body)}
	body = "class Reader {\n    class State\n}\n" if inside else "class Reader\n\nclass State\n"
	return {"src/api/Reader.kt": kt("api", body)}


def function(lang: str, kind: str) -> dict[str, str]:
	go_body = {
		"short": "\treturn n\n",
		"long": "\ta := 1\n\tb := 2\n\tc := 3\n\treturn a + b + c + n\n",
		"nested": "\tif n > 0 {\n\t\tif n > 1 {\n\t\t\treturn n\n\t\t}\n\t}\n\treturn 0\n",
		"branch": "\tif n > 0 {\n\t\treturn n\n\t}\n\treturn 0\n",
	}[kind]
	if lang == "go":
		return {"src/api/handler.go": go("api", f"func Handle(n int) int {{\n{go_body}}}\n")}
	kt_body = {
		"short": "    return n\n",
		"long": "    val a = 1\n    val b = 2\n    val c = 3\n    return a + b + c + n\n",
		"nested": "    if (n > 0) {\n        if (n > 1) {\n            return n\n        }\n    }\n    return 0\n",
		"branch": "    if (n > 0) {\n        return n\n    }\n    return 0\n",
	}[kind]
	return {"src/api/Handler.kt": kt("api", f"fun handle(n: Int): Int {{\n{kt_body}}}\n")}


def one_file(lang: str, *names: str) -> dict[str, str]:
	return {"src/api/types.go" if lang == "go" else "src/api/Types.kt": types(lang, *names)}


def duplicate(lang: str, failing: bool) -> dict[str, str]:
	"""Two files. In the failing tree, both hold the same function."""
	if lang == "go":
		body = "func total(all []int) int {\n\tsum := 0\n\tfor _, n := range all {\n\t\tif n > 0 {\n\t\t\tsum += n\n\t\t}\n\t}\n\treturn sum\n}\n"
		return {
			"src/orders/orders.go": go("orders", body),
			"src/refunds/refunds.go": go("refunds", body if failing else "type Refund struct{}\n"),
		}
	body = "fun total(all: List<Int>): Int {\n    var sum = 0\n    for (n in all) {\n        if (n > 0) {\n            sum += n\n        }\n    }\n    return sum\n}\n"
	return {
		"src/orders/Orders.kt": kt("orders", body),
		"src/refunds/Refunds.kt": kt("refunds", body if failing else "class Refund\n"),
	}


def function_rule(rule: str, limit: int, kind: str) -> dict:
	return {
		"config": f"  {rule}: {limit}",
		"pass": lambda lang: function(lang, "short"),
		"fail": lambda lang: function(lang, kind),
	}


LAYERS = "  package_dependency_direction:\n    layers: [api, domain]"

CASES = {
	"min_interface_implementations": {
		"config": "  min_interface_implementations:\n    min: 1",
		"notes": ("The contract has one concrete implementation.", "The contract has no concrete implementation."),
		"pass": lambda lang: contract(lang, True),
		"fail": lambda lang: contract(lang, False),
	},
	"max_package_width": {
		"config": "  max_package_width: 2",
		"pass": lambda lang: width(lang, 2),
		"fail": lambda lang: width(lang, 3),
	},
	"max_package_depth": {
		"config": "  max_package_depth: 2",
		"pass": lambda lang: tree(lang, ("a" if lang == "go" else "a/b/c",)),
		"fail": lambda lang: tree(lang, ("a/b" if lang == "go" else "a/b/c/d",)),
	},
	"max_injected_dependencies": {
		"config": "  max_injected_dependencies: 1",
		"pass": lambda lang: injection(lang, 1),
		"fail": lambda lang: injection(lang, 2),
	},
	"package_dependency_direction": {
		"config": LAYERS,
		"notes": (
			"Layers are ordered `api`, then `domain`. `api` may depend on `domain`.",
			"Layers are ordered `api`, then `domain`. `domain` may not depend on `api`.",
		),
		"pass": lambda lang: tree(lang, ("api", "domain"), ("domain",)),
		"fail": lambda lang: tree(lang, ("api",), ("domain", "api")),
	},
	"no_package_cycles": {
		"config": "  no_package_cycles: true",
		"notes": ("The passing tree depends in one direction.", "The failing tree depends in both directions."),
		"pass": lambda lang: tree(lang, ("api", "domain"), ("domain",)),
		"fail": lambda lang: tree(lang, ("api", "domain"), ("domain", "api")),
	},
	"max_package_fan_out": {
		"config": "  max_package_fan_out: 1",
		"pass": lambda lang: tree(lang, ("api", "billing"), ("billing",)),
		"fail": lambda lang: tree(lang, ("api", "billing", "catalog", "shipping"), ("billing",), ("catalog",), ("shipping",)),
	},
	"no_internal_imports": {
		"config": "  no_internal_imports: true",
		"extra": "encapsulation:\n  internal_names: [hidden]",
		"notes": (
			"The passing import targets the public package.",
			"The failing import targets `api/hidden`, which the config names as internal.",
		),
		"pass": lambda lang: tree(lang, ("api",), ("app", "api")),
		"fail": lambda lang: tree(lang, ("api",), ("api/hidden",), ("app", "api/hidden")),
	},
	"no_nested_types": {
		"config": "  no_nested_types: true",
		"notes": ("Each type is declared at the top level.", "One type is declared inside another type or function."),
		"pass": lambda lang: nested(lang, False),
		"fail": lambda lang: nested(lang, True),
	},
	"no_production_depends_on_test": {
		"config": "  no_production_depends_on_test: true",
		"notes": ("Production code depends on production code.", "Production code depends on a path under `test`."),
		"pass": lambda lang: tree(lang, ("api",), ("test",), ("app", "api")),
		"fail": lambda lang: tree(lang, ("api",), ("test",), ("app", "test")),
	},
	"forbidden_dependencies": {
		"config": '  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: api',
		"notes": (
			"The forbidden pair is domain to api. The passing tree depends the other way.",
			"The forbidden pair is domain to api.",
		),
		"pass": lambda lang: tree(lang, ("api", "domain"), ("domain",)),
		"fail": lambda lang: tree(lang, ("api",), ("domain", "api")),
	},
	"no_duplicate_code": {
		"config": "  no_duplicate_code:\n    min_tokens: 25",
		"pass": lambda lang: duplicate(lang, False),
		"fail": lambda lang: duplicate(lang, True),
	},
	"no_unused_code": {
		"config": "  no_unused_code: true",
		"notes": (unused_code_examples.PASS_NOTE, unused_code_examples.FAIL_NOTE),
		"pass": lambda lang: unused_code_examples.files(lang, False),
		"fail": lambda lang: unused_code_examples.files(lang, True),
	},
	"max_types_per_package": {
		"config": "  max_types_per_package: 1",
		"pass": lambda lang: width(lang, 1),
		"fail": lambda lang: width(lang, 2),
	},
	"max_types_per_file": {
		"config": "  max_types_per_file: 1",
		"pass": lambda lang: one_file(lang, "One"),
		"fail": lambda lang: one_file(lang, "One", "Two"),
	},
	"max_lines_per_file": {
		"config": "  max_lines_per_file: 4",
		"pass": lambda lang: one_file(lang, "One"),
		"fail": lambda lang: one_file(lang, "One", "Two", "Three"),
	},
	"max_function_lines": function_rule("max_function_lines", 4, "long"),
	"max_nesting_depth": function_rule("max_nesting_depth", 1, "nested"),
	"max_cyclomatic_complexity": function_rule("max_cyclomatic_complexity", 1, "branch"),
}

DEPTH_NOTE = " The project directory has depth 0 and `src` has depth 1."
GO_NOTES = {
	("max_package_depth", "pass"): DEPTH_NOTE,
	("max_package_depth", "fail"): DEPTH_NOTE,
	("no_package_cycles", "fail"): " The Go compiler rejects this tree too. The check finds it without a build.",
}


def pair(rule: str, lang: str, config, example) -> dict:
	"""Build both examples with the generator's `config` and `example`."""
	case = CASES[rule]
	notes = case.get("notes", (SMALL_LIMIT, SMALL_LIMIT))
	out = {"expect_pass": True, "expect_fail": True}
	for outcome, note, result in (("pass", notes[0], NO_FINDING), ("fail", notes[1], FINDING)):
		files = {"archmonitor.yaml": config(case["config"], extra=case.get("extra", ""))}
		if lang == "go":
			files["go.mod"] = GO_MOD
			note += GO_NOTES.get((rule, outcome), "")
		files.update(case[outcome](lang))
		out[outcome] = example(lang, files, note, result)
	return {key: out[key] for key in ("pass", "fail", "expect_pass", "expect_fail")}
