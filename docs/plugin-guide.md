# Plugin guide

A new language feeds the same graph and the same rules. Add a frontend. Leave the rule engine unchanged.

Rust is a built-in analyzed language in `crates/lang-rust`. C# is a built-in analyzed language in `crates/lang-csharp`. The stub language in [`crates/lang-stub`](../crates/lang-stub) is the executable example for this guide.

## Contract

A frontend implements this trait. For an external plugin, the CLI implements it on top of the JSON protocol:

```rust
trait LanguageFrontend: Send + Sync {
    fn id(&self) -> LanguageId;
    fn file_extensions(&self) -> &[&str];
    fn extract(&self, cx: &ExtractContext, files: &[SourceFile]) -> Result<LanguageFacts, FrontendError>;
    fn file_metrics(&self, file: &SourceFile) -> FileMetrics;
    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>>;
    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>>;
    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts>;
}
```

- `ExtractContext` contains roots, the discovered file index, and language-neutral path helpers. It does not contain rule config.
- `LanguageFacts` contains resolved packages, types, nesting parents, edges, implementations, injections, and function metrics, with file/line locations.
- `file_metrics` reports physical lines and comment-aware lines for `max_lines_per_file`. The default implementation counts every physical line. Built-in frontends omit comment-only lines from `code_line_count`.
- `comments` returns the comments of a file. The core looks in them for [`archmonitor:ignore`](configuration.md#suppress-one-finding). The default implementation returns `None`, which says that the frontend cannot tell comments from strings. The core then looks for common comment markers in the text.
- `tokens` returns the code of a file without comments and imports, for `no_duplicate_code`. The default implementation returns `None`, and `no_duplicate_code` then skips the files with a note.
- `usage` returns the functions of a language, and every name that may stand for one, for `no_unused_code`. It gets the files of all languages, because code in one language can use a function of another. The default implementation returns `None`. The rule then checks no function of the language, with a note, and takes each word in its files for a use.
- Unresolved imports stay in `unresolved`. External libraries stay marked external. Frontends do not guess edges.

`LanguageFrontend` is defined in `crates/archmonitor-plugin-api`.

## Map language concepts

Every frontend maps its syntax onto the same architecture units:

| Architecture unit | What to emit |
| --- | --- |
| Package | Named unit with language, path, parent, and files |
| Type | Class, interface, trait, struct, enum, or abstract type in one package and file |
| Implementation | Concrete type that implements or extends a contract |
| Injection | Collaborators of a constructor or initializer, or of an injected field or method. Leave out plain values such as strings, and types that carry data, such as records. |
| Function | Function or method with line count, nesting depth, and cyclomatic complexity |
| Dependency | Resolved edge from one package or file to another project unit |

`to_file` of an edge names the file that an import leads to. When the files of a package use each other without an import, as in Java or Go, also set `whole_packages: true` in the facts. A path of [`indirect: true`](rules.md#forbidden_dependencies) then goes on from the whole package.

Package identity follows the language:

- Java: `package` declarations
- C#: `namespace` declarations, including file-scoped namespaces
- Go: directories
- Kotlin: `package` headers
- TypeScript, JavaScript, Python, C, C++: directories
- Rust: modules, with crate roots from `Cargo.toml`
- Stub: directories

Core classifies public vs internal units from config. Frontends emit paths and module names only.

## Ship the frontend

Choose one delivery path:

1. An in-tree Rust crate that implements `LanguageFrontend`, registered by the CLI.
2. An external executable named `archmonitor-plugin-<lang>` that speaks the JSON protocol.

External plugins read a `PluginRequest` on stdin and write a `PluginResponse` on stdout:

```json
{
  "protocol_version": 1,
  "context": {
    "project_root": "/repo",
    "roots": ["src"],
    "files": []
  },
  "files": [
    {
      "path": "/repo/src/core/alpha.stub",
      "relative_path": "src/core/alpha.stub",
      "language": "stub",
      "contents": "stub package core\n"
    }
  ]
}
```

```json
{
  "protocol_version": 1,
  "file_extensions": ["stub"],
  "facts": {
    "language": "stub",
    "packages": [
      {
        "id": "stub:src/core",
        "name": "src/core",
        "language": "stub",
        "path": "src/core",
        "parent": null,
        "files": ["src/core/alpha.stub"]
      }
    ],
    "types": [],
    "edges": [],
    "implementations": [],
    "injections": [],
    "unresolved": [],
    "diagnostics": []
  }
}
```

`file_extensions` defaults to the language id. Every field of `facts` in this example is required. Without one of them, the plugin counts as broken. Six more fields may be left out:

- `functions`: function and method metrics. Their `scope`, the names of the types and functions around one, tells functions of the same name apart in a baseline.
- `whole_packages`: whether the files of a package use each other without an import, as in Java and Go.
- `import_paths`: for each package id, the path that code imports the package by, where a language has rules about it. Of the built-in languages, only Go does.
- `supertypes`: supertypes that a related language may declare. Of the built-in languages, only Java and Kotlin report them, in a project that holds both.
- `test_files`: files that only a test build compiles, where another file says so, as `#[cfg(test)] mod tests;` does in Rust. `no_duplicate_code` skips them. It has no effect on files of other languages.
- `tests`: the functions of test code, each with what skips it, the conditions under which it stops early, its assertions, and the names of the functions that it calls. Leave the field out if the plugin does not look for tests, because an empty list says that there are none. Nothing reads them unless `with_tests` in the context of the request is true.

The protocol has no request for `file_metrics`, `comments`, `tokens`, or `usage`, so an external plugin gets their defaults:

- `max_lines_per_file` counts every physical line of its files, and `skip_comments` has no effect on them.
- `archmonitor:ignore` counts wherever `//`, `/*`, `*`, `#`, or `<!--` stands right before it, also inside a string.
- `no_duplicate_code` skips its files.
- `no_unused_code` reports no function of its files, and takes each word in them for a use.

### Discovery and startup

`check`, `graph`, `baseline`, and `languages` look for plugins. They go through the directories on `PATH` in order, and through the files named `archmonitor-plugin-<lang>` in each directory by name. On Windows the name ends in `.exe`.

- A file with a dot in `<lang>`, such as `archmonitor-plugin-demo.sh`, is not a plugin.
- As in a shell, a file that is not executable is passed over. The first executable file for a `<lang>` is the plugin, and later files of that name are ignored.
- A plugin that is named after a built-in language, such as `archmonitor-plugin-java`, is never started.

At startup the CLI sends each plugin a request with no files, whether the project has files for it or not. All plugins get it at the same time, so the CLI waits as long as the slowest one takes. The answer sets the language id and `file_extensions`. A plugin that fails this request, or that reports the id of another language, is skipped with a warning, and `archmonitor languages` lists it as broken.

A plugin has 10 seconds to answer the start-up request, and 300 seconds to answer a request with files. The CLI stops a plugin that takes longer. At startup, that plugin counts as broken. With files, the run ends with exit code `2`. Set `ARCHMONITOR_PLUGIN_TIMEOUT` to a whole number of seconds to change both limits. `0` turns them off, and an empty value is the same as none. Any other value is an error.

The CLI stops only the process that it started. A wrapper script should `exec` the real plugin, so that no second process stays behind.

The teaching binary is [`fixtures/stub/archmonitor-plugin-stub`](../fixtures/stub/archmonitor-plugin-stub). It shows the protocol only. The CLI never starts it, because `stub` is built in. To try it, copy it to another name and change the language id that it reports.

## Stub language

[`crates/lang-stub`](../crates/lang-stub) implements `LanguageFrontend` for id `stub` and extension `.stub`.

Current stub behavior:

- Each directory that contains `.stub` files becomes a package, and parent directories are linked so package depth can be measured.
- Types, edges, implementations, injections, and functions stay empty.
- `max_package_width`, `max_package_depth`, and `max_lines_per_file` run on stub projects.

Sample projects:

- [`fixtures/stub/pass`](../fixtures/stub/pass)
- [`fixtures/stub/fail`](../fixtures/stub/fail)

The stub exists so the contract is executable. Production Rust analysis lives in `crates/lang-rust`.

## Add a language

1. Implement `LanguageFrontend` and return resolved `LanguageFacts`.
2. Map language concepts onto package, interface, implementation, injection, and dependency.
3. Ship either an in-tree Rust crate or an external `archmonitor-plugin-<lang>` binary.
4. Add pass/fail fixtures and a capability matrix entry in [languages.md](languages.md).

Keep parser libraries and language resolution inside the frontend. Core continues to merge facts, resolve policy, and run rules.

## Checklist

- File extensions are unique enough for discovery to assign one frontend.
- Package ids are stable: `{language}:{name}`.
- Type ids are stable: `{language}:{file}:{qualified_name}:{line}`.
- Nested types set `parent_type`, `is_nested`, and the related flags.
- Contracts set `is_contract`. Instantiable implementations set `is_concrete`. Leave `is_contract` off for an interface that no type is meant to implement, such as a Java annotation.
- An implementation may name an implementor without a type fact, such as a library type. It counts as concrete.
- An edge sets `type_only` when its import is gone at run time, such as `import type` in TypeScript. It sets `in_test` when only a test build compiles the import, although the file also holds production code. Leave both out if they do not apply. Core knows test files by their paths.
- Partial parses emit recovered facts plus a `ParseDiagnostic`.
- The frontend does not read YAML, CLI flags, or rule thresholds.
