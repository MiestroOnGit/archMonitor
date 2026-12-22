# Changelog

## Unreleased

### Behavior changes

- In C#, only the first branch of an `#if` is read. Types and dependencies in `#elif` and `#else` are no longer checked.
- More C# files are read without syntax errors, so an existing project can get new findings. Use a baseline to accept them.
- `min_interface_implementations` reports some types for the first time: C# abstract records, a generic C# interface beside one of the same name, and C++ and Python classes that leave an abstract method undefined. Use a baseline to accept them.
- `max_injected_dependencies` counts more ways to inject, so an existing project can get new findings. Use a baseline to accept them. New are:
  - Java setters and other methods with `@Inject`, `@Autowired`, or `@Resource`, fields with `@Resource`, and the constructors of Lombok's `@RequiredArgsConstructor` and `@AllArgsConstructor`
  - C# `[Inject]` methods
  - Kotlin functions and property setters with `@Inject`, `@Autowired`, or `@Resource`
  - TypeScript `@Inject()` properties, and Angular fields such as `store = inject(Store)`
  - Python `@dataclass` fields
- `max_injected_dependencies` no longer counts the constructors of Java and C# records and of Java enums. They list the parts of a value.
- `Option` and `Option<T>` are two types in C#, so `max_types_per_file` counts both.
- `package_dependency_direction` and `forbidden_dependencies` skip imports in test code. Set `skip_tests: false` to check them, too.
- In the `archmonitor-plugin-api` crate, `LanguageFacts` has a new field, `supertypes`, `EdgeFact` has `in_test` and `type_only`, and `UnresolvedDependency` has `in_test`. In the `archmonitor-core` crate, `RuleParams`, `RuleTable`, and `ResolvedEdge` have new fields.

### Added

- Newer C# syntax, such as `extension` blocks.
- `skip_type_imports` for `no_package_cycles`, which ignores TypeScript `import type` and Python imports under `if TYPE_CHECKING:`.

### Fixed

- `max_nesting_depth` no longer adds a level for each `else if`. A flat chain is one level, as it already was in Python.
- `max_cyclomatic_complexity` counts the branches of a Java `switch` once. It used to count them twice.
- `no_production_depends_on_test` no longer takes Rust code under `#[cfg(test)]` for production code.
- `no_package_cycles` and `max_package_fan_out` no longer blame a package for the imports of its tests.
- A C# `using` directive inside an `#if` counts as a dependency.
- `max_injected_dependencies` leaves out plain values in every language: strings, numbers, booleans, times, and collections of them. TypeScript, JavaScript, Python, Rust, and C++ used to count them, and Java, C#, and Kotlin counted some, such as `Integer` and `List<String>`. Types of the project that carry data, such as records, data classes, and enums, are left out, too.
- `min_interface_implementations` no longer reports types that no class is meant to implement:
  - Java annotation types and functional interfaces
  - C# `[ComImport]` interfaces
  - Go constraints with methods
  - Kotlin `external` types
  - TypeScript interfaces without methods and ambient declarations
  - Python data and callback protocols
- It finds implementations that it used to miss:
  - C++ methods with their body in another file
  - Rust implementations for library types, by blanket `impl`, by macro, and by derive
  - Python classes that match a `Protocol` by their methods, or that `register` adds
  - TypeScript object literals, merged interfaces, and mixins
  - Kotlin companion objects and `actual` types
  - Kotlin classes that implement a Java interface of the project, and the reverse
  - TypeScript, Python, and C++ classes below another abstract type
- In Java and Kotlin, a class that imports `a.Port` implements that one, even when its own package has a `Port`, too.
- In Rust, `no_internal_imports` no longer reports a `mod` declaration, such as `mod internal;`.

## 0.4.0

### Behavior changes

- A config in a subdirectory now takes part in a check of the project above it. It used to be ignored there. To keep ignoring it, name it in `exclude` of the root config.
- In the `archmonitor-core` crate, the fields of `LoadedConfig`, `DiscoveryResult`, and `RuleParams` changed.

### Added

- Nested configs, so each module of a repository can have its own rules.

## 0.3.0

### Behavior changes

- Unknown keys, unknown rule options, and invalid values in the config are errors. They used to turn checks off without a message.
- Files that `.gitignore` ignores are no longer checked.
- More dependencies are resolved in every language, so an existing project can get new findings. Use a baseline to accept them.
- Text reports leave out plugin and language details unless you pass `--verbose`.

### Added

- Go, Kotlin, Vue, Svelte, `.mts`, and `.cts` files.
- A baseline file and inline suppressions with a reason.
- Dependency rules for external packages, with `external:`.
- The path of a package cycle in its report.
- A JSON Schema for the config, printed by `archmonitor schema`.
- A GitHub Action, an install script, and an npm package that downloads the binary.
- Static Linux binaries that run on any distribution.

### Changed

- Checks run several times faster on large projects.
- One `nightly` prerelease, rebuilt once a night, replaces the prerelease per merge.

### Fixed

- Release binaries report the version of the release.

## 0.2.0 and earlier

See the [GitHub releases](https://github.com/MiestroOnGit/archMonitor/releases).
