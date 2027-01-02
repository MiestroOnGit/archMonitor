# Changelog

## Unreleased

- Enable `go_interface_ownership` to flag a qualified project interface declared outside its consumer.
- Enable `no_go_private_results` to check exported functions and methods for unexported result types declared in the same package.
- Enable `go_package_contents` for a package with `overrides`.
- Set `max_go_exported_types` to cap exported top-level types and aliases in each production Go package.
- Enable `no_go_blank_imports` to flag a blank import outside `package main`.
- Go dependency rules now count remote symbols named by `//go:linkname`.
- C++ dependency rules now count named module imports and read `.cppm` and `.ixx` files.
- Enable `no_private_header_leaks` to report a public C or C++ header that includes a private header or source file in its own package.
- Use `independent_packages` to keep each feature and its descendants independent of sibling features.
- Set `indirect: true` on `package_dependency_direction` to check the shortest paths through other packages, including helpers outside the layers.
- Set `exhaustive: true` on `package_dependency_direction` to require every production package to match a declared layer.
- Enable `no_unresolved_project_imports` to report missing relative imports, local aliases, quoted headers, and other imports the frontend identifies as local.
- Set `max_package_fan_in` to cap the number of other production packages that depend on each package.
- Enable `no_base_uses_derived` to find C# base classes that refer to a direct or indirect subclass.
- Set `no_internal_imports.kotlin_internal` to keep Kotlin `internal` declarations in their package, including imports from Java.

- Enable `no_type_cycles` to find mutually dependent types inside a JVM package or a C# namespace.

- Enable `no_file_cycles` to check imports within one JS/TS, Python, or C/C++ package.
- Use `protected_dependencies` to restrict access to a package or library.
- Java, Kotlin, and C# now check qualified library names against `forbidden_dependencies`, including indirect bans. A matching source file can resolve a one-segment JVM package such as `infra.Db` across Java and Kotlin.
- Declare the public packages or files of a module with `encapsulation.modules` and `no_internal_imports`.
- Use `no_internal_imports.rust_public_signatures` to find public Rust signatures that expose another crate’s internal types.

- Set `no_internal_imports.rust_crate_items` to report other modules using a Rust `pub(crate)` item.
- Enable `namespace_matches_folders` to check C# namespace declarations against the owning project and source folders.

- C# projects can check `ProjectReference` declarations with `build_rules`. The JSON graph lists project source files and root namespaces.

- Check cycles, fan-out, layer direction, and bans on declared Cargo dependencies with the optional `build_rules` section. These policies leave source package counts unchanged.

- Dependency checks now distinguish conditional imports in Go, Rust, C#, C, and C++. Set `build_configurations` to name the builds to check. Previously skipped C# branches can produce new findings.
- Add `no_duplicate_rust_loads` to flag repeated source loads in one Rust crate and identify both load sites.

- Add `no_unreachable_files` with required production file roots. Missing roots stop the check. Unresolved references can withhold findings and add coverage notes.

- Rust now follows literal `include!` loads and simple local `macro_rules!` file loads. Existing bans can report imports from the included file under the including module.

- Add `no_private_python_imports` to check underscore modules, static `__all__` lists and explicit package re-exports.

- Add `no_relative_package_imports` for production JavaScript and TypeScript imports crossing package roots.

- `no_undeclared_dependencies` reports missing or development-only packages imported at runtime by JavaScript or TypeScript.

- Workspace imports in JavaScript and TypeScript now follow `package.json` exports. `no_internal_imports` flags blocked or unlisted subpaths.

- Vue and Svelte template tags can add dependencies on other components when a SCIP index resolves the tag.

- JavaScript and TypeScript checks now follow JSDoc imports and triple-slash path references. `skip_type_imports` skips both.

- All versions of the documentation now share the current layout and a button to copy commands, examples, and check output.
- The Markdown guides and the site now use the same setup steps, rule descriptions, and examples.
- Java and Kotlin files under `src/testFixtures` count as tests unless `test_paths` replaces the built-in test names.
- Set `no_unused_code.test_only: true` to also report production functions used only by tests.

## 0.9.0

