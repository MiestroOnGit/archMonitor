# Configuration

Configure built-in rules in YAML or [TOML](#toml). [Nested configs](#nested-configs) let a module change the project defaults.

## Discovery

`archmonitor check`, `baseline`, and `graph` search from the current directory up to the Git root. The directory with the nearest config becomes the project root. In each directory, archMonitor tries these files in order.

1. `archmonitor.yaml`
2. `archmonitor.yml`
3. `archmonitor.toml`

If both formats exist, YAML wins and archMonitor reports the ignored TOML file. `--config` skips the search and the note. The current directory then becomes the project root, even if the config is elsewhere.

`archmonitor init` writes YAML by default. Use `archmonitor init --format toml` for TOML. It refuses to overwrite any of the three config files.

## Top-level fields

This example checks `src`. Uncomment `exclude_from` if you have an `archmonitor.exclude` file.

```yaml
version: 1
roots: [src]
severity: warn
exclude:
  - "**/node_modules/**"
  - "**/target/**"
  - "**/build/**"
  - "**/dist/**"
  - "**/obj/**"
  - "**/.venv/**"
  - "**/venv/**"
# exclude_from: archmonitor.exclude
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
  # max_types_per_file: 8
  # max_lines_per_file: 400
  # max_function_lines: 80
  # max_nesting_depth: 4
  # max_cyclomatic_complexity: 15
  # package_dependency_direction:
  #   layers: []
```

| Field | What it sets |
| --- | --- |
| `version` | Schema version. Defaults to `1`, the only valid value. |
| `roots` | Source directories. An empty list checks the project root. |
| `severity` | Rule severity. Use `warn` (default), `error`, or `off`. |
| `exclude` | Paths to skip in all checks and package metrics. |
| `exclude_from` | File of additional exclusions, one path or glob per line. |
| `respect_gitignore` | Skip files listed in `.gitignore`. Defaults to `true`. |
| `rules` | Rules for all languages and paths. |
| `overrides` | Changes to rules or encapsulation by language or path. |
| `encapsulation` | Public entry points and internal names for `no_internal_imports`. |
| `scip` | [Indexes](#scip-indexes) for architecture rules, unused code, and test calls. |
| `baseline` | How much [accepted findings](#accept-existing-findings) may grow. |
| `change_check` | How [`check --base`](#check-a-change) handles loosened rules and new ignore comments. |

## Paths and globs

Paths and globs start at the project root or the [nested config](#nested-configs) directory. `src/api`, `./src/api`, and `src/api/` are equivalent. A leading `/` starts an absolute path in `roots`. Globs ignore it.

- `*` matches `/`, so `src/*.java` includes files in subdirectories.
- A path without wildcards includes everything below it.
- In top-level `exclude` and `exclude_from`, plain paths match at any depth. For example, `src/legacy` also excludes `other/src/legacy`.
- For `exclude` on a rule, only a single name like `legacy` matches at any depth without wildcards. In override `paths`, use `**/legacy/**`.

## Validation

archMonitor exits with code `2` for unknown fields or rule IDs, invalid globs, and missing source roots. It also rejects settings a rule cannot use, such as `min` on `max_lines_per_file`.

archMonitor prints a note and continues if it cannot check everything.

- No source files match, or no rules are enabled.
- An override names an unsupported language or a path that matches no file.
- A layer or `forbidden_dependencies` glob matches no package, or `test_paths` matches no file.
- archMonitor cannot read a directory. The note names the directory it skipped.

With `--fail-on warn`, a check that finds no source files exits with code `1`.

## Init defaults

`init` uses `src` when that directory exists. Otherwise it uses the project root (`.`). It sets `severity: warn` and enables the five uncommented rules in the [example](#top-level-fields). Every other built-in rule appears in a comment with its defaults.

## Rule values

Enable a rule with `true`, a limit, or a table. Only rules with `min` or `max` accept numbers. Omitted rules start disabled.

```yaml
rules:
  no_package_cycles: true
  max_package_width: 20
  max_injected_dependencies:
    max: 8
    severity: error
    exclude: ["**/generated/**"]
```

| Table field | What it sets |
| --- | --- |
| `enabled` | Set to `false` to turn the rule off. |
| `severity` | Override the default with `error`, `warn`, or `off`. On a rule, `off` disables it. |
| `exclude` | Paths this rule skips. For dependencies, match the importing file. |
| `min` and `max` | Lower and upper limits. |
| `allow_static_nested` | Allow static nested types in `no_nested_types`. Defaults to `false`. |
| `allow_parent` | Let a package import internal packages directly below it. Defaults to `true` for `no_internal_imports`. |
| `kotlin_internal` | Restrict Kotlin `internal` declarations to their package. Defaults to `false` for `no_internal_imports`. |
| `allow_within` | Let packages in the same internal package import each other. Defaults to `true` for `no_internal_imports`. |
| `skip_comments` | Omit comment-only lines from `max_lines_per_file`. Defaults to `true`. |
| `skip_tests` | Skip test code in `package_dependency_direction`, `forbidden_dependencies`, `no_duplicate_code`, and `no_unused_code`. Defaults to `true`. |
| `indirect` | Follow paths through intermediate packages in `package_dependency_direction` and `independent_packages`, or through headers in `no_private_header_leaks`. |
| `exhaustive` | Require each production package to match a layer. |
| `parents` | Group each immediate child of a listed parent with its descendants in `independent_packages`. |
| `shared` | Allow sibling packages to use these shared packages. |
| `project_prefixes` | Treat these additional prefixes as local in `no_unresolved_project_imports`. |
| `targets` | List each protected package or library with its allowed consumers and optional `include_children`. |
| `ports` | Allow other Go packages to depend on interfaces in these packages. |
| `only` | Restrict Go declarations to `interfaces`, `structs`, or `no_functions`. |
| `rust_crate_items` | Restrict `pub(crate)` items to their declaring module in `no_internal_imports`. |
| `rust_public_signatures` | Report public signatures that expose internal types from another workspace crate. |
| `skip_type_imports` | Omit type-only imports from `no_package_cycles`, `no_file_cycles`, or `no_type_cycles`. Defaults to `false`. |
| `test_paths` | Set globs on `no_production_depends_on_test` to replace the built-in test names for all rules that identify tests. |
| `layers` | Layer order for `package_dependency_direction`. |
| `may_depend_on` | Allowed dependencies by package for `package_dependency_direction`. |
| `forbidden` | Pairs of `from` and either `to` or `external` for `forbidden_dependencies`. Add `indirect: true` to include paths through other packages. |
| `min_tokens` | Shortest block `no_duplicate_code` checks. Defaults to `100` tokens, with a minimum of `20`. |
| `ignore_names` | Let `no_duplicate_code` match blocks with different names and literals. Defaults to `false`. |
| `test_only` | Also report production functions used only by tests in `no_unused_code`. Defaults to `false`. |
| `entry_files` | Required production file globs for `no_unreachable_files`. Every glob must match. |
| `entry_points` | Globs for externally called functions, such as `shop.api.**`. `no_unused_code` matches their full names. |

`weakened_tests` and `missed_edits` only warn. Setting `severity: error` directly on either rule is a config error.

Set an explicit cap for `max_package_fan_in` and `max_go_exported_types`. Other limits inherit their settings or use their defaults.

| Rule | Default |
| --- | --- |
| `min_interface_implementations` | `min: 1` |
| `max_package_width` | `max: 20` |
| `max_package_depth` | `max: 8` |
| `max_injected_dependencies` | `max: 8` |
| `max_package_fan_out` | `max: 12` |
| `max_types_per_package` | `max: 12` |
| `max_types_per_file` | `max: 8` |
| `max_lines_per_file` | `max: 400` |
| `max_function_lines` | `max: 80` |
| `max_nesting_depth` | `max: 4` |
| `max_cyclomatic_complexity` | `max: 15` |

## Overrides

Use `overrides` to change rules for a language, a path, or both.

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
  - languages: [csharp]
    rules:
      max_package_width: 12
  - paths: ["frontend/src/legacy/**"]
    rules:
      max_package_width:
        max: 20
        severity: warn
```

archMonitor applies the top-level rules first, then language overrides, path overrides, and finally overrides matching both.

Within each group, later settings win. Omitted fields keep their values. Here, TypeScript under `frontend/src/legacy` gets a package width of `20` and a limit of `15` types per package.

Setting `severity` on an override affects every enabled rule it matches, even those with their own severity. To change one rule, set `severity` inside it.

A rule set to `false`, `enabled: false`, or `severity: off` stays off until an override or nested config enables it by name. Top-level `severity: off` silences rules that inherit it. Changing `severity` alone makes those rules report again.

| What the rule checks | Which settings apply |
| --- | --- |
| Package | Package language and path. Java packages, C# namespaces, and TypeScript directories each use their own settings. |
| Type, file, or function | File language and path. This includes `max_injected_dependencies`. |
| Dependency | The importing package. |
| Cycle | Sort the group by package name and use the first package with the rule enabled. |

Overrides can also replace `encapsulation.internal_names` and `encapsulation.public_entries`. `init` writes only top-level defaults. If it detects multiple languages, it adds commented override examples.

## Nested configs

Put `archmonitor.yaml`, `archmonitor.yml`, or `archmonitor.toml` in the module directory. List only the settings that differ. Here they apply to `modules/billing` and its subdirectories.

```yaml
# modules/billing/archmonitor.yaml
rules:
  max_types_per_file: 1
  package_dependency_direction:
    layers: [api, domain, db]
```

archMonitor starts at the project root and applies each config on the way to the file. Each config applies its settings first, then its overrides. The closest config wins.

Omitted settings keep their inherited values, including `encapsulation.internal_names`. A list such as `layers` or `forbidden` replaces the inherited list. Use `layers: []` to clear it.

A module can relax or disable inherited rules. Its `severity` applies to every enabled rule and leaves disabled rules off.

Paths and globs start at the module directory. Use `../` to reach another module. A plain package name matches that name at any depth.

```yaml
# modules/billing/archmonitor.yaml
rules:
  forbidden_dependencies:
    forbidden:
      - {from: "**", to: "../legacy/**"}
```

- `exclude` and `exclude_from` add to the root exclusions.
- Only the root config controls `roots`, `respect_gitignore`, `scip`, `baseline`, and `change_check`. archMonitor notes attempts to override them. The baseline stays beside the root config.
- Nested configs still apply with `--config`. By default, archMonitor skips configs matched by `exclude` or `.gitignore`. To skip all nested configs, add `**/archmonitor.yaml`, `**/archmonitor.yml`, and `**/archmonitor.toml` to the root `exclude` list.

Run `archmonitor check` from the project root to apply all configs. Run it inside a module with its own config to check just that module and skip configs above it.

## Encapsulation

`no_internal_imports` checks paths and module names. By default, `internal` and `impl` mark internal directories and files. C# also recognizes `Internal`.

| Language | Default visibility |
| --- | --- |
| TypeScript and JavaScript | Without `package.json` exports, public entries are `index.ts`, `index.js`, and `index.tsx`. |
| Python | The public entry is `__init__.py`. |
| Rust | Public entries are `lib.rs`, `mod.rs`, and `main.rs`. |
| Go | Packages under `x` may import `x/internal`. Packages are otherwise public unless marked internal. |
| Java and C# | A type is internal if a parent directory holds files from the same package or namespace. Other types are public unless marked internal. |
| Kotlin | Packages are public unless marked internal. |
| C and C++ | Headers in the package root or under `include/` are public. Source files are internal. |

In languages that use entry files, a package without a matching file is public unless marked internal.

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

`internal_names` replaces the defaults. Names match whole path segments or file stems. For example, `internal_names: [detail]` matches `detail/` and `detail.rs`. It ignores type names like `OrderDetail`. Set `internal_names: []` to clear the list.

## Build rules

Set `build_rules` in the root config to check declared dependencies even if the source never imports them. These settings apply only to manifests under the configured roots. They use the same severity, exclude patterns, and rule settings as source dependencies. Source overrides and nested configs do not set build policies.

```yaml
build_rules:
  no_package_cycles: true
  max_package_fan_out: 5
  package_dependency_direction:
    layers: [app, domain, storage]
  forbidden_dependencies:
    forbidden:
      - from: domain
        to: storage
      - from: domain
        external: sqlx
```

Name projects by manifest path or package name. For example, `archmonitor allows domain/Cargo.toml storage/Cargo.toml` tests these policies. The checked manifest count appears separately in JSON. `archmonitor graph` lists `build_modules` with each manifest, its source files, and its references. Omitting `build_rules` leaves manifest checks off.

Cargo dependencies resolve by path. A renamed dependency uses its package name, and an inherited path starts at the workspace manifest. Each finding points to the member declaration. Build dependencies count, and development dependencies count only with `forbidden_dependencies.skip_tests: false`. Use `build_configurations` for target tables and name optional dependency features explicitly. The checker reads TOML without running Cargo or expanding feature graphs. It notes unsupported conditions and local targets outside the checked files.

C# projects use the `.csproj` path or project file stem. Two projects with the same namespace stay distinct. A `ProjectReference` counts at its declaration. The source list includes SDK default files and applies `Compile` entries with `Include`, `Remove`, and `Exclude` globs. For example, a named build with `configuration: Release` selects a group with `Condition="'$(Configuration)' == 'Release'"`. Use `platform` and `target_framework` for the corresponding properties. The checker supports simple equality and inequality conditions. Other expressions get a note. The checker reads local XML without running targets or following MSBuild imports.

## Build configurations

A Linux file can import package B while a Windows file imports package A. Those two imports cannot make a cycle. Dependency rules check the whole path or package count in one build at a time.

Set `build_configurations` in the root config to check only the builds you name.

```yaml
build_configurations:
  server:
    goos: linux
    goarch: amd64
    tags: [cloud]
    target_os: linux
    target_arch: x86_64
    features: [db]
    symbols: [RELEASE]
  desktop:
    goos: windows
    goarch: amd64
    target_os: windows
    target_arch: x86_64
    symbols: [DEBUG]
```

- Go combines `//go:build` or legacy `// +build` with the file name. Set `goos`, `goarch`, and any extra `tags`.
- Rust checks `cfg` and `cfg_attr` with `cfg` predicates. Set `features`, `target_os`, `target_arch`, `target_env`, and `target_family` as needed. Common operating systems imply a family. Use `symbols` for custom flags.
- C, C++, and C# use `symbols` for conditional directives. Boolean expressions support parentheses, negation, conjunction, and disjunction. C and C++ also support `defined`, `#ifdef`, and `#ifndef`.

Omitted flags are off. A missing target, unsupported expression, or conditional path that cannot be resolved gets a note and contributes no uncertain import. Notes alone never fail a check.

Without named builds, archMonitor tries up to 64 assignments per language family. Beyond that limit it samples complete builds, including individual flags, and notes that other combinations need named builds. Text, JSON (`builds`), and SARIF (`properties.builds`) list matching builds on findings. Metrics still cover the full source.

## SCIP indexes

[Architecture rules](rules.md#scip-and-the-architecture-graph) use SCIP to resolve imports, implementations, and injected types, even with [`no_unused_code`](rules.md#no_unused_code) off. `no_unused_code` uses indexes to identify the function a call reaches. In change checks, `weakened_tests` uses them to distinguish test helpers with the same name.

### Build and refresh indexes

`archmonitor index` can install tools and run build scripts. Run it only in a trusted checkout. This example checks package cycles.

```yaml
rules:
  no_package_cycles: true
scip:
  mode: auto
```

```bash
archmonitor index
archmonitor check
```

`archmonitor index` enables automatic refresh for each build it indexes in this checkout, even after a branch switch. A config alone cannot enable builds. In CI, restore dependencies first and run `archmonitor index` in the same job as `check`.

`index` prints the paths it writes. It exits with code `2` if it cannot build a usable index. In `auto` mode, a partial build succeeds with a note about coverage.

| `scip.mode` | Behavior |
| --- | --- |
| `auto` (default) | Read indexes as needed, including for overrides and nested configs. Use source for gaps. A note reports failed refreshes and missing or unreadable configured indexes. |
| `off` | Use source only, even with `--scip`. The `index` command exits with code `2`. |
| `required` | Exit with code `2` if a named index is missing, an index appears stale, or any checked source file lacks indexed symbols. This applies even with `--fail-on never` or all ten rules off. |

`check` and `baseline` refresh managed indexes when source files, paths, or recognized build manifests and lockfiles change. Rerun `archmonitor index` for new builds, toolchain changes, or dependency changes outside the checkout.

archMonitor stores tools and indexes under `archmonitor/scip`. It looks for the cache in `XDG_CACHE_HOME`, `LOCALAPPDATA`, and `~/.cache`, in that order.

### Use existing indexes

If your build produces indexes, list their paths relative to the project root.

```yaml
scip:
  indexes: ["build/index.scip"]
```

Use `--scip <file>` with `check`, `baseline`, `graph`, or `allows`. Repeat the flag for each index. Paths start at the current directory. When indexing is active, a missing or unreadable command-line index causes exit code `2`, even in `auto` mode. Without managed or named indexes, archMonitor looks for `index.scip` in the project root.

Build external indexes from the revision you check. archMonitor can spot some stale declarations but tracks build inputs only for managed indexes.

`graph` and `allows` read indexes even with all rules off. They require matching receipts, inputs, and contents for managed indexes. Neither command runs an indexer. Both send notes to standard error.

### Check coverage and links

An indexed file can still lack a link for an import. `archmonitor check --verbose` lists lookups and accepted links by revision, language, and kind. It gives examples of missing or rejected links and counts optional misses separately.

Add `--require-scip-links` to `check` or `baseline` to require file coverage and the supported local links active rules need. A missing link in a chain of aliases can fail the check.

- Exact answers from source, external packages, and unsupported syntax need no links.
- If `no_package_cycles` skips a type-only import under `skip_type_imports`, only another active rule can require that link.
- A missing required link causes exit code `2` even with `--fail-on never`. A failed run writes no baseline. The flag conflicts with `scip.mode: off`.

### Compare revisions

`check --base` checks file coverage in the current checkout. archMonitor keeps the current and previous complete managed builds. It resolves each revision separately and never runs an indexer in the base checkout.

- If only one index resolves an unchanged call, both revisions use source for that call. Other calls keep their links.
- When a build appears in only one revision, matching builds keep their links if they share no checked files with an unmatched build.
- Without a matching pair, direct module links still work when both revisions agree on the endpoints, build inputs, and possible targets. Type and usage links then require unchanged sources.

For [separate CI jobs](ci.md#scip-in-change-checks), run `archmonitor index --export ../base-scip` at the merge base. Restore the trusted export beside the current checkout. Then run `archmonitor index` followed by `archmonitor check --base main --base-scip ../base-scip --verbose`.

`--base-scip` requires managed indexes. Use raw `--scip` files or configured indexes separately. The check exits with code `2` if the snapshot is missing, damaged, or mismatched, or if the revisions share no independent build.

## Legacy exclusions

Top-level exclusions skip files in all checks and package metrics.

```yaml
exclude:
  - "**/node_modules/**"
  - "**/target/**"
  - "**/generated/**"
```

Setting `exclude` replaces the defaults. Repeat the patterns you need, or use `exclude: []` to clear them all. The defaults are `**/node_modules/**`, `**/target/**`, `**/build/**`, `**/dist/**`, `**/obj/**`, `**/.venv/**`, and `**/venv/**`.

Use `exclude_from` to add paths from a file.

```yaml
exclude_from: archmonitor.exclude
```

Put one path or glob per line. Blank lines and lines starting with `#` are ignored. `init` creates `archmonitor.exclude` if missing. archMonitor looks beside the config first, then in the project root. A missing file is an error.

Set `exclude` on one rule to skip matching files for that rule alone. Other rules still check them unless a top-level exclusion also matches.

### Ignored files and links

By default, archMonitor reads each `.gitignore` up to the Git root, or the project root outside a repository. It skips global ignore files and symlinked `.gitignore` files. Git patterns treat braces literally. In `exclude`, `src/{gen,tmp}` matches both directories. Set `respect_gitignore: false` to check ignored files.

archMonitor checks file symlinks unless it already checks the target. It skips directory symlinks except in a source root path. With `roots: [src]`, it follows symlinks at `src` or above it and uses the `.gitignore` files at the target.

### See what is excluded

`archmonitor check --verbose` lists skipped directories and individual source files matched by exclusions such as `**/*.generated.ts`.

```text
note excluded_directory build
note excluded_file src/api/client.generated.ts
```

In JSON, `directories_excluded` counts skipped directories. `files_excluded` counts individual files in supported languages. Neither includes paths skipped by `.gitignore` or the contents of excluded directories, which archMonitor never reads.

The default patterns can skip your own code, such as a Python package named `build`. The report tells you how much they skipped.

```text
note the default excludes left out 2 directories; list them with --verbose
```

An explicit source root is an exception. With `roots: [build]`, archMonitor scans `build` but excludes its source files individually. The note counts them too.

```text
note the default excludes left out 1 directory and 2 source file(s); list them with --verbose
```

Setting `exclude` explicitly removes this note.

## Editor completion

YAML and TOML share a JSON Schema. `init` adds a schema comment for your editor. The YAML language server reads the `$schema` setting.

```yaml
# yaml-language-server: $schema=https://miestroongit.github.io/archMonitor/assets/archmonitor.schema.json
```

For Taplo, used by Even Better TOML, put the schema comment at the top of the TOML file.

```toml
#:schema https://miestroongit.github.io/archMonitor/assets/archmonitor.schema.json
```

`archmonitor schema` prints the schema for the installed version.

## Accept existing findings

Use a baseline to accept current findings and keep checking for new ones.

```bash
archmonitor baseline
archmonitor check
archmonitor check --no-baseline
```

`archmonitor baseline` writes `archmonitor.baseline.json` beside the config. Other configs get their own files, so `strict.yaml` uses `strict.baseline.json`. Commit the baseline.

`check` counts accepted findings in the summary but omits them from the report and exit code. Use `--no-baseline` to see them. When the check reports fixes, run `archmonitor baseline` again to drop those entries.

### What counts as the same finding

Line numbers can change. An extra finding of the same kind in the same place counts as new.

archMonitor distinguishes functions by name and enclosing class or function. For JavaScript callbacks, it also uses the call and label, as in `it('adds', …)`. Overloads, methods in unnamed classes inside one function, and unlabeled callbacks like `each(…)` can share values. Renaming a class or label can transfer the old record to the new name.

The baseline records every dependency in a group of packages linked by cycles. If the group gains dependencies, the report shows the shortest cycle and lists all new dependencies, even those outside that cycle.

### How much a finding can grow

For rules with limits, the baseline records the measured value. The default allowance is 10%, so a function accepted at 100 lines can grow to 110. Beyond that, the check reports the finding again.

```text
error max_function_lines src/load.py:1 function load has 131 line(s); maximum is 80, and the baseline accepted 100
```

archMonitor rounds the allowance down, so a nesting depth of 5 cannot grow to 6. Small increases count toward the same limit.

Set `baseline.growth` in the root config to a whole percentage, `0` for no increase, or `any` for unlimited growth.

```yaml
baseline:
  growth: 25
```

- With `check --base`, an improved value in the base becomes the new limit unless `growth` is `any`. If a function shrank from 100 lines to 90, it must stay at 90 or fewer.
- Rerunning `archmonitor baseline` keeps the old value for increases within the allowance. It records improvements and increases beyond the allowance at their current values. To reset all values, delete the baseline before regenerating it.
- Baselines from 0.6.0 and earlier lack measurements. A note counts findings that can grow freely until you regenerate the file. Version 0.6.0 cannot read newer baselines.

## Suppress one finding

List rule IDs separated by commas. Give a reason after `--`.

```ts
// archmonitor:ignore no_nested_types -- mirrors the wire format
// archmonitor:ignore-file max_lines_per_file -- generated table
```

- An inline `archmonitor:ignore` covers its own line. On a line by itself, it covers the next item. Comments, decorators, and attributes can go between them. A blank line breaks the match.
- `archmonitor:ignore-file` covers the whole file. For a package finding with no line number, put it in any file in the package or use an [override](#overrides).
- For `no_package_cycles`, a comment on an import accepts that dependency between packages. The check still reports cycles that do not need it.

archMonitor reports comments with an unknown rule or no reason. They suppress nothing. A note lists comments that match no finding.

## Check a change

A change can hide new findings by editing the rules, updating the baseline, or adding ignore comments. Use `--base` to check the change against both the original and current rules.

```bash
archmonitor check --base origin/main
```

The check runs `git` to find the merge base of the current branch and `origin/main`. You can specify any branch, tag, or commit. It includes uncommitted files and leaves the working tree and Git index untouched.

### What is reported

- New findings, including previously fixed findings that return.
- Findings that exceed the allowance in [`baseline.growth`](#accept-existing-findings), 10% by default. The base commit sets the allowance. It applies to the recorded baseline value or, if missing, the value measured at that commit.

The summary counts existing findings. Two optional rules can warn without failing the check. [`weakened_tests`](rules.md#weakened_tests) flags tests that check less than before. [`missed_edits`](rules.md#missed_edits) flags files usually edited together when one is missing from the change.

### Loosened rules

The report explains which config change, baseline update, or ignore comment hid a new finding or lowered its severity.

```text
error max_function_lines src/load.py:1 function load has 31 line(s); maximum is 10; the changed config accepts it
  fix: Take back what this change does to the config or the baseline.
error max_function_lines src/save.py:1 function save has 40 line(s); maximum is 10; the changed baseline accepts it
  fix: Take back what this change does to the config or the baseline.
error max_function_lines src/send.py:2 function send has 25 line(s); maximum is 10; a new comment accepts it
  fix: Remove the new ignore comment.
```

A config change that hides no new finding gets a note. A comment can accept a finding already present in the base. When a project or source root moves, the old rules follow it. A file moved on its own uses the settings at its new path.

### Allow it

Hidden findings follow the usual `--fail-on` setting. After review, accept them for one run with `--allow-loosened`.

```bash
archmonitor check --base origin/main --allow-loosened
```

The report lists these findings as `allowed` and omits them from the exit code. Other findings still count. If the new rules lower an error to a warning, `--fail-on warn` can still fail the check.

To allow these exceptions on every change, set either or both options to `report` in the root config.

```yaml
change_check:
  loosened_rules: report    # changed configs and baselines
  ignore_comments: report   # new archmonitor:ignore comments
```

Both default to `fail`. The check reads these options from the base, so changes take effect after the merge.

### In CI

Fetch the branch history so Git can find the merge base. See [GitHub Actions](integrations/github-actions.md#check-only-what-a-pull-request-changes).

Protect the main branch and require review of the workflow, configs, and baseline. A change can edit any of them.

### Limits

- A file keeps its findings when Git detects a rename. A package keeps them when most of its files move with it. Findings on renamed types or functions count as new.
- Both revisions use ignored files the check needs, such as generated `tsconfig.json` or `compile_commands.json` files. An ignored baseline applies only to the current checkout.
- By default, adding a file to `.gitignore` skips it even if Git tracks it.
- If a change adds a config below the original project root, the check still covers the original project and prints a note.
- The base omits submodules, so their findings count as new. Exclude them to avoid this.
- archMonitor runs two checks, one per revision. If the rules changed, it checks both revisions under both configs for a total of four.

## TOML

Run `archmonitor init --format toml` for TOML. Field names and validation match YAML. Here, Python files under `src/scripts` get an 800-line limit. Other files get 400.

```toml
version = 1
roots = ["src"]
severity = "warn"
exclude = ["**/target/**"]

[rules]
max_package_width = 20
no_package_cycles = true
max_lines_per_file = { max = 400, severity = "error" }

[rules.package_dependency_direction]
layers = ["ui", "service", "db"]

[[rules.forbidden_dependencies.forbidden]]
from = "**/api/**"
to = "**/db/**"

[[overrides]]
languages = ["python"]
paths = ["src/scripts/**"]
rules = { max_lines_per_file = 800 }

[encapsulation]
internal_names = ["internal", "impl"]
```
