"""Files for the examples of no_unused_code.

Orders and Refunds both have a function with the name `total`. In the failing tree, the
program calls only the one of Orders.
"""

from __future__ import annotations

PASS_NOTE = "The program calls both functions."
FAIL_NOTE = "The program calls the orders method. The refunds method has the same name but no callers."
FAIL_NOTES = {"c": "The program calls `orders_total`. Nothing calls `refunds_total`."}

JAVA_MAIN = "package shop;\n\nclass Main {{\n    public static void main(String[] args) {{\n        System.out.println({calls});\n    }}\n}}\n"
CSHARP_MAIN = "namespace shop;\n\nstatic class Program {{\n    static void Main() {{\n        System.Console.WriteLine({calls});\n    }}\n}}\n"
GO_MAIN = 'package main\n\nimport "fmt"\n\n{types}func main() {{\n\tfmt.Println({calls})\n}}\n'
PYTHON_CLASS = "class {name}:\n    def total(self):\n        return {value}\n"
ECMA_CLASS = "export class {name} {{\n    total(){number} {{\n        return {value};\n    }}\n}}\n"
RUST_TYPE = "pub struct {name};\n\nimpl {name} {{\n    pub fn total(&self) -> i32 {{\n        {value}\n    }}\n}}\n"
CPP_CLASS = "#pragma once\n\nclass {name} {{\npublic:\n    int total() const {{ return {value}; }}\n}};\n"

NAMES = (("Orders", 1), ("Refunds", 2))


def files(lang: str, failing: bool) -> dict[str, str]:
	"""The source files. The functions that the failing tree does not call are in Refunds."""
	called = NAMES[:1] if failing else NAMES

	def calls(form: str) -> str:
		return " + ".join(form.format(name=name, lower=name.lower()) for name, _ in called)

	def each(path: str, text: str, **more: str) -> dict[str, str]:
		return {
			path.format(name=name, lower=name.lower()): text.format(name=name, value=value, **more)
			for name, value in NAMES
		}

	if lang == "java":
		found = each("src/shop/{name}.java", "package shop;\n\nclass {name} {{\n    int total() {{\n        return {value};\n    }}\n}}\n")
		return {**found, "src/shop/Main.java": JAVA_MAIN.format(calls=calls("new {name}().total()"))}
	if lang == "csharp":
		found = each("src/shop/{name}.cs", "namespace shop;\n\nclass {name} {{\n    public int Total() {{\n        return {value};\n    }}\n}}\n")
		return {**found, "src/shop/Program.cs": CSHARP_MAIN.format(calls=calls("new {name}().Total()"))}
	if lang in {"typescript", "javascript"}:
		ext, number = ("ts", ": number") if lang == "typescript" else ("js", "")
		# Node.js wants the ending, and the TypeScript compiler does not.
		ending = ".js" if lang == "javascript" else ""
		imports = "".join(f'import {{ {name} }} from "./{name.lower()}{ending}";\n' for name, _ in called)
		found = each("src/shop/{lower}." + ext, ECMA_CLASS, number=number)
		return {**found, f"src/shop/main.{ext}": f"{imports}\nconsole.log({calls('new {name}().total()')});\n"}
	if lang == "python":
		imports = "".join(f"from shop.{name.lower()} import {name}\n" for name, _ in called)
		found = each("src/shop/{lower}.py", PYTHON_CLASS)
		return {**found, "src/shop/main.py": f"{imports}\nprint({calls('{name}().total()')})\n"}
	if lang == "c":
		# C has no methods, so the names differ.
		found = {f"src/shop/{name.lower()}.c": f'#include "shop.h"\n\nint {name.lower()}_total(void) {{\n    return {value};\n}}\n' for name, value in NAMES}
		header = "".join(f"int {name.lower()}_total(void);\n" for name, _ in NAMES)
		main = f'#include "shop.h"\n\nint main(void) {{\n    return {calls("{lower}_total()")};\n}}\n'
		return {**found, "src/shop/shop.h": header, "src/shop/main.c": main}
	if lang == "cpp":
		includes = "".join(f'#include "{name.lower()}.hpp"\n' for name, _ in called)
		found = each("src/shop/{lower}.hpp", CPP_CLASS)
		return {**found, "src/shop/main.cpp": f"{includes}\nint main() {{\n    return {calls('{name}().total()')};\n}}\n"}
	if lang == "rust":
		modules = "".join(f"mod {name.lower()};\n" for name, _ in NAMES)
		main = f'{modules}\nfn main() {{\n    println!("{{}}", {calls("{lower}::{name}.total()")});\n}}\n'
		return {**each("src/{lower}.rs", RUST_TYPE), "src/main.rs": main}
	if lang == "go":
		types = "".join(f"type {name.lower()} struct{{}}\n\nfunc ({name[0].lower()} {name.lower()}) total() int {{ return {value} }}\n\n" for name, value in NAMES)
		return {"src/shop/main.go": GO_MAIN.format(types=types, calls=calls("{lower}{{}}.total()"))}
	if lang == "kotlin":
		found = each("src/shop/{name}.kt", "package shop\n\nclass {name} {{\n    fun total() = {value}\n}}\n")
		return {**found, "src/shop/Main.kt": f"package shop\n\nfun main() {{\n    println({calls('{name}().total()')})\n}}\n"}
	return {"src/api/one.stub": "one\n"}
