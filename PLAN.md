# archMonitor v1

Handoff plan for implementing archMonitor. The project directory is [`/home/miestro/devProjects/archMonitor`](/home/miestro/devProjects/archMonitor). At handoff, this file is the only content in that directory. Start implementation from this plan. Do not wrap ArchUnit, dependency-cruiser, or other architecture checkers.

## Goal

archMonitor is an architecture fitness checker. It reads source, builds a language-neutral graph of packages, types, implementations, injections, and dependencies, then fails the build when configured architecture rules are violated.

It is a single CLI with one config file. Build-tool integrations only invoke that CLI.

## What we are actually building

archMonitor owns the architecture model and the rule engine. That is the product.

Value:

- One architecture policy for a polyglot repo. A Java + TypeScript project gets one config, one report, and one CI gate.
- Shared defaults with language and path overrides, so Java can use `max_package_width: 8` while TypeScript in the same repo uses `15`.
- Rules about architecture shape, not just imports: interface implementation counts, package width/depth, injected-dependency limits, and dependency direction.
- The same rule semantics in every language. `max_injected_dependencies: 5` means the same thing in Java, TypeScript, Python, C++, and Rust.
- The tool is written in Rust and ships a Rust plugin, so archMonitor can enforce its own architecture.
- Easy setup: `archmonitor init` then `archmonitor check`, with build tools only calling that CLI.
- One frontend contract so a new language feeds the same graph and the same rules.

What this is not:

- A wrapper around ArchUnit, dependency-cruiser, import-linter, Tach, go-arch-lint, or similar tools.
- A formatter or general bug finder. File, function, nesting, and cyclomatic limits are built-in rules.
- A replacement for bytecode-level Java analysis. ArchUnit can see compiled couplings that source analysis can miss. archMonitor trades that for parse-time checks, one config, and languages those tools do not cover together.

## Dependencies

Do **not** depend on third-party architecture testing tools. They stay out of the runtime, the adapters, and the language plugins.

Allowed third-party libraries are infrastructure only:

- `tree-sitter` and official language grammars, to parse source
- CLI/config/serialization crates such as `clap`, `serde`, and a YAML parser

Language plugins extract facts. They do not shell out to ArchUnit, dependency-cruiser, or any other architecture checker.

## Why this shape

Existing tools are language-specific references, not backends: ArchUnit for Java, dependency-cruiser for JS/TS, import-linter/Tach for Python. archMonitor implements its own extractors, graph, and rules so one policy can cover the requested languages.

Implementation language: **Rust**. The machine already has `rustc`/`cargo` 1.100. A native binary is the easiest thing for Gradle, Maven, npm/bun, Bazel, CMake, Cargo, and shell scripts to call. Parsers: official `tree-sitter` grammars for Java, TypeScript/TSX, JavaScript, Python, C, C++, and Rust.

Rust is a first-class analyzed language, not only the implementation language. v1 must include a built-in Rust plugin so `archmonitor check` can run against this repository.

Analysis is **source-level**, so it can run before or without a full compile. Document the limits: reflection, dynamic `import()`, Python `importlib`, and C/C++ macros are not fully resolved.

## Invariants

These are the facts every later design choice must preserve.

**Package.** A named architecture unit with a language, a path, a parent, and child units. Java packages come from `package` declarations. TypeScript, JavaScript, Python, C, and C++ packages are directories. Rust packages are modules, with crate roots from `Cargo.toml`.

**Type.** A named class, interface, trait, struct, enum, or abstract type. It belongs to one package and one file. Nested types keep a parent type id.

**Edge.** A resolved dependency from one package or file to another. Unresolved targets stay unresolved. They are never guessed into an edge.

**Implementation.** A concrete type that implements or extends a contract: Java `implements`/`extends`, TypeScript `implements`, Python bases, C++ `base_class_clause`, Rust `impl Trait for Type`.

**Injection.** A constructor or initializer parameter list, plus annotated field injection where the language uses it. Rust injection is `new`/`from_*` parameters only.

**Rule input.** A rule may read the merged graph, the resolved policy for the subject, and source locations. It may not read YAML, CLI flags, or a language AST.

**Ownership.**

- Discovery owns file walking, excludes, and language assignment.
- Each frontend owns parsing and resolving that language’s dependencies.
- Core owns graph merge, public/internal classification, and policy resolution.
- Rules own evaluation.
- Reporting owns text, JSON, and SARIF.
- Adapters own only `archmonitor check`.

