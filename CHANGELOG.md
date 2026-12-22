# Changelog

## Unreleased

### Behavior changes

- In C#, only the first branch of an `#if` is read. Types and dependencies in `#elif` and `#else` are no longer checked.
- More C# files are read without syntax errors, so an existing project can get new findings. Use a baseline to accept them.

### Added

- Newer C# syntax, such as `extension` blocks.

### Fixed

- `max_nesting_depth` no longer adds a level for each `else if`. A flat chain is one level, as it already was in Python.
- `max_cyclomatic_complexity` counts the branches of a Java `switch` once. It used to count them twice.
- A C# `using` directive inside an `#if` counts as a dependency.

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
