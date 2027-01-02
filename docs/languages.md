# Languages

Run `archmonitor languages` to list built-in languages, file extensions, and [external plugins](plugin-guide.md#discovery-and-startup) on `PATH`.

Each frontend parses source and resolves names. archMonitor combines the results into one graph and applies the same rules across languages.

## Package identity

| Language | File extensions | What counts as a package |
| --- | --- | --- |
| Java | `.java` | A `package` declaration |
| C# | `.cs` | A `namespace` declaration, including a file-scoped namespace |
| TypeScript | `.ts`, `.tsx`, `.mts`, `.cts`, `.vue`, `.svelte` | A directory |
| JavaScript | `.js`, `.jsx`, `.mjs`, `.cjs` | A directory |
| Python | `.py` | A directory |
| C | `.c`, `.h` | A directory |
| C++ | `.cc`, `.cpp`, `.cxx`, `.cppm`, `.ixx`, `.hpp`, `.hh`, `.hxx`, `.h` | A directory. Namespaces are optional. |
| Rust | `.rs` | A module, with crate roots from `Cargo.toml` |
| Go | `.go` | A directory, with import paths from `go.mod` |
| Kotlin | `.kt` | A `package` header |
| [Stub](plugin-guide.md#stub-language) | `.stub` | One package per directory, including parents |

TypeScript and JavaScript share a package in the same directory. So do C and C++. Java and Kotlin share a package by declared name.

`no_package_cycles`, `max_package_fan_out`, `package_dependency_direction`, and `no_internal_imports` treat each pair as one package. `forbidden_dependencies` skips direct imports within that package. Size limits count each language separately.

## File assignment

Each extension selects one frontend. For `.h`, archMonitor looks for any other C++ extension in the files it discovers. If it finds one, C++ reads all `.h` files. Otherwise C reads them. Use `.hpp` for C++ headers.

## Capability matrix

| Language | Contracts | Implementations | Injection |
| --- | --- | --- | --- |
| Java | Interfaces and abstract classes | `implements` and `extends` | Constructors, including Lombok, and fields or methods with `@Inject`, `@Autowired`, or `@Resource` |
| C# | Interfaces, abstract classes, and abstract records | Base list after `:` | Constructors, including primary constructors, and `[Inject]` fields, properties, or methods |
| TypeScript | Interfaces with methods and abstract classes | `implements`, `extends`, and typed object literals | Constructor parameters, `@Inject()` properties, and `inject()` in fields |
| JavaScript | None | None | Constructor parameters |
| Python | `ABC`, `ABCMeta`, `@abstractmethod`, and `Protocol` | Class bases, `register`, and matching `Protocol` methods | `__init__` parameters and `@dataclass` fields |
| C | None | None | None |
| C++ | Abstract classes | Base list after `:` | Constructors |
| Rust | Traits | `impl Trait for Type` and `#[derive(Trait)]` | Parameters of `new` and `from_*` |
| Go | Interfaces with methods | Matching method sets | Parameters of `New…` functions |
| Kotlin | Interfaces, abstract classes, and sealed classes | Supertypes | Constructors and properties or functions with `@Inject`, `@Autowired`, or `@Resource` |

C and JavaScript have no contracts, so `min_interface_implementations` cannot report findings for them.

| Language | Dependencies | Nested types | Function metrics |
| --- | --- | --- | --- |
| Java | Imports and qualified names | Member, inner, local, and anonymous types | Methods, constructors, and lambdas |
| C# | `using`, `using static`, aliases, `global using`, and qualified names | Classes, interfaces, structs, records, and enums | Methods, constructors, local functions, lambdas, accessors, operators, and finalizers |
| TypeScript | ES imports and path aliases | Classes, interfaces, and enums in classes, namespaces, or functions | Functions, methods, and arrow functions |
| JavaScript | ES imports and CommonJS `require` | Classes in classes or functions | Functions, methods, and arrow functions |
| Python | `import` and `from` | Classes in classes or functions | Functions and lambdas |
| C | `#include` | Structs, unions, and enums | Functions |
| C++ | `#include` and named module imports | Classes, structs, unions, and enums | Functions, methods, and lambdas |
| Rust | `use`, `mod`, and inline paths | Types in types, functions, or `impl` blocks | Functions and closures |
| Go | Imports through `go.mod` | Types in functions | Functions, methods, and function literals |
| Kotlin | Imports and qualified names | Nested, inner, local, and anonymous types | Functions, secondary constructors, `init` blocks, accessors, and lambdas outside functions |

Stub reports directory packages and line counts. Its findings are limited to `max_package_width`, `max_package_depth`, and `max_lines_per_file`.

## Resolution notes

Run `archmonitor check --verbose` to see the file and line of each import archMonitor recognized but could not resolve. Skipped imports do not appear. External libraries and unresolved imports add no project edges.

If tree-sitter reports an `ERROR`, archMonitor records a parse diagnostic and keeps the facts it could recover.

### Java and Kotlin

Java and Kotlin can import packages and classes from each other. A class in either language can implement an interface in the other.

A qualified project type such as `app.store.Table` creates a dependency without an import. Other dotted names do not.

If no source declares a package such as the generated `com.shop.databinding`, the import stays unresolved. It adds no dependency on `com.shop`.

Two Java modules or build flavors may declare the same type. An import still points to its package. For `extends` or `implements`, archMonitor prefers the copy in the same directory as the class. If source alone cannot distinguish the copies, it counts every copy.

### C#

One file can declare several namespaces. A file-level `using` applies to each namespace with types in that file. A `global using` adds a dependency from the declaring package. archMonitor uses it to find implementations in every C# file.

For base types and namespace-level imports, archMonitor checks the current namespace first, then each enclosing namespace.

| Code | Namespace | Result |
| --- | --- | --- |
| `class OrderRepository : IRepository` | `Shop.Orders` | Implements `Shop.IRepository` without a `using`. The simple name adds no dependency. |
| `Api.IPort` | `Shop.Web` | Can refer to `Shop.Api.IPort`. |
| `using Api;` | `Shop.Web` | Adds a dependency on `Shop.Api` if that namespace exists. |

Qualified project types such as `Shop.Store.Table` and `Store.Table` can add dependencies without a `using`. Unresolved imports count as external under `System`, `Microsoft`, `Windows`, or a root namespace the project never declares.

Partial declarations merge by qualified name. Nested types count as static unless they appear inside a function.

### TypeScript and JavaScript

TypeScript and JavaScript can import each other. `./user.service` finds `user.service.ts`, and `./app.js` can resolve to `app.ts`. For Vue and Svelte, archMonitor reads `<script>` blocks as TypeScript. A template tag adds a dependency when a SCIP link identifies a checked component and the script does not already import it.

JSDoc `@import`, type queries such as `/** @type {import('./user').User} */`, and leading `/// <reference path="types.ts" />` directives count as type-only imports. Reference paths start at the importing file's directory.

A workspace package can declare public entries in `package.json` under `exports`. archMonitor resolves literal targets, subpaths, and wildcard patterns. It takes the first matching `node`, `import`, `require`, `types`, or `default` branch in declaration order. A `null` target blocks a subpath. Without `exports`, the existing entry-file and internal-name settings apply.

For aliases such as `$lib`, set `paths` in `tsconfig.json` or `jsconfig.json`.

- Targets start at `baseUrl` when set. Otherwise they start in the directory of the config that declares them.
- archMonitor inherits aliases through `extends` and reads configs listed in `references`, as in a Vite project. It ignores `include` and `files`.
- If two configs define the same alias, the one nearest the importing file takes precedence. Unmapped framework imports such as `$app/*` stay external.

Set `skip_type_imports: true` in [`no_package_cycles`](rules.md#no_package_cycles) to skip `import type`, `import { type X }`, `export type`, and type queries such as `type Price = import('./config').Fee`.

An import without `type` still counts, even if it only names types. With `verbatimModuleSyntax`, `import { type X }` still loads the module. Use `import type` to avoid loading it.

### Python

The first dot in a relative import means the current directory. Each extra dot moves up one directory. In `pkg/a.py`, `from .. import shared` finds `shared.py` or `shared/__init__.py` at the project root. Imports above the root stay unresolved.

With `skip_type_imports: true`, `no_package_cycles` skips imports under `if TYPE_CHECKING:`. Ordinary imports inside functions still count.

### C and C++

C++ resolves single-line `import` and `export import` declarations to a unique project module or partition, including `.cppm` and `.ixx` files. Duplicate declarations stay unresolved. Header units and module names supplied by a build are outside this search.

1. For a quoted `#include`, archMonitor first looks in the directory of the including file.
2. It looks for `compile_commands.json` in the project root, then in `build/`. If the including file has an entry, archMonitor uses its include paths. Otherwise it tries the paths from all entries.
3. Without a compilation database, archMonitor matches the include against the end of a project header path. Only a unique match counts.

Standard C, C++, and POSIX headers in angle brackets, such as `<string.h>`, never match by suffix. To use a local `string.h`, write `#include "string.h"` in the same directory or add an include path in `compile_commands.json`.

### Rust

`crate::`, `super::`, and `self::` resolve within the current crate. This works in `use` statements and inline paths such as `crate::store::open()`.

Literal `include!("body.rs")` paths resolve from the including file. The included code belongs to the including module, so existing dependency rules can now report its imports. archMonitor follows literal `mod` and `include!` items in a local macro with one empty-argument arm and a matching call. Other detected literal loads in macro definitions and computed includes remain unresolved. Procedural macros are never expanded.

Each binary is a separate crate. In a package named `foo` with `src/lib.rs`, `src/main.rs` is `foo::bin::foo`. Both `src/bin/tool.rs` and `src/bin/tool/main.rs` name a binary crate called `tool`.

Workspace members include directories in `members` and path dependencies inside the workspace. Globs such as `crates/*`, `shop-*`, and `plugins/*/core` work. Directories in `exclude` and their descendants stay out. Crates with no checked files, including those outside `roots`, count as external.

Test code includes items under `#[cfg(test)]`, `#[cfg(all(test, …))]`, or `#[test]` and files below a test-only `mod`. archMonitor skips attributes in macro input.

### Go

A two-name `//go:linkname` directive adds a dependency on the package of the remote symbol. A one-name directive only exposes a local symbol.

archMonitor resolves imports using the longest matching module path from the `go.mod` files that cover the project. `package store_test` and `package store` are separate packages even in one directory.

Methods must match by name, parameter count, and result count. Unexported methods must come from the same package. Methods from embedded project types count. A SCIP index can also distinguish project types in method signatures.

If no implementation is known, archMonitor checks whether an embedded library type could supply the missing exported methods. For example, `type Buffer struct{ *bytes.Buffer }` can satisfy an interface with `Write`. An existing method with the same name blocks this fallback.

archMonitor knows the methods of `sync.Mutex`, `sync.RWMutex`, `sync.Once`, and `sync.WaitGroup`. Embedding `sync.Mutex` supplies only `Lock`, `TryLock`, and `Unlock`.

## Source-level limits

You can check source without compiling it. archMonitor cannot detect dependencies that appear only in bytecode.

### What a SCIP index changes

A [SCIP index](configuration.md#scip-indexes) can identify the file an import names, the interface a class implements, or the overload a call uses. Even an index that covers every file can lack a link for a name.

If a link is missing or ambiguous, archMonitor uses the source. An index cannot recover an import the parser skipped. With `--require-scip-links`, the check exits with code `2` if an active rule needs a missing link for a supported local reference.

### Reflection

Runtime lookups in Java, C#, and Kotlin add no graph edges. This includes service locators, `Class.forName`, and `Type.GetType`. An index cannot predict a class name supplied at runtime.

[`no_unused_code`](rules.md#no_unused_code) treats a string containing only a function name as a use of every function with that name. It misses names assembled at runtime or stored in HTML templates or config files. C and C++ also have [special handling for macros](#cc-macros).

### Dynamic `import()`

In TypeScript and JavaScript, `import('./About')` counts even with a comment before the string, as in `import(/* webpackChunkName: "about" */ './About')`. A template string without substitutions, such as ``import(`./About`)``, also counts. archMonitor skips `import(path)` and templates with substitutions.

### Python `importlib`

`importlib.import_module('cart.pay')` and `__import__('cart.pay')` resolve from source when the call has one literal, absolute module name and exactly one checked module matches. archMonitor skips computed names, relative names, and locally redefined import functions.

### C/C++ macros

A SCIP index can identify the project header in a literal `#include`. archMonitor does not expand macros, so it misses include paths, declarations, bases, and constructors that macros generate.

archMonitor skips a macro between `class`, `struct`, or `union` and a type name. In `class MYLIB_EXPORT Sink : public Base {`, it still reads `Sink`, its base, and its members. It can mistake an empty `struct MYLIB_EXPORT Tag {};` for a variable.

Inside an initializer, archMonitor skips `#if`, `#else`, and `#endif` lines between elements. It reads rows from every branch.

| C++ syntax | How archMonitor reads it |
| --- | --- |
| Uppercase macros | Skips a macro on its own line, before a declaration, or between a type and a name. Examples include `Q_OBJECT`, `Q_PROPERTY(…)`, `MYLIB_EXPORT int add(int a);`, and `void WINAPI Shop::run()`. |
| Qt | Treats `signals:` and `public slots:` as access specifiers and skips `emit`. |
| Test bodies | Counts macros with a body at file, namespace, or class scope as functions. Examples include `TEST_CASE("adds a price") { … }` in Catch2 or doctest and `TEST(Cart, Adds) { … }` in GoogleTest. The name includes arguments through the first string, as in `TEST_CASE(adds a price)`. |
| Nested blocks | Counts `SECTION("empty") { … }` inside a function as a block of that function. |
| Loops | Counts `foreach (…)`, `Q_FOREACH (…)`, `BOOST_FOREACH (…)`, `forever`, and `Q_FOREVER` as loops. |

In C and C++, `no_unused_code` can recognize a use even when the source contains no direct call.

- A macro can join tokens with `##` to form a name, such as `visit_add` from `visit_##name`.
- A macro can call a method on an object. With `#define LOG(call) logger->call()`, `LOG(flush)` uses `flush`.
- An included file can name a function even without a source extension, as in a `.inc` table.

### Other source-level gaps

- Java annotation processors do not run. archMonitor recognizes only the constructors Lombok generates for `@RequiredArgsConstructor` and `@AllArgsConstructor`. Without `@FunctionalInterface`, a Java interface still needs a class implementation even if lambdas implement it.
- C# dependency rules read `#if`, `#elif`, and `#else` under [build configurations](configuration.md#build-configurations). Other checks still use the first arm. A simple base type name from a parent namespace can count as an implementation without adding a dependency.
- C# support excludes Roslyn, MSBuild, source generators, implicit SDK usings, `.csproj` references, Razor, `.csx`, F#, VB, delegates, and synthetic types for top-level statements.
- Python can miss `ABC` and `Protocol` contracts with dynamic bases.
- Go dependency checks combine `//go:build` or legacy `// +build` tags and platform file names. Other checks read all platforms.
- An embedded library type can make a Go struct look like an implementation when none exists. This can hide a `min_interface_implementations` finding.
- If a Go interface embeds a library interface such as `io.Closer`, archMonitor checks only the known methods. A type without `Close` can qualify.
- The Kotlin frontend skips Gradle scripts and other `.kts` files.