**Partial parses.** A file with tree-sitter `ERROR` nodes still yields whatever facts were recovered. The run records a parse diagnostic for that file. Recovered facts may be used. Missing facts are not invented.

**Unresolved dependencies.** If a frontend cannot resolve an import, include, or `use` to a project unit, it records an unresolved dependency with file and line. Direction, cycle, and encapsulation rules skip that target and report it as unresolved. External libraries stay external and do not become project edges.

## Architecture

Two shapes were considered.

Shape A: dumb extractors. Plugins emit unresolved syntax facts. Core resolves Java imports, TypeScript paths, Rust `crate::` paths, and C includes. This keeps plugins small, but core becomes a second home for every language.

Shape B: language frontends. Each language owns extraction and resolution. Core discovers files, loads config, merges resolved facts, applies policy, and runs rules. Callers never see language syntax.

v1 uses Shape B. Language knowledge has one owner. Core stays language-neutral. A new language is added by implementing one frontend, not by teaching core another resolver.

```mermaid
flowchart TD
  adapters[Build adapters]
  cli[archmonitor CLI]
  discover[File discovery]
  config[Config and policy resolution]
  frontend[Language frontend]
  archGraph[Architecture graph]
  rules[Rule engine]
  report[Reports]

  adapters --> cli
  cli --> discover
  cli --> config
  discover --> frontend
  frontend --> archGraph
  config --> rules
  archGraph --> rules
  rules --> report
```

Ownership:

- CLI owns process entry, flags, and exit codes.
- Core discovery owns walking roots, excludes, and language assignment by extension.
- Each language frontend owns parsing, package identity, and resolving that language’s imports or includes.
- Core graph owns the merged packages, types, edges, implementations, and injections.
- Core config owns YAML, defaults, overrides, and encapsulation names.
- Core rules own evaluation. They see the graph and a resolved policy, never YAML or ASTs.
- Adapters own only invoking `archmonitor check`.

Pipeline:

1. Discover source files and assign each file to one language frontend.
2. Each frontend returns resolved `LanguageFacts`.
3. Core merges those facts into one graph and classifies public vs internal units from config.
4. Core resolves rule and encapsulation policy per package or type.
5. Rules run on the graph and resolved policy.
6. Exit `0` on success, `1` on violations, `2` on config/tool errors.

Crate boundaries for the self-check:

- `archmonitor-plugin-api` depends on no other archMonitor crate.
- Each `lang-*` crate depends only on `archmonitor-plugin-api`, `extract-common`, and parser libraries.
- `archmonitor-core` depends on `archmonitor-plugin-api`, not on any `lang-*` crate.
- `archmonitor-cli` is the only crate that wires core to the built-in frontends.
- `extract-common` may hold tree-sitter helpers used by frontends. It is not a public API.

Built-in frontends and external plugins use the same contract. An external plugin is a process adapter around that contract, not a second plugin model.

## Patterns

Patterns are used only where they protect an invariant.

**Facade — adopt.** `CheckFacade` is the only entry used by CLI, tests, and adapters. It loads config, discovers files, calls frontends, merges the graph, resolves policy, runs rules, and returns a report. Callers do not assemble that pipeline themselves.

**Template Method — adopt.** `FrontendPipeline` owns the shared sequence: parse file, collect declarations, resolve dependencies, emit `LanguageFacts`, attach parse diagnostics. Each language fills hooks for package identity, imports, contracts, constructors, and nested types. The sequence stays one path.

**Strategy — adopt.** `LanguageFrontend` is the language strategy. `Rule` is the rule strategy. Core iterates strategies. It does not switch on language or rule id inside the pipeline.

**Adapter — adopt.** Build-tool integrations adapt Gradle, Maven, npm, Bazel, CMake, and Cargo to `archmonitor check`. The external plugin host adapts a subprocess to `LanguageFrontend`.

**Visitor — reject as the architecture.** Tree-sitter walks may use a local visitor helper inside a frontend. The graph and rules do not depend on AST visitors.

**Abstract Factory — reject.** Frontends are constructed once in the CLI registry. A factory hierarchy would add a second construction path.

## Prototype results

Live tree-sitter parses were not run. This machine has no `tree-sitter` CLI and no Python tree-sitter bindings, and plan mode blocked compiling a prototype crate. Extraction conclusions below come from official `node-types.json` files and real source, not from a parse dump.

Observed grammar nodes:

