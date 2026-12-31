# Languages

archMonitor analyzes source. Each language frontend owns parsing and resolution for that language. Core merges the resolved facts and runs the same rules everywhere.

`archmonitor languages` lists the frontends compiled into the binary, and the [external plugins](plugin-guide.md#discovery-and-startup) that it finds on `PATH`.

## Package identity

| Language | Package unit |
| --- | --- |
| Java | Named package from `package` declarations |
| C# | Named namespace from `namespace` declarations, including file-scoped namespaces |
| TypeScript / JavaScript | Directory |
| Python | Directory |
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
| Implementations | `implements` / `extends` | base list after `:` | `implements` / `extends`, typed object literals | not applicable | class bases, `register`, matching `Protocol` methods | not applicable | base list after `:` | `impl Trait for Type`, `#[derive(Trait)]` | matching method sets | supertypes |
| Injection | constructors, `@Inject` / `@Autowired` / `@Resource` fields and methods, Lombok constructors | constructors, primary constructors, `[Inject]` fields, properties, and methods | constructor params, `@Inject()` properties, `inject()` fields | constructor params | `__init__` params, `@dataclass` fields | not applicable | constructors | `new` / `from_*` params | `New…` params | constructors, `@Inject` / `@Autowired` / `@Resource` properties and functions |
| Nested types | member, inner, local, anonymous | nested class, interface, struct, record, enum | class/interface/enum in class, namespace, or function | class in class or function | class in class or function | nested struct/union/enum | nested class/struct/union/enum | type in type, function, or impl | type in function | nested, inner, local, anonymous |
| Functions | methods, constructors, lambdas | methods, constructors, local functions, lambdas, accessors, operators, finalizers | functions, methods, arrow functions | functions, methods, arrow functions | functions, lambdas | functions | functions, methods, lambdas | functions, closures | functions, methods, function literals | functions, constructors, `init` blocks, property accessors |
| Dependencies | `import`, qualified names | `using`, `using static`, alias `using`, `global using`, qualified names | ES imports, `tsconfig` paths | ES and CJS imports | `import` / `from` | `#include` | `#include` | `use` / `mod`, inline paths | `import` through `go.mod` | `import`, qualified names |
| File extensions | `.java` | `.cs` | `.ts`, `.tsx`, `.mts`, `.cts`, `.vue`, `.svelte` | `.js`, `.jsx`, `.mjs`, `.cjs` | `.py` | `.c`, `.h` | `.cc`, `.cpp`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.h` | `.rs` | `.go` | `.kt` |

Plain JavaScript and C have no contracts, so `min_interface_implementations` never reports anything for them.

The stub language emits directory packages, including parent directories, so package width and depth still apply. Only `max_package_width`, `max_package_depth`, and `max_lines_per_file` can report anything for stub. The other rules need facts that stub does not have.

`.h` is claimed by both the C and C++ frontends. Prefer `.hpp` for C++ headers so discovery can assign the C++ frontend.

## Resolution notes

- TypeScript path aliases such as `$lib` need `tsconfig` `paths`. A config inherits the aliases of the one that it `extends`. Their targets start at `baseUrl`, or else at the config that declares them. When a config names others in `references`, as the root `tsconfig.json` of a Vite project does, their aliases are used too. `include` and `files` are not read. Where two configs declare the same alias, the one nearest to the importing file comes first. Framework imports such as `$app/*` stay external.
- A dot in an import does not mean that the extension is present: `./user.service` finds `user.service.ts`. An import of a compiled name such as `./app.js` finds `app.ts`. TypeScript and JavaScript files may depend on each other.
- A qualified name in code counts as a dependency without an import: `app.store.Table` in Java, `Shop.Store.Table` or `Store.Table` in C#, and `crate::store::open()` in Rust. A dotted name that is not a project type is ignored.
- A Python relative import climbs one directory for each dot after the first, up to the project root: `from .. import shared` in `pkg/a.py` finds `shared.py` or `shared/__init__.py` there. An import that climbs higher stays unresolved.
- C/C++ includes resolve relative paths first. If `compile_commands.json` exists, its include paths are used. Otherwise project headers are matched by suffix. An include in angle brackets of a header of the C or C++ standard library or of POSIX, such as `<string.h>`, is the system header and is not matched by suffix. A project file of that name is found by `#include "string.h"` beside it, or through an include path of `compile_commands.json`.
- Rust `crate::`, `super::`, and `self::` paths resolve inside the current crate. A binary is a crate of its own, also beside a library: `src/main.rs` of the package `foo` is `foo::bin::foo` when there is a `src/lib.rs`, and `src/bin/tool.rs` or `src/bin/tool/main.rs` is `tool`. Workspace members are found as Cargo finds them: the directories that `members` names, also with globs such as `crates/*`, `shop-*`, or `plugins/*/core`, and the path dependencies inside the workspace, but nothing below a directory in `exclude`. A crate without a checked file, such as one outside the `roots`, is an external library. Code under `#[cfg(test)]` or `#[test]` is test code, and so are the files below a gated `mod`. Attributes in macro input are not read.
- TypeScript `import type`, `import { type X }`, type queries such as `type Price = import('./config').Fee` and Python imports under `if TYPE_CHECKING:` are marked as type imports. `no_package_cycles` can skip them. A regular TypeScript import statement without `type` is not marked, even when it only names types. With `verbatimModuleSyntax`, `import { type X }` still loads the module, so use `import type` there.
- C# packages follow declared namespaces. A file may declare more than one namespace. Compilation-unit `using` directives apply to every namespace that owns types in that file. `global using` emits an edge from the declaring file’s package, and name lookup for implementations sees global usings on every C# file. A base type is looked up as C# does it: in the namespace of the code, then in each namespace around it, innermost first. So `class OrderRepository : IRepository` in `Shop.Orders` implements `Shop.IRepository` without a `using`, and `Api.IPort` in `Shop.Web` names `Shop.Api.IPort`. A `using` inside a namespace may start at an enclosing one in the same way: `using Api;` in `Shop.Web` is an edge to `Shop.Api`. Partial types merge by qualified name. Nested C# types count as static nested unless they appear inside a function.
- Unresolved C# usings whose names start with `System`, `Microsoft`, or `Windows` stay external. Other unresolved usings stay unresolved. The frontend does not guess edges.
- Vue and Svelte components are read as TypeScript, from their `<script>` blocks only.
- Go import paths resolve through every `go.mod` in the project. A type implements an interface when it has all its methods by name, number of parameters, and number of results. Library code is not read, so the methods that a struct gets from an embedded library type are not known. When no type is known to implement an interface, such a struct counts as an implementation if the library type could have the methods that it lacks: `type Buffer struct{ *bytes.Buffer }` implements an interface with `Write`. The methods of `sync.Mutex`, `sync.RWMutex`, `sync.Once`, and `sync.WaitGroup` are known, so a struct with a mutex gets `Lock` and `Unlock` and nothing else. `package store_test` is a package of its own.
- Kotlin and Java files of one project import each other, and a class of one language can implement an interface of the other. An import is an edge when it names a package of the other language or a class in it. An import of a package that no file declares, such as the generated `com.shop.databinding`, stays unresolved and is not an edge to `com.shop`.
- Two source trees of a Java project, such as two modules or build flavors, may declare the same type. An import of it is an edge to its package. A class that extends or implements it does so for every copy, because the source does not show which one a build uses. A copy in the directory of the class is the one that it means.
- External libraries stay external and do not become project edges.
- A file with tree-sitter `ERROR` nodes still yields recovered facts. The run records a parse diagnostic for that file.

## Source-level limits

These limits still apply with a SCIP index. A link can identify a particular file, interface or overload. Even a fully indexed project can lack a link for a name. archMonitor then uses the source. The index cannot tell which class a program will load from a name supplied at runtime.

### Reflection

Reflective lookups in Java, C#, and Kotlin, and similar runtime wiring, are not resolved. A class loaded by name, a service locator, `Class.forName`, or C# `Type.GetType` does not become a graph edge.

`no_unused_code` takes a string that holds only a name for a use of each function with that name. It does not see a name that the code puts together, or one in a file that is no source file, such as an HTML template or a config file. In C and C++, it does see [what macros do with names](#cc-macros).

### Dynamic `import()`

TypeScript and JavaScript `import()` expressions are dynamic. An `import()` with a quoted string counts as an import, also with a comment before the string, as in `import(/* webpackChunkName: "about" */ './About')`. A template string without substitutions also counts. Computed paths and templates with substitutions are ignored.

### Python `importlib`

archMonitor follows `importlib.import_module('cart.pay')` and `__import__('cart.pay')` when the call has one absolute module name as a string literal and only one checked module matches. This works from source. A computed name, a relative name or a local replacement for the importer is skipped.

### C/C++ macros

A SCIP index can identify the project header named by a literal `#include`. Macros are not expanded, so include paths, declarations, bases, and constructors that a macro produces are not seen.

A macro between `class`, `struct`, or `union` and the name of a type, such as the export macro in `class MYLIB_EXPORT Sink : public Base {`, is skipped, so the type, its bases, and its members are read. An empty type with such a macro, `struct MYLIB_EXPORT Tag {};`, reads like a variable and is not seen.

In C++, macros that stand in place of a declaration or a statement are read by their form:

- A macro in capitals before a declaration or alone on its line, such as `Q_OBJECT`, `Q_PROPERTY(…)`, or `MYLIB_EXPORT int add(int a);`, is skipped, and so is one between the type and the name, as in `void WINAPI Shop::run()`. `signals:` and `public slots:` are access specifiers, and `emit` is skipped.
- A macro with a body at file, namespace, or class level is a function, such as `TEST_CASE("adds a price") { … }` of Catch2 and doctest or `TEST(Cart, Adds) { … }` of GoogleTest. Its name holds the arguments up to the first string, as in `TEST_CASE(adds a price)`.
- A macro with a body inside a function, such as `SECTION("empty") { … }`, is a plain block of that function.
- `foreach (…)`, `Q_FOREACH (…)`, and `forever` are loops.

For `no_unused_code`, these count as a use in C and C++, although no code spells out the call:

- a name that a macro can put together with `##`, such as `visit_add` from `visit_##name`
- a name that a macro calls on an object, as in `LOG(flush)` with `#define LOG(call) logger->call()`
- a name in an included file that is no source file, such as a `.inc` table

An `#if`, `#else`, or `#endif` line between the elements of an initializer, as in a table whose rows depend on a macro, is skipped, so the table is read with the rows of every branch.

### Other source-level gaps

- Java annotation processors are invisible to source parsing. Of the code that Lombok generates, only the constructors of `@RequiredArgsConstructor` and `@AllArgsConstructor` are known.
- C# analysis is source-level. Roslyn, MSBuild, `#if` evaluation, source generators, implicit SDK usings, `.csproj` project references, Razor, `.csx`, F#, and VB are not supported. Only the first branch of an `#if` is read, so types and dependencies in `#elif` and `#else` are not checked.
- A C# type used by its simple name from a parent namespace, without a `using`, does not become an edge. As a base type it still counts as an implementation.
- C# delegates and top-level statements as a synthetic type are not supported.
- Python `ABC` / `Protocol` detection can miss dynamic bases.
- A Java `interface` without `@FunctionalInterface` needs a class, even when lambdas implement it.
- Go build tags are not evaluated, so files for every platform contribute facts.
- A Go struct that embeds a library type may have any exported method. It counts as an implementation of each interface that no other type implements, unless the struct has a method of that name already. So one such struct can keep `min_interface_implementations` from reporting an interface that nothing implements.
- A Go interface that embeds a library interface, such as `io.Closer`, is checked for its own methods only. A type without `Close` counts as an implementation.
- Kotlin `.kts` scripts are not read.
- Bytecode-only couplings are outside this source model.

When an import cannot be resolved, archMonitor records an unresolved dependency with file and line, which `check --verbose` lists. It does not guess an edge.
