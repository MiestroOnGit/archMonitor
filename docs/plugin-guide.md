# Plugin guide

A language frontend parses source and resolves names. archMonitor merges the results into one graph and runs the existing rules.

## Add a language

- For a built-in language, implement [`LanguageFrontend`](#contract) in a Rust crate. Register it in [`registry.rs`](../crates/archmonitor-cli/src/registry.rs) and update [file discovery](../crates/archmonitor-core/src/discovery/language.rs) and [`init`](../crates/archmonitor-core/src/init.rs).
- For an external plugin, put an executable named `archmonitor-plugin-<lang>` on `PATH`. The CLI calls it through the [JSON protocol](#speak-the-json-protocol).

Start with the [stub language](#stub-language). For complete frontends, see [`crates/lang-rust`](../crates/lang-rust) and [`crates/lang-csharp`](../crates/lang-csharp).

## Contract

Implement these three methods from [`crates/archmonitor-plugin-api`](../crates/archmonitor-plugin-api/src/frontend.rs). The CLI implements them for external plugins.

```rust
trait LanguageFrontend: Send + Sync {
    fn id(&self) -> LanguageId;
    fn file_extensions(&self) -> &[&str];
    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError>;
}
```

`extract` gets the files assigned to your language. `ExtractContext` provides the project root, source roots, all discovered files, path helpers, and `with_tests`. Return `LanguageFacts` with file paths and line numbers.

Resolve names in the frontend and report paths and module names. Leave config files, CLI flags, visibility, and rule thresholds to the core.

### Optional methods

Built-in frontends can override these methods. The first three take one `&SourceFile` each. External plugins use the defaults in the table.

| Method | What to return | Default behavior |
| --- | --- | --- |
| `file_metrics` | `FileMetrics` with physical lines and `code_line_count` excluding comment-only lines | `max_lines_per_file` counts every line, even with `skip_comments` on. |
| `comments` | `Option<Vec<SourceComment>>` with comment markers | With `None`, the core looks for [`archmonitor:ignore`](configuration.md#suppress-one-finding) after `//`, `/*`, `*`, `#`, or `<!--`, even inside strings. |
| `tokens` | `Option<Vec<SourceToken>>` in source order, without comments or imports | With `None`, [`no_duplicate_code`](rules.md#no_duplicate_code) skips the file and adds a note. |
| `usage` | `Option<UsageFacts>` with functions and names that could refer to them | With `None`, [`no_unused_code`](rules.md#no_unused_code) skips functions in this language, adds a note, and treats each word in its files as a possible use. |

`usage` takes all project files as `&[SourceFile]` because calls can cross languages. Refer to each file by its position in this list.

Only built-in frontends can use SCIP links.

- `extract_with_links` and `usage_with_links` default to `extract` and `usage`.
- `helper_bodies` can return test helpers from files with no test markers. It defaults to `None`.
- `source_only` defaults to `false`. Return `true` if comparisons can reuse the same facts when retrying with fewer links. External plugins always return `true`.

## Map language concepts

| Fact | What to report |
| --- | --- |
| Package | The [package name](languages.md#package-identity), language, path, parent, and files. |
| Type | A class, interface, trait, struct, union, enum, or abstract type with its package, file, and enclosing type. |
| Implementation | A type that implements or extends a contract. |
| Injection | Dependencies passed to constructors, initializers, injected fields, or injected methods. Exclude plain values such as strings and data types such as records. |
| Function | A function or method with its line count, nesting depth, and cyclomatic complexity. |
| Dependency | An edge between project packages. Set `to_file` when the import identifies a file. |

Put imports you cannot resolve in `unresolved`. Mark external libraries with `external: true`. Neither creates an edge.

## Ship the frontend

Run `archmonitor languages` to check the registered ID and extensions. For a built-in language, continue with the [checklist](#checklist).

### Speak the JSON protocol

The CLI starts a process for each request. Read one `PluginRequest` from stdin and write one `PluginResponse` to stdout. Send errors to stderr and exit with a nonzero status on failure.

In this example, the project has one file. It appears in both `context.files` and the list assigned to the plugin.

```json
{
  "protocol_version": 1,
  "context": {
    "project_root": "/repo",
    "roots": ["/repo/src"],
    "files": [
      {
        "path": "/repo/src/core/alpha.stub",
        "relative_path": "src/core/alpha.stub",
        "language": "stub",
        "contents": "stub package core\n"
      }
    ],
    "with_tests": false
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

The response lists the package that contains the file.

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

Include every field shown in `facts`, even when `files` is empty. If you omit `file_extensions`, the CLI uses the language ID. The following fields in `facts` are optional.

| Field | When to include it |
| --- | --- |
| `functions` | Report function metrics. Use `scope` for enclosing type and function names so the baseline can distinguish functions with the same name. |
| `whole_packages` | Set to `true` when files in a package can use each other without imports, as in Java and Go. [`indirect: true`](rules.md#forbidden_dependencies) then follows dependencies from any file in the package. |
| `import_paths` | Map package IDs to import paths when the language uses them to restrict access, as Go does. |
| `supertypes` | List supertypes another language may declare. Java and Kotlin use this in mixed projects. |
| `test_files` | List test files identified by declarations in other files, such as `#[cfg(test)] mod tests;` in Rust. `no_duplicate_code` and `no_unused_code` skip them by default. The list applies only to this language. |
| `tests` | When `context.with_tests` is true, report tests and helpers, skip markers, early return conditions, assertions, and calls. Omit `tests` if the plugin cannot identify tests. An empty list means it found none. |

### Discovery and startup

`check`, `baseline`, `graph`, `allows`, `index`, `rules --active`, `agent-hook`, and `languages` look for plugins. The CLI searches `PATH` in order and sorts filenames within each directory.

- Use `archmonitor-plugin-<lang>` on Unix and `archmonitor-plugin-<lang>.exe` on Windows. A dot in `<lang>` excludes files such as `archmonitor-plugin-demo.sh`.
- The CLI uses the first executable for each name. It skips names reserved for built-ins, such as `archmonitor-plugin-java`.

At startup the CLI sends every plugin a request with `"files": []`, even if no files match. Plugins run in parallel. The CLI reads `facts.language` and `file_extensions` and waits for the slowest reply.

If a plugin fails or reports an ID already in use, the CLI warns and skips it. `archmonitor languages` lists it as broken.

| Request | Default timeout | What happens on timeout |
| --- | --- | --- |
| Startup without files | 10 seconds | The CLI marks the plugin as broken. |
| Extraction with files | 300 seconds | `archmonitor check` exits with code `2`. |

Set `ARCHMONITOR_PLUGIN_TIMEOUT` to a whole number of seconds to change both limits. Use `0` to disable them. An empty value keeps the defaults. Other values cause an error.

On timeout, the CLI stops only the process it started. In a wrapper script, use `exec` to replace the wrapper with the plugin.

## Stub language

[`crates/lang-stub`](../crates/lang-stub) registers `stub` for `.stub` files. It creates a package for each directory containing these files and for each parent directory. It reports no types, edges, implementations, injections, or functions.

Only `max_package_width`, `max_package_depth`, and `max_lines_per_file` can report findings. Compare [`fixtures/stub/pass`](../fixtures/stub/pass) with [`fixtures/stub/fail`](../fixtures/stub/fail). The failing project puts four files in one directory.

[`fixtures/stub/archmonitor-plugin-stub`](../fixtures/stub/archmonitor-plugin-stub) demonstrates the JSON protocol. Run it directly with the request above. It omits the optional `file_extensions` field.

The CLI skips the example executable because `stub` is built in. To test discovery, copy it under a new name and change the language ID it returns.

## Checklist

- Choose lowercase extensions that no other frontend claims.
- Use `{language}:{name}` for package IDs and `{language}:{file}:{qualified_name}:{line}` for type IDs.
- Set `parent_type`, `is_nested`, `nested_in_function`, and `is_static_nested` for nested types.
- Set `is_contract` only for types the project should implement. Leave it off for Java annotations.
- Set `is_concrete` for types you can instantiate. An implementation without a matching type fact, such as a library type, counts as concrete.
- Set `type_only` for imports that disappear at runtime, such as `import type` in TypeScript.
- Set `in_test` for test-only imports in files that also contain production code. The core recognizes test files by path. Both edge flags default to `false`.
- If parsing fails partway through a file, return the recovered facts and a `ParseDiagnostic`.
- Add passing and failing fixtures and update the [capability matrix](languages.md#capability-matrix).