- Java: `package_declaration`, `import_declaration`, `class_declaration`, `interface_declaration`, `super_interfaces`, `constructor_declaration`, nested declarations inside `class_body`
- TypeScript: `import_statement`, `class_declaration`, `abstract_class_declaration`, `interface_declaration`, `implements_clause`, `method_definition`, `internal_module`
- JavaScript: `import_statement`, `class_declaration`, `class_heritage`, `method_definition`
- Python: `import_statement`, `import_from_statement`, `class_definition`, `function_definition`
- C: `preproc_include`, `struct_specifier`, `union_specifier`
- C++: `preproc_include`, `class_specifier`, `base_class_clause`, `function_definition`
- Rust: `use_declaration`, `mod_item`, `struct_item`, `trait_item`, `impl_item` with optional `trait` field, `function_item`

Real source used as raw material:

- [`WatchTogetherService.java`](/home/miestro/IdeaProjects/EfficientEntertainment/src/main/java/com/miestrogames/watchtogether/WatchTogetherService.java) has package `com.miestrogames.watchtogether`, cross-package imports, and a 7-parameter constructor. Loose injection default 8 would warn or pass depending on severity; a limit of 5 would flag it.
- [`HttpServiceIntegrator.java`](/home/miestro/IdeaProjects/EfficientEntertainment/src/main/java/com/miestrogames/services/integrations/lib/HttpServiceIntegrator.java) has two concrete descendants through `ApiRequester`: `TvDbRequester` and `TheMovieDbRequester`. `min_interface_implementations: 1` passes; `2` also passes if abstract `ApiRequester` is not counted as concrete.
- [`CsvReader.java`](/home/miestro/IdeaProjects/EfficientEntertainment/src/main/java/com/miestrogames/user/export/CsvReader.java) contains nested `ParseState`. Nested-type checks must start off or they will fail ordinary Java.
- [`watchlist.ts`](/home/miestro/IdeaProjects/EfficientEntertainment/frontend/src/lib/api/watchlist.ts) uses `$lib` aliases. TypeScript resolution needs `tsconfig` paths, not only relative files.
- [`http.ts`](/home/miestro/IdeaProjects/EfficientEntertainment/frontend/src/lib/api/http.ts) imports `$app/*`, which is framework-external and must not become a project edge.

In-memory experiments, no parser:

- Override resolution produced Java width 8, TypeScript width 15, legacy TypeScript width 20 with `severity: warn`, and Python inherited width 8.
- Java encapsulation override replaced `internal_names` with `internal`, `spi`, `hidden`.
- `internal` and `impl` matched path segments. `detail` matched `src/detail.rs` and did not match `src/OrderDetail.rs`.
- A stub language emitted package width facts and `max_package_width` ran with no parser and no core change. Width 2 passed; width 9 failed the default 8.

Recommendation: keep tree-sitter, keep frontend-owned resolution, keep policy resolution in core, keep the stub-language contract. TypeScript alias resolution and C/C++ include paths remain the highest extraction risks.

Remaining risks:

- Live parse recovery on broken files is unverified.
- `$lib` and other TS path aliases need `tsconfig` support.
- C/C++ includes need `compile_commands.json` or an include-path fallback.
- Java annotation processors and Lombok constructors are invisible to source parsing.
- Python `ABC`/`Protocol` detection is structural and can miss dynamic bases.

## Decisions

Settled by the user:

- Config format: YAML is primary. TOML is also accepted.
- Default numeric thresholds: width 20, depth 8, injections 8, min implementations 1.
- Extra rules after init: only `no_package_cycles` on. Other extra rules are present and commented out.
- `no_nested_types` starts off.
- Default severity is `warn`. A top-level severity is inherited unless a rule or override sets its own.
- Every built-in rule appears in the generated config. Enabled rules are uncommented. The rest stay commented with their defaults.
- Legacy codebases can exclude a long file list, not only a few globs.

Still open: none of the four sharpen questions remain.

## Easy setup

User flow:

```bash
archmonitor init
archmonitor check
```

`init` will:

- Detect languages and build files (`pom.xml`, `build.gradle`, `package.json`, `CMakeLists.txt`, `Cargo.toml`, `MODULE.bazel`/`WORKSPACE`).
- Write a commented [`archmonitor.yaml`](/home/miestro/devProjects/archMonitor/archmonitor.yaml) with loose defaults: width 20, depth 8, injections 8, min implementations 1, top-level `severity: warn`.
- Enable the requested structural rules and `no_package_cycles`. Leave other extra rules commented out.
- Offer to add the matching build-tool hook.
- Leave layer/direction rules commented until the user names layers.
- Write `archmonitor.exclude` for legacy path lists.

