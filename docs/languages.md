# Languages

archMonitor analyzes source. Each language frontend owns parsing and resolution for that language. Core merges the resolved facts and runs the same rules everywhere.

`archmonitor languages` lists the frontends compiled into the binary.

## Package identity

| Language | Package unit |
| --- | --- |
| Java | Named package from `package` declarations |
| C# | Named namespace from `namespace` declarations, including file-scoped namespaces |
| TypeScript / JavaScript | Directory |
| Python | Directory / module |
| C / C++ | Directory. C++ namespaces are optional. |
| Rust | Module, with crate roots from `Cargo.toml` |
| Go | Directory, with import paths from `go.mod` |
| Kotlin | Named package from `package` headers |

Two related languages in one directory share its package: TypeScript with JavaScript, and C with C++. Java and Kotlin share a package of the same name. The dependency rules (`no_package_cycles`, `max_package_fan_out`, `package_dependency_direction`, and `no_internal_imports`) treat them as one. Size limits still count the files of each language on their own.

## Capability matrix

| Capability | Java | C# | TypeScript | JavaScript | Python | C | C++ | Rust | Go | Kotlin |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Packages | declarations | namespaces | directories | directories | directories | directories | directories | modules | directories | headers |
| Contracts | interfaces, abstract classes | interfaces, abstract classes and records | interfaces with methods, abstract classes | not applicable | `ABC` / `Protocol` | not applicable | abstract classes | traits | interfaces with methods | interfaces, abstract and sealed classes |
| Implementations | `implements` / `extends` | `base_list` | `implements` / `extends`, typed object literals | not applicable | class bases, `register`, matching `Protocol` methods | not applicable | `base_class_clause` | `impl Trait for Type` | matching method sets | supertypes |
| Injection | constructors, `@Inject` / `@Autowired` / `@Resource` fields and methods, Lombok constructors | constructors, primary constructors, `[Inject]` fields, properties, and methods | constructor params, `@Inject()` properties, `inject()` fields | constructor params | `__init__` params, `@dataclass` fields | not applicable | constructors | `new` / `from_*` params | `New…` params | constructors, `@Inject` / `@Autowired` / `@Resource` properties and functions |
| Nested types | member, inner, local, anonymous | nested class, interface, struct, record, enum | class/interface in class, namespace, or function | same as TypeScript | class in class or function | nested struct/union | nested class/struct/union | type in type, function, or impl | type in function | nested, inner, local, anonymous |
| Functions | methods, constructors | methods, constructors, local functions, lambdas | functions, methods | functions, methods | functions | functions | functions, methods | functions, closures | functions, methods, function literals | functions |
| Dependencies | `import`, qualified names | `using`, `using static`, alias `using`, `global using`, qualified names | ES imports, `tsconfig` paths | ES and CJS imports | `import` / `from` | `#include` | `#include` | `use` / `mod`, inline paths | `import` through `go.mod` | `import`, qualified names |
| File extensions | `.java` | `.cs` | `.ts`, `.tsx`, `.mts`, `.cts`, `.vue`, `.svelte` | `.js`, `.jsx`, `.mjs`, `.cjs` | `.py` | `.c`, `.h` | `.cc`, `.cpp`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.h` | `.rs` | `.go` | `.kt` |

Plain JavaScript and C have no contracts, so `min_interface_implementations` never reports anything for them.

The stub language emits directory packages, including parent directories, so package width and depth still apply. File-limit rules still run on stub files. Function-limit rules skip stub.

`.h` is claimed by both the C and C++ frontends. Prefer `.hpp` for C++ headers so discovery can assign the C++ frontend.

## Resolution notes

- TypeScript path aliases such as `$lib` need `tsconfig` `paths`. Framework imports such as `$app/*` stay external.
- A dot in an import does not mean that the extension is present: `./user.service` finds `user.service.ts`. An import of a compiled name such as `./app.js` finds `app.ts`. TypeScript and JavaScript files may depend on each other.
- A qualified name in code counts as a dependency without an import: `app.store.Table` in Java, `Shop.Store.Table` or `Store.Table` in C#, and `crate::store::open()` in Rust. A dotted name that is not a project type is ignored.
- C/C++ includes resolve relative paths first. If `compile_commands.json` exists, its include paths are used. Otherwise project headers are matched by suffix.
- Rust `crate::`, `super::`, and `self::` paths resolve inside the current crate. Workspace members come from `Cargo.toml`. Code under `#[cfg(test)]` or `#[test]` is test code, and so are the files below a gated `mod`. Attributes in macro input are not read.
- TypeScript `import type` and `import { type X }` and Python imports under `if TYPE_CHECKING:` are marked as type imports. `no_package_cycles` can skip them. A TypeScript import without `type` is not marked, even when it only names types. With `verbatimModuleSyntax`, `import { type X }` still loads the module, so use `import type` there.
- C# packages follow declared namespaces. A file may declare more than one namespace. Compilation-unit `using` directives apply to every namespace that owns types in that file. `global using` emits an edge from the declaring file’s package, and name lookup for implementations sees global usings on every C# file. Partial types merge by qualified name. Nested C# types count as static nested unless they appear inside a function.
- Unresolved C# usings whose names start with `System`, `Microsoft`, or `Windows` stay external. Other unresolved usings stay unresolved. The frontend does not guess edges.
- Vue and Svelte components are read as TypeScript, from their `<script>` blocks only.
- Go import paths resolve through every `go.mod` in the project. A type implements an interface when it has all its methods by name, number of parameters, and number of results. `package store_test` is a package of its own.
- Kotlin and Java files of one project import each other, and a class of one language can implement an interface of the other.
- External libraries stay external and do not become project edges.
- A file with tree-sitter `ERROR` nodes still yields recovered facts. The run records a parse diagnostic for that file.

## Source-level limits

archMonitor runs on source so a check can happen before or without a full compile. These constructs are only partly visible:

### Reflection

Java, C#, and Kotlin reflective lookups, and similar runtime wiring are unresolved. A class loaded by name, a service locator, `Class.forName`, or C# `Type.GetType` does not become a graph edge.

### Dynamic `import()`

TypeScript and JavaScript `import()` expressions are dynamic. The frontend records a static import when the specifier is a literal it can resolve. A computed specifier stays unresolved.

### Python `importlib`

`importlib.import_module`, `__import__`, and other runtime imports do not become graph edges, even when the module name is a literal.

### C/C++ macros

`#include` directives are read from source. Macros that assemble include paths, generate declarations, or hide bases and constructors are expanded only as far as the source text shows. Generated names from macros stay outside the graph.

### Other source-level gaps

- Java annotation processors are invisible to source parsing. Of the code that Lombok generates, only the constructors of `@RequiredArgsConstructor` and `@AllArgsConstructor` are known.
- C# analysis is source-level. Roslyn, MSBuild, `#if` evaluation, source generators, implicit SDK usings, `.csproj` project references, Razor, `.csx`, F#, and VB are outside this slice. Only the first branch of an `#if` is read, so types and dependencies in `#elif` and `#else` are not checked.
- A C# type used by its simple name from a parent namespace, without a `using`, does not become an edge.
- Delegates and top-level statements as a synthetic type are outside this slice.
- Python `ABC` / `Protocol` detection can miss dynamic bases.
- A Java `interface` without `@FunctionalInterface` needs a class, even when lambdas implement it.
- Go build tags are not evaluated, so files for every platform contribute facts.
- Kotlin `.kts` scripts are not read.
- Bytecode-only couplings are outside this source model.

When a target cannot be resolved, archMonitor records an unresolved dependency with file and line. It does not guess an edge.
