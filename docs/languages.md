# Languages

archMonitor analyzes source. Each language frontend owns parsing and resolution for that language. Core merges the resolved facts and runs the same rules everywhere.

`archmonitor languages` lists the frontends compiled into the binary.

## Package identity

| Language | Package unit |
| --- | --- |
| Java | Named package from `package` declarations |
| TypeScript / JavaScript | Directory |
| Python | Directory / module |
| C / C++ | Directory. C++ namespaces are optional. |
| Rust | Module, with crate roots from `Cargo.toml` |

## Capability matrix

| Capability | Java | TypeScript | JavaScript | Python | C | C++ | Rust |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Packages | declarations | directories | directories | directories | directories | directories | modules |
| Contracts | interfaces, abstract classes | interfaces, abstract classes | not applicable | `ABC` / `Protocol` | not applicable | abstract classes | traits |
| Implementations | `implements` / `extends` | `implements` | not applicable | class bases | not applicable | `base_class_clause` | `impl Trait for Type` |
| Injection | constructors, `@Inject` / `@Autowired` fields | constructor params | constructor params | `__init__` params | not applicable | constructors | `new` / `from_*` params |
| Nested types | member, inner, local, anonymous | class/interface in class, namespace, or function | same as TypeScript | class in class or function | nested struct/union | nested class/struct/union | type in type, function, or impl |
| Functions | methods, constructors | functions, methods | functions, methods | functions | functions | functions, methods | functions, closures |
| Dependencies | `import` | ES imports, `tsconfig` paths | ES and CJS imports | `import` / `from` | `#include` | `#include` | `use` / `mod` |
| File extensions | `.java` | `.ts`, `.tsx` | `.js`, `.jsx`, `.mjs`, `.cjs` | `.py` | `.c`, `.h` | `.cc`, `.cpp`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.h` | `.rs` |

Plain JavaScript and C skip `min_interface_implementations` with an explicit “not applicable” note.

The stub language emits packages only. File-limit rules still run on stub files. Function-limit rules skip stub.

`.h` is claimed by both the C and C++ frontends. Prefer `.hpp` for C++ headers so discovery can assign the C++ frontend.

## Resolution notes

- TypeScript path aliases such as `$lib` need `tsconfig` `paths`. Framework imports such as `$app/*` stay external.
- C/C++ includes resolve relative paths first. If `compile_commands.json` exists, its include paths are used. Otherwise project headers are matched by suffix.
- Rust `crate::`, `super::`, and `self::` paths resolve inside the current crate. Workspace members come from `Cargo.toml`.
- External libraries stay external and do not become project edges.
- A file with tree-sitter `ERROR` nodes still yields recovered facts. The run records a parse diagnostic for that file.

## Source-level limits

archMonitor runs on source so a check can happen before or without a full compile. These constructs are only partly visible:

### Reflection

Java, Kotlin-style reflective lookups, and similar runtime wiring are unresolved. A class loaded by name, a service locator, or `Class.forName` does not become a graph edge.

### Dynamic `import()`

TypeScript and JavaScript `import()` expressions are dynamic. The frontend records a static import when the specifier is a literal it can resolve. A computed specifier stays unresolved.

### Python `importlib`

`importlib.import_module`, `__import__`, and other runtime imports are unresolved unless the module name is a literal the frontend can resolve to a project unit.

### C/C++ macros

`#include` directives are read from source. Macros that assemble include paths, generate declarations, or hide bases and constructors are expanded only as far as the source text shows. Generated names from macros stay outside the graph.

### Other source-level gaps

- Java annotation processors and Lombok constructors are invisible to source parsing.
- Python `ABC` / `Protocol` detection is structural and can miss dynamic bases.
- Bytecode-only couplings are outside this source model.

When a target cannot be resolved, archMonitor records an unresolved dependency with file and line. It does not guess an edge.