Config is declarative. YAML is the primary format (`archmonitor.yaml`). TOML is also accepted (`archmonitor.toml`). If both exist, YAML wins and the run reports the ignored TOML file. No rule code is required for the built-in checks.

Example:

```yaml
version: 1
roots: [src]
severity: warn
exclude: ["**/node_modules/**", "**/target/**", "**/build/**", "**/dist/**"]
exclude_from: archmonitor.exclude
rules:
  min_interface_implementations:
    min: 1
  max_package_width: 20
  max_package_depth: 8
  max_injected_dependencies: 8
  no_package_cycles: true
  # no_internal_imports: true
  # no_nested_types: true
  # max_package_fan_out: 12
  # package_dependency_direction:
  #   layers: []
```

`init` writes every built-in rule. Rules that are off stay commented. Enabled rules inherit top-level `severity: warn` unless they set their own `severity`.

## Built-in rules

Requested rules:

- `min_interface_implementations`: each interface/abstract contract must have at least N concrete implementations. Java interfaces, TS interfaces/abstract classes, Python `ABC`/`Protocol`, C++ abstract classes, Rust traits. Plain JS and C skip this rule with an explicit “not applicable” note.
- `max_package_width`: a package/directory may have at most N immediate children (subpackages + source modules).
- `max_package_depth`: package nesting from each source root may be at most N.
- `max_injected_dependencies`: constructor/init injection sites may take at most N collaborators. Count Java constructors and `@Inject`/`@Autowired` fields, TS/JS constructor params, Python `__init__` params, C++ constructors, and Rust `new`/`from_*` constructor parameters. Do not treat ordinary Rust struct fields as injection. Field injection counts toward the same budget.
- `package_dependency_direction`: named layers/packages may depend only in the configured direction. Support both ordered layers and explicit `may_depend_on` lists.

Additional v1 rules:

- `no_package_cycles`
- `max_package_fan_out`
- `no_internal_imports`: other packages may depend only on a package’s public entry points, not on its internal modules
- `no_nested_types`: types may not be declared inside another type or function
- `no_production_depends_on_test`
- `forbidden_dependencies`
- `max_types_per_package`
- `max_types_per_file`
- `max_lines_per_file`
- `max_function_lines`
- `max_nesting_depth`
- `max_cyclomatic_complexity`

Each rule has `severity: error|warn|off` and path excludes. If a rule omits severity, it inherits the top-level severity. The default top-level severity is `warn`.

## Polyglot rule overrides

A repo has one config file. Top-level `rules` are the default policy. `overrides` replace selected rule values for matching languages and/or paths.

```yaml
rules:
  max_package_width: 8
  max_types_per_package: 12
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
      max_types_per_package: 15
  - languages: [java]
    paths: ["backend/**"]
    rules:
      max_package_width: 8
  - paths: ["frontend/src/legacy/**"]
    rules:
      max_package_width: 20
      severity: warn
```

Resolution for each package or type:

1. Start with top-level `rules`.
2. Apply matching overrides from least specific to most specific: language, then path, then language + path.
3. Within the same specificity, later overrides win.
4. Unmentioned keys inherit the current resolved value.

Overrides may also replace `encapsulation.internal_names` and `encapsulation.public_entries`.

Packages are language-scoped. A Java package uses the Java-resolved limits. A TypeScript directory uses the TypeScript-resolved limits. Type-level rules such as `max_injected_dependencies` and `no_nested_types` resolve against the type’s language and file path.

`init` writes only top-level defaults. It adds commented override examples when it detects more than one language.

Language visibility stays out of scope. Compilers already reject illegal access such as Java package-private types, C++ `private` members, and unexported symbols where the language actually hides them. archMonitor does not reimplement those checks.

`no_internal_imports` is architectural encapsulation, which those compilers generally do not enforce. TypeScript, JavaScript, and Python allow importing any internal module. Java allows importing a `public` type from an `internal` package unless JPMS `exports` is used. C/C++ allow including any reachable header.

Frontends emit paths and module names only. Core classifies a unit as public or internal from `encapsulation` config. Frontends do not hard-code `internal` or `impl`.

Public entry points and internal names are configurable. Defaults:

- TypeScript/JavaScript public entries: `index.ts`, `index.js`, `index.tsx`
- Python public entries: `__init__.py`
- Java public entries: types in the package root
- C/C++ public entries: headers in `include/` or the package root
- Rust public entries: `lib.rs`, `mod.rs`, and `main.rs`
- Internal directory/file names: `internal`, `impl`