- Run `archmonitor index` in a trusted checkout to build SCIP indexes. Subsequent checks refresh them when inputs change. Set `scip.mode` to `required` to fail on incomplete coverage, or `off` to use only source.
- Eight [architecture rules](docs/rules.md#scip-and-the-architecture-graph) can use SCIP even with `no_unused_code` off. `graph` and `allows` accept `--scip` and read current indexes without starting a build.
- `check --base` keeps links for unrelated calls and independent builds when a SCIP snapshot loses a link or adds a build. `weakened_tests` follows calls through helpers that lose their last assertion.
- In CI, `--require-scip-links` now also checks supported local aliases, imported types and calls for active rules. A missing required link exits with code `2` even with full file coverage.
- Literal Python runtime imports and JavaScript or TypeScript template imports without substitutions can add dependencies. TypeScript type queries respect `skip_type_imports`.
- When two builds have a file at the same relative path, SCIP indexes and exported snapshots now select the right file even if the indexer names the project through a symlink.
- In `archmonitor-core`, `ScipConfig` has a new `mode` field. Its default is `ScipMode::Auto`.

## 0.8.0

### Behavior changes

- With `archmonitor check --base`, a value that has become better than its record in the baseline is the new limit. It could climb back to the recorded value and 10% beyond before. `baseline.growth: any` still sets no limit.
- C++ tests that a macro declares have a name of their own in findings and in the baseline, such as `TEST(CartTest, AddsItems)`. All GoogleTest tests of a file used to be called `TEST`, so the baseline and `check --base` could not tell them apart, and one that grew could pass for another. Findings about them that a baseline accepts are reported again once. Write the baseline again to accept them.
- Catch2 and doctest tests such as `TEST_CASE("adds a price") { … }` are functions, so the limits on functions apply to them. They were syntax errors and were passed over. An existing project can get new findings. Use a baseline to accept them.
- In C++, `foreach (…)`, `Q_FOREACH (…)`, and `forever` count as loops for nesting depth and complexity.
- A C++ method with a macro between its type and its name, such as `void WINAPI Shop::run()`, has its own name in findings and in the baseline. It used to have the name of its class, `Shop`. Findings about such methods that a baseline accepts are reported again once.
- In the `archmonitor-core` crate, `CheckOptions` and `RawConfig` have new fields for SCIP indexes, `RuleTable` and `RuleParams` one for `entry_points`, and `RuleValue::Table` holds its table in a `Box`.
- In the `archmonitor-core` crate, `Finding` has a new field, and `CheckFacade::graph_json` has a new argument that says whether to add the tokens. `Base` has a new field for the Git history. `LanguageFacts` in `archmonitor-plugin-api` has a new field.

### Added

- With `--base`, a finding that the change hides says how to undo that, in a line that starts with `fix:`. It is `remediation` in the JSON report and `properties.remediation` in the SARIF report.
- `archmonitor graph --format json` lists files, functions, and tests, and marks what belongs to test code with `in_test` and imports that only serve type checks with `type_only`. `--tokens` adds the tokens of each file.
- The rule `weakened_tests` reports tests that check less after a change than before it, such as a test that is skipped now, one that is gone while the code that it called is still there, or one that lost its assertions. It only works in `check --base`, and is off until a config turns it on. Its findings are warnings that never fail the check, not even with `--fail-on warn`.
- The rule `missed_edits` names files that a change leaves alone, although nearly every commit that edited one of its files edited them too. It reads the Git history, only works in `check --base`, and is off until a config turns it on. Its findings are warnings that never fail the check, either.
- Frontends report the functions of test code: what skips a test, the conditions under which it stops early, its assertions and what they compare, and the functions that it calls. All built-in languages do. A plugin may leave them out, and one that does keeps working.
- The rule `no_unused_code` reports functions and methods that nothing in the project uses. It compares full declarations, so a call of `total()` on an order is no use of the `total()` of a cart, and `order.size()` is no use of `size()` in the module `cart`. Where the code does not say which one is meant, the name counts for all of them. `entry_points` names what code outside the project calls. It is off until a config turns it on.
- `scip.indexes` in the config, and `--scip <file>` of `check` and `baseline`, name SCIP indexes that a build writes. With one, `no_unused_code` also knows what only the compiler can tell, such as which overload a call means.
- `LanguageFrontend` in the `archmonitor-plugin-api` crate has the method `usage`, which returns the functions of a language and the names that may stand for one.

### Changed

- The nightly release has the tag `nightly-build` instead of `nightly`, so direct links to its files change. `ARCHMONITOR_VERSION=nightly` still installs it with the current install script. In the GitHub Action, use `version: nightly-build` with 0.7.0 and older.

### Fixed

- The first member after `Q_OBJECT` is read. The macro used to turn it into a bit field without a word, so a pure virtual method, a constructor, or a nested type there was missed, and `min_interface_implementations` could report a class that is no interface. Other macros in the place of a declaration, such as `Q_PROPERTY(…)`, `signals:`, `emit`, or `MYLIB_EXPORT int add(int a);`, are no syntax errors anymore. In two open source projects, a Qt application and Catch2, `parse_diagnostic` warnings fell from 1,087 to 384 and from 1,457 to 23.
- Checks of large C and C++ projects without a `compile_commands.json` take less time. Each `#include` that is not found beside its file used to be compared with the path of every file in the project.
- Patterns in `.gitignore` mean what they mean to Git. A pattern with braces, such as `src/{a,b}.py`, no longer keeps `src/a.py` out of the check, because Git takes the braces literally and tracks that file. The same goes for an unclosed `[`, a `\` inside `[...]`, and a `!` line that archMonitor used to drop as invalid. A `.gitignore` that is a link to another file no longer counts, as in Git. An existing project can get findings in files that were skipped by mistake. Globs in `exclude` still expand braces.

## 0.7.0

### Behavior changes

- A finding that the baseline accepts is reported again once it gets more than 10% worse than its recorded value. It used to stay accepted however much it grew. This starts when `archmonitor baseline` writes the baseline again, because older baselines have no values. Set `baseline.growth` to another percentage, or to `any` for the old behavior.
- In the `archmonitor-core` crate, `Finding`, `CheckReport`, `RawConfig`, and `GraphFunction` have new fields, as `FunctionFact` has in `archmonitor-plugin-api`.

### Added

- `baseline.growth` in the config sets how much worse an accepted finding may get.
- `archmonitor check --base <commit>` reports only what got worse since the branch left that commit. It judges the change by the rules from before it as well as the new ones, so a raised limit, a regenerated baseline, or a new ignore comment does not make the check pass.
- `--allow-loosened` accepts what a change hides in one of these ways. `change_check` in the config sets whether it fails the check, which is the default, or is only listed.
- `archmonitor allows <from> <to>` says whether the rules allow a dependency before it is written. `--external` asks about a library.
- `archmonitor rules --active` prints the rules that are on, with their settings, for the project or for one path.
- `archmonitor agent-setup` adds a section for coding agents to `AGENTS.md`. With `--claude-hook`, Claude Code checks its change before it finishes.
- The rule `no_duplicate_code` reports blocks of code that appear more than once, from `min_tokens` tokens on. With `ignore_names: true`, it also finds copies with other names and values. It is off until a config turns it on.
- `indirect: true` on a pair of `forbidden_dependencies` also reports paths through other packages of the project, with the import behind each step.
- The baseline tells functions of the same name apart by the class or function around them. Older baselines still apply, but 0.6.0 does not read the new ones and says so.
- `archmonitor baseline` keeps the recorded value of a finding that got worse within the allowance, so writing it again does not start the allowance over.
- The JSON report has the measured `value` and the `limit` of each finding of a rule with a limit.
- The release archives contain `LICENSE` and `THIRD-PARTY-LICENSES.txt`, with the license texts of the crates in the binaries. CI fails when a crate has a license that does not allow it to ship with archMonitor.

### Fixed

- Checks of C# projects take a quarter to a half less time. In a long method, each dotted name such as `Customer.Address` used to search the whole method for a variable of that name, and part of the work ran on one core.
- A C or C++ initializer with `#if`, `#else`, or `#endif` lines between its elements, such as a table whose rows depend on a macro, is read as an initializer with the elements of every branch. These lines were syntax errors. In C, a table with an `#ifdef` right after its `{` was read as statements, with four `parse_diagnostic` warnings for each row, and its file took about ten times as long to check and three times the memory. The `&&` and `||` of these lines no longer count for the complexity of a function around the initializer, so a finding of `max_cyclomatic_complexity` can change. In the `archmonitor-extract-common` crate, `c_family::readable` replaces `c_family::without_type_macros`.

## 0.6.0

### Behavior changes

- In `package_dependency_direction`, a layer or a `may_depend_on` name that is a path, such as `src/api`, covers the packages below it too. It used to match `src/api` alone, so `src/api/web` was in no layer and could depend on anything. An existing project can get new findings. Use a baseline to accept them.
- `**/bin/**` is no longer a default exclude, so Cargo's `src/bin/*.rs` and Node's `bin/*.js` are checked. An existing project can get new findings. `archmonitor init` no longer writes the glob. A config that an earlier `init` wrote still lists it, so remove it there.
- `exclude: []` turns the default excludes off. It used to count as not set, so the defaults still applied. Remove the line to keep them.
- `--fail-on warn` exits with code 1 when no source file matched, so a check that read nothing does not pass. The default `--fail-on error` and `--fail-on never` are unchanged.
- In the `archmonitor-core` crate, `exclude` of `RawConfig` is optional, and `CheckReport` and `DiscoveryResult` have new fields. `excluded` of `DiscoveryResult` replaces `skipped`. It holds the excluded directories, and of the excluded files only the source files.
- External plugins have a time limit: 10 seconds to answer the start-up request and 300 seconds to answer a request with files. A plugin that takes longer is stopped. At startup it is skipped with a warning, and with files the run fails. `ARCHMONITOR_PLUGIN_TIMEOUT` sets both limits in whole seconds, and `0` turns them off.
- In a Rust binary beside a library, such as `src/main.rs` beside `src/lib.rs`, `crate::` and `super::` stay inside the binary. They used to lead into the library, so dependencies between the modules of the binary were missed. An existing project can get new findings. Use a baseline to accept them.
- `src/bin/tool/main.rs` is the root of the Rust binary `tool`, as `src/bin/tool.rs` is. Its modules are packages such as `tool::args`, so an existing project can get new package names and new findings. Use a baseline to accept them.
- A glob in the `members` of a Rust workspace matches each directory name on its own, as in Cargo, so `shop-*` and `plugins/*/core` work. Only patterns that end in `/*` or `/**` did. Crates that were skipped are checked now, so an existing project can get new findings. Use a baseline to accept them.
- Path dependencies inside a Rust workspace are members of it, as in Cargo, whether `members` names them or not. Their crates were skipped and are checked now, so an existing project can get new findings. Use a baseline to accept them.
- `exclude` of a Rust workspace is read as Cargo reads it. An entry is a directory and no glob, covers all crates below it, and does not take out a crate that `members` names in full.
- In C#, a `using` inside a namespace may start at an enclosing one, as `using Api;` does for `Shop.Api` in `Shop.Web`. It used to be listed as an external library. It is an edge now, so an existing project can get new findings. Use a baseline to accept them.
- An import of a Java type that two source trees declare, such as two modules or build flavors, is an edge to its package. It used to be listed as unresolved, so an existing project can get new findings. Use a baseline to accept them.
- A Go struct that embeds a library type counts as an implementation of each interface that no other type implements, because library code is not read and the type may have the missing methods. An interface whose methods are all exported is therefore no longer reported as unimplemented once any struct in the project embeds a library type that archMonitor cannot read, so findings of `min_interface_implementations` can disappear. To state an implementation exactly, write an assertion such as `var _ I = (*T)(nil)`.
- A `tsconfig.json` or `jsconfig.json` that starts with a byte order mark is read. Its path aliases used to count as external libraries, so an existing project can get new findings. Use a baseline to accept them.
- `"extends": "./tsconfig.base"` in a `tsconfig.json` or `jsconfig.json` finds `tsconfig.base.json`, as it does in TypeScript. The path aliases of that file used to count as external libraries, so an existing project can get new findings. Use a baseline to accept them.
- Path aliases that a `tsconfig.json` or `jsconfig.json` inherits through `extends` start at `baseUrl`, or else at the directory of the config that declares them, as in TypeScript. They used to start at the directory of the inheriting config and to stay unresolved, as `$lib` did in a SvelteKit app below the project root, so an existing project can get new findings. Use a baseline to accept them.
- TypeScript and JavaScript path aliases are also read from the configs that a `tsconfig.json` or `jsconfig.json` names in `references`, as in a Vite project. Imports through them used to count as external libraries, so an existing project can get new findings. Use a baseline to accept them.
- An `import()` or `require()` with a comment before the module name, such as `import(/* webpackChunkName: "about" */ './About')`, counts as an import in TypeScript and JavaScript. It used to be passed over, so an existing project can get new findings. Use a baseline to accept them.
- A C or C++ type with a macro before its name, such as `class MYLIB_EXPORT Sink` or `struct PACKED point`, is read as a type, with its bases and members. It used to be reported as a function, with syntax errors. An existing project can get new findings about these types. Use a baseline to accept them.
- A Python relative import that climbs to the project root finds its module, such as `from .. import shared` in `pkg/a.py`. It used to stay unresolved, so a project whose packages lie in the project root can get new findings. Use a baseline to accept them.

### Added

- The JSON report has `directories_excluded`, the number of directories that `exclude` kept the check out of, and `files_excluded`, the number of source files that it kept out one by one. `--verbose` lists them in the text report as `note excluded_directory` and `note excluded_file`.
- A note gives the number of directories and source files that the default excludes leave out, when the config sets no `exclude` of its own.

### Fixed

- A check that finds `archmonitor.yaml` beside `archmonitor.toml` names the ignored TOML config again. 0.5.0 had dropped that note for every check, not only for `--config`.
- A nested config that does not set `encapsulation.internal_names` keeps the names from the configs above it. It used to put `internal` and `impl` back for its directory. In the `archmonitor-core` crate, `EncapsulationConfig::default()` sets no names.
- A rule that its own `severity: off` turns off stays off where an override or a nested config sets a `severity`. Only an entry for that rule turns it on again, as after `false`. The check used to report findings of such a rule and say that the config enables no rule.
- `exclude` of `max_package_fan_out` skips imports in the files that it names, as it does for the other dependency rules. The finding no longer names such a file.
- A root outside the project, such as `../shared`, is checked when the project is not in a Git repository. It used to be passed over without a note.
- A root outside the repository of the project reads its own `.gitignore` files, as a project without a repository does.
- A root that is a link to a directory, or lies below one, is walked when the project is not in a Git repository, as it already was inside one. The `.gitignore` files of the directory that the link points to count for it. Links to directories inside a root are still not followed.
- A directory that cannot be read gets a note that names it. Its files used to be left out without a word.
- `archmonitor init` looks at the sources in a `bin` directory when it detects the languages of a project. It used to pass them over, so a project with `bin/cli.ts` and a `package.json` was taken for JavaScript.
- A file named like an external plugin that is not executable no longer hides a plugin of the same name later on `PATH`.
- A run waits for the slowest external plugin at startup, and no longer for one after the other. A plugin that never answers no longer hangs the CLI.
- External plugins in one directory are started in the order of their names, so the same one gets a language id that two of them report.
- A check of a Rust project no longer hangs when two or more links in it lead to a directory above them. The search for `Cargo.toml` files followed links to directories and does not anymore.
- `min_interface_implementations` no longer reports a C# contract whose implementations name it from an enclosing namespace, such as `class OrderRepository : IRepository` in `Shop.Orders` for `Shop.IRepository`, or `Api.IPort` in `Shop.Web` for `Shop.Api.IPort`.
- In a project with Java and Kotlin, an import of a package that no file declares is no longer an edge to the package above it. An import of the generated `com.shop.databinding.Views` made `com.shop` a dependency, which `no_package_cycles` could report as a cycle.
- `min_interface_implementations` no longer reports a Java contract that two source trees declare when a class implements it. The class counts for every copy.
- `min_interface_implementations` no longer reports a Go interface that a struct implements with the methods of an embedded `sync.Mutex`, `sync.RWMutex`, `sync.Once`, or `sync.WaitGroup`, such as `Lock` and `Unlock` for `type Guard struct{ sync.Mutex }`.
- A letter outside ASCII right before a `->` in a Kotlin file, as in `maß-> 1`, no longer stops the whole check.
- A Kotlin `when` guard without a blank before its arrow, such as `is Int if ok-> 1`, is read without a syntax error.
- A Kotlin line with an `if` before a lambda, such as `return if (ok) items.map { item -> item + 1 } else emptyList()`, no longer gets a syntax error that hid the class around it from `min_interface_implementations` and other rules.
- Kotlin `when` guards after `else` or after a condition that is more than a name, such as `else if ok ->` and `"a" if ok ->`, are read without a syntax error.
- A Kotlin function type without a blank after `suspend`, such as `suspend() -> Unit`, no longer gets a syntax error.
- An `archmonitor:ignore` comment is obeyed, and comment lines stay out of `max_lines_per_file`, also below Kotlin code such as a call of `open()`, `suspend { … }`, or a `when` guard. Both used to be lost for the rest of such a file.
- A TypeScript or JavaScript path alias that points outside the project is no longer taken for a file with the same path inside it.
- An include of a system header in angle brackets, such as `#include <string.h>`, is no longer a dependency on a project file of that name. It could report a package cycle that the code does not have. A project that has such a header of its own finds it through the include paths of `compile_commands.json`.
- `archmonitor graph` lists the constructors of C++ classes in the order of the source. The order used to differ from run to run.
- A Python project with many files is read much faster. Each import used to search through all files, so 2,000 files took 20 seconds. They now take less than one.
- The GitHub Action pinned to a commit installs the release that the commit names. It used to install the latest release.

## 0.5.0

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
- `max_cyclomatic_complexity` and `max_nesting_depth` score lambdas whose body is one expression, C# accessors, operators, and finalizers, and each `&&` of a Rust `let` chain, so an existing project can get new findings. Use a baseline to accept them.
- `max_package_width` counts the fullest directory of a Java or Kotlin package or a C# namespace that lies in several.
- Links to source files are checked, so the Bazel rule sees its sources. It used to pass without checking any. Bazel may keep such a result in its cache, so run the test once with `--nocache_test_results` after the upgrade.
- Findings about functions no longer name the function as a type: `type_name` is `null` in JSON, and SARIF has no `type`. An existing baseline still accepts them.
- A lambda takes the name of the variable, field, or key that holds it. A baseline that accepts findings about such lambdas needs a new run of `archmonitor baseline`.
- Rust crates without a checked file, such as other checkouts or crates outside the `roots`, are external libraries and no longer packages.
- `no_internal_imports` lets a package import the internal packages right below it, such as `api` and `api.internal`. Set `allow_parent: false` to report these imports, as before.
- `no_internal_imports` lets packages inside one internal package import each other, such as `api.internal.a` and `api.internal.b`. Set `allow_within: false` to report these imports, as before.
- `Internal` is an internal name in C# by default, so an existing project can get new findings from `no_internal_imports`.
- `archmonitor init` suggests `max_types_per_package: 12`, the default of the rule, instead of 20.
- `Option` and `Option<T>` are two types in C#, so `max_types_per_file` counts both.
- `package_dependency_direction` and `forbidden_dependencies` skip imports in test code. Set `skip_tests: false` to check them, too.
- In the `archmonitor-plugin-api` crate, `LanguageFacts` has a new field, `supertypes`, `EdgeFact` has `in_test` and `type_only`, and `UnresolvedDependency` has `in_test`. In the `archmonitor-core` crate, `RuleParams`, `RuleTable`, and `ResolvedEdge` have new fields. The lists of `RuleTable` are optional.

### Added

- Newer C# syntax, such as `extension` blocks.
- `skip_type_imports` for `no_package_cycles`, which ignores TypeScript `import type` and Python imports under `if TYPE_CHECKING:`.

### Fixed

- `max_nesting_depth` no longer adds a level for each `else if`. A flat chain is one level, as it already was in Python.
- `max_cyclomatic_complexity` counts the branches of a Java `switch` once. It used to count them twice.
- `package_dependency_direction` lets packages that match the same `may_depend_on` key use each other, as `layers` does.
- `forbidden_dependencies` no longer reports a package for depending on itself.
- A Rust `mod` declaration no longer counts for `package_dependency_direction` and `forbidden_dependencies`.
- An empty list in an override or a nested config, such as `layers: []`, clears the inherited one. `internal_names: []` turns the default names off.
- Files below two overlapping `roots` are checked once.
- A nested config that `.gitignore` names no longer applies when it lies above a source root.
- `max_cyclomatic_complexity` counts a `match` or `switch` in the selector of another one once.
- The Gradle plugin works with the configuration cache.
- The Bazel rule finds the binary through `PATH` and `ARCHMONITOR_BIN`, which Bazel hides from tests, and accepts a generated config. Copy the new `archmonitor.bzl` into your workspace.
- A C++ lambda is no longer named after its first parameter.
- `max_package_depth` no longer says that it counts from the source root. It counts from the topmost package.
- `archmonitor init` names only the files that it writes.
- A config whose `severity: off` turns every rule off gets a note. `--config` no longer gives a note about a TOML config.
- An external plugin that reports the id of another language is skipped with a warning.
- Java libraries that share only `com` or `org` with the project are listed as external, not as unresolved.
- `no_internal_imports` no longer reports public types of a C# project with a root namespace, or of a Java package that lies in several source roots.
- Path overrides and excludes reach Java packages and C# namespaces whose name differs from their directory.
- `exclude` of `forbidden_dependencies`, `package_dependency_direction`, and `no_package_cycles` skips imports in the files that it names.
- A C file's `#include` of a header counts in a project that also has C++ files.
- Kotlin classes with a member on the line of the closing brace, such as `class A { val x = 1 }`, are read without syntax errors.
- A function that returns a lambda no longer gets the complexity of that lambda.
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