Those defaults can be replaced globally, per language, or per path override:

```yaml
encapsulation:
  internal_names: [internal, impl]
  public_entries:
    typescript: [index.ts, index.tsx, api.ts]
    rust: [lib.rs, mod.rs]
overrides:
  - languages: [java]
    encapsulation:
      internal_names: [internal, spi, hidden]
  - paths: ["frontend/**"]
    encapsulation:
      public_entries:
        typescript: [index.ts, public.ts]
```

A name matches a directory or file stem. `internal_names: [detail]` treats `detail/`, `detail.rs`, and `OrderDetail` only if the configured matcher says so; v1 matches path segments and file stems, not arbitrary type-name substrings.

A package with no declared or default entry point is treated as fully public, so `init` does not fail existing layouts.

`no_nested_types` keeps the type graph flat so packages, files, and top-level types stay the architecture units. Languages allow nesting; this rule forbids it as a design constraint.

What counts as nested:

- Java: member classes, inner classes, local classes, anonymous classes, nested interfaces and enums
- TypeScript/JavaScript: classes or interfaces declared inside another class, namespace, or function
- Python: classes declared inside another class or function
- C: nested structs and unions
- C++: nested classes, structs, and unions
- Rust: types declared inside another type, function, or impl block. Nested modules are packages, not nested types.

Config:

```yaml
no_nested_types:
  severity: error
  allow_static_nested: false
  exclude: ["**/*Test.java", "**/*Builder*"]
```

`allow_static_nested` can permit Java/C++ static nested types when a codebase uses them as namespaced helpers. `init` leaves this rule off so existing nested types do not fail the first run.

## Legacy exclusions

Large legacy trees can be excluded without editing a huge inline list.

- `exclude`: glob list in the main config
- `exclude_from`: path to a newline-delimited file such as `archmonitor.exclude`
- each exclude file line is a glob or a concrete path
- blank lines and `#` comments are ignored

A finding in an excluded file is omitted. Package metrics ignore excluded files. This is the migration path for codebases that cannot be brought into compliance at once.

## Language plugins

Built-in plugins, compiled into the binary:

- Java: packages from declarations, `implements`/`extends`, imports, constructor/field injection, nested/local/anonymous types
- TypeScript/TSX: directory packages, interfaces, `implements`, ES imports, constructor injection, nested types
- JavaScript: directory packages, ES/CJS imports, constructor injection, nested types
- Python: directory/module packages, `ABC`/`Protocol`, imports, `__init__` injection, nested types
- C: directory packages, `#include` edges, nested structs/unions, no interface rule
- C++: directory packages by default, namespaces optional; abstract classes as interfaces; `#include` edges; constructor injection; nested types
- Rust: crate/module packages from `Cargo.toml` and `mod` layout; traits as interfaces; `impl Trait for Type` as implementations; `use`/`mod` edges; `new`/`from_*` constructor injection; nested types inside functions or impls

C/C++ include resolution: relative includes first; if `compile_commands.json` exists, use its include paths; otherwise match project headers by suffix.

Rust package resolution follows Cargo workspace members and module files. `crate::`, `super::`, and `self::` paths resolve inside the current crate.

Frontend contract, used by both built-in and external languages:

```rust
trait LanguageFrontend {
    fn id(&self) -> LanguageId;
    fn file_extensions(&self) -> &[&str];
    fn extract(&self, cx: &ExtractContext, files: &[SourceFile]) -> Result<LanguageFacts>;
}
```

- `ExtractContext` contains roots, the discovered file index, and language-neutral path helpers. It does not contain rule config.
- `LanguageFacts` contains resolved packages, types, nesting parents, edges, implementations, and injections, with file/line locations.
- External plugins are executables named `archmonitor-plugin-<lang>` that read the same request as JSON on stdin and write `LanguageFacts` JSON on stdout.

Package units:

- Java: declared package
- TypeScript/JavaScript/Python/C/C++: directory
- Rust: module, with crate roots from `Cargo.toml`

## CLI

- `archmonitor init`
- `archmonitor check [--format text|json|sarif] [--config path]`
- Config discovery looks for `archmonitor.yaml`, then `archmonitor.yml`, then `archmonitor.toml`.
- `archmonitor graph [--format json|dot]`
- `archmonitor rules`
- `archmonitor languages`

Reports include rule id, message, file/line, and the offending package or type.

## Build integrations

All adapters are thin wrappers around `archmonitor check`. They look for the binary on `PATH` or a configured path.

- Shell: document `archmonitor check` and Make/CI snippets
- npm/bun: package `archmonitor` with a `bin` entry; `npx archmonitor check` / `bunx archmonitor check`
- Gradle: plugin `dev.archmonitor` adding `archMonitorCheck`, wired into `check`
- Maven: plugin `archmonitor-maven-plugin` with `check` bound to `verify`
- Bazel: `archmonitor_test` rule that runs the CLI over declared sources
- CMake: `archmonitor_check()` custom target, optionally added to `ALL`
- Cargo: document `archmonitor check` in a workspace alias or `xtask`, and use it for the self-check

Also document GitHub Actions usage via the CLI.

Maven and Bazel are not installed on this machine. Those adapters will still be implemented and covered by fixture files plus unit tests of the wrapper logic. Local end-to-end runs will use Gradle, npm/bun, CMake, and shell. If Maven/Bazel become available during implementation, run those fixtures too.

## Repository layout

- [`Cargo.toml`](/home/miestro/devProjects/archMonitor/Cargo.toml) workspace
- `crates/archmonitor-cli` — wires frontends into core
- `crates/archmonitor-core` — discovery, config, policy, graph, rules, reports
- `crates/archmonitor-plugin-api` — `LanguageFrontend`, facts, JSON protocol
- `crates/extract-common` — tree-sitter helpers for frontends
- `crates/lang-java`, `lang-typescript`, `lang-javascript`, `lang-python`, `lang-c`, `lang-cpp`, `lang-rust`
- `integrations/gradle`, `integrations/maven`, `integrations/npm`, `integrations/bazel`, `integrations/cmake`
- `fixtures/<language>/{pass,fail}` small sample projects
- `docs/getting-started.md`, `docs/configuration.md`, `docs/rules.md`, `docs/languages.md`, `docs/plugin-guide.md`, `docs/integrations/*.md`

## Plugin guide

[`docs/plugin-guide.md`](/home/miestro/devProjects/archMonitor/docs/plugin-guide.md) will show how to add a language without changing the rule engine:

1. Implement `LanguageFrontend` and return resolved `LanguageFacts`
2. Map language concepts onto package / interface / implementation / injection / dependency
3. Ship either an in-tree Rust crate or an external `archmonitor-plugin-<lang>` binary that speaks the same contract
4. Add pass/fail fixtures and a capability matrix entry

Include a worked example for an additional language stub so the contract is executable, not just prose. Rust is a built-in plugin, not the stub.

## Tests and verification

- Rule unit tests on hand-built graphs
- Override resolution tests: global defaults, language overrides, path overrides, and language + path overrides
- Severity inheritance tests: top-level `warn`, per-rule `error`, and override `warn`
- Exclusion tests: inline globs plus a long `exclude_from` file
- Config format tests: YAML primary, TOML accepted, YAML wins if both exist
- Encapsulation config tests: default `internal`/`impl` names, overridden internal names, and language/path public-entry overrides
- Per-language extractor tests for imports, interfaces, injection, and nested types, including Rust
- CLI fixture tests: each language, including Rust, has a passing project and a failing project for the core rules
- Polyglot fixture: one repo where Java fails `max_package_width: 8` and TypeScript passes `max_package_width: 15`
- `init` snapshot tests for detected project types, commented disabled rules, and default `severity: warn`
- Adapter smoke tests: Gradle, npm/bun, CMake, shell invoke `check` and fail on a fixture violation
- Self-check: run archMonitor on its own Rust source with a committed [`archmonitor.yaml`](/home/miestro/devProjects/archMonitor/archmonitor.yaml)

## Out of scope for v1

- Wrapping or delegating to ArchUnit, dependency-cruiser, import-linter, Tach, or similar architecture tools
- Rechecking language visibility already enforced by compilers
- IDE/LSP plugin
- Bytecode or runtime analysis
- Auto-fix
- Hosted dashboard
- Publishing packages to Maven Central, npm, or Bazel Central

Local install for v1 is `cargo build --release` and putting `archmonitor` on `PATH`.

## Implementation order

1. Create the Rust workspace in `/home/miestro/devProjects/archMonitor` and switch the workspace root there. Keep `PLAN.md` as the handoff document.
2. Core graph, YAML/TOML config, CLI, and rule engine.
3. Built-in language frontends and fixtures, including Rust.
4. Extra rules, SARIF/JSON, `init`.
5. Build adapters.
6. Docs and plugin guide.
7. Run the test suite and self-check.