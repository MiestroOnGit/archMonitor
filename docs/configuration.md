# Configuration

archMonitor reads a declarative config file at the root of a project. [Nested configs](#nested-configs) adjust it for single modules. YAML is the primary format (`archmonitor.yaml` or `archmonitor.yml`). TOML is also accepted (`archmonitor.toml`).

Rules are data. Built-in checks do not require rule code.

## Discovery

`archmonitor check` looks for config in the project root unless `--config` is set:

1. `archmonitor.yaml`
2. `archmonitor.yml`
3. `archmonitor.toml`

Without a config in the current directory, `check`, `baseline`, and `graph` look in each parent directory up to the root of the Git repository. The directory that holds the config is the project root. With `--config`, the current directory is the project root, wherever the config is, and paths in the config are relative to it.

## Top-level fields

```yaml
version: 1
roots: [src]
severity: warn
exclude: ["**/node_modules/**", "**/target/**", "**/build/**", "**/dist/**", "**/obj/**", "**/.venv/**", "**/venv/**"]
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
  # max_types_per_file: 8
  # max_lines_per_file: 400
  # max_function_lines: 80
  # max_nesting_depth: 4
  # max_cyclomatic_complexity: 15
  # package_dependency_direction:
  #   layers: []
```

| Field | Role |
| --- | --- |
| `version` | Config schema version. v1 uses `1`. |
| `roots` | Source roots to walk. Empty means the project root. |
| `severity` | Default severity inherited by rules: `error`, `warn`, or `off`. Default is `warn`. |
| `exclude` | Glob list skipped by discovery and package metrics. |
| `exclude_from` | Newline-delimited exclude file for long legacy path lists. |
| `respect_gitignore` | Skip files that `.gitignore` names. Default is `true`. |
| `rules` | Default policy for every language and path. |
| `overrides` | Language and/or path replacements for selected rules and encapsulation. |
| `encapsulation` | Public entry points and internal names used by `no_internal_imports`. |
| `scip` | [Indexes](#scip-indexes) for architecture rules, unused code and test calls. |

The config is checked before anything runs. An unknown field, an unknown rule id, a setting that a rule does not read, a glob that does not compile, or a root that does not exist is a config error with exit code `2`. A run that finds no source files, or an override for a language that no frontend provides, still completes and prints a note. So does a run that cannot read a directory: the note names the directory, and its files are not checked. With `--fail-on warn`, a run that finds no source files exits with code `1`.

`init` writes every built-in rule. Enabled rules are uncommented. Rules that start off stay commented with their defaults.

Loose defaults written by `init`:

- `max_package_width`: 20
- `max_package_depth`: 8
- `max_injected_dependencies`: 8
- `min_interface_implementations`: 1
- top-level `severity`: `warn`
- `no_package_cycles`: on
- `no_nested_types`: off

## Rule values

A rule entry may be a boolean, a number, or a table:

```yaml
rules:
  no_package_cycles: true
  max_package_width: 20
  max_injected_dependencies:
    max: 8
    severity: error
    exclude: ["**/generated/**"]
```

Table fields:

| Field | Role |
| --- | --- |
| `enabled` | Turn the rule on or off. |
| `severity` | `error`, `warn`, or `off`. Omitted severity inherits the top-level value. `off` turns the rule off, as `enabled: false` does. |
| `exclude` | Path globs skipped by this rule. For a dependency, the importing file counts. |
| `min` / `max` | Numeric thresholds. |
| `allow_static_nested` | Used by `no_nested_types`. |
| `allow_parent` | Used by `no_internal_imports`. Default `true` lets a package import the internal packages right below it. |
| `allow_within` | Used by `no_internal_imports`. Default `true` lets packages inside one internal package import each other. |
| `skip_comments` | Used by `max_lines_per_file`. Default `true` omits comment-only lines. |
| `skip_tests` | Used by `package_dependency_direction`, `forbidden_dependencies`, `no_duplicate_code`, and `no_unused_code`. Default `true` skips test code. |
| `skip_type_imports` | Used by `no_package_cycles`. `true` skips imports that only serve type checks. Default `false`. |
| `test_paths` | Globs of test files, set on `no_production_depends_on_test` for every rule that tells test code apart. They replace the built-in names. |
| `layers` | Ordered layers for `package_dependency_direction`. |
| `may_depend_on` | Explicit allowed edges for `package_dependency_direction`. |
| `forbidden` | `{from, to}` or `{from, external}` pairs for `forbidden_dependencies`. |
| `min_tokens` | Used by `no_duplicate_code`. The shortest block that counts as a copy. Default `100`, at least `20`. |
| `ignore_names` | Used by `no_duplicate_code`. `true` also finds copies with other names and values. Default `false`. |
| `entry_points` | Used by `no_unused_code`. Globs for the full names of functions that code outside the project calls, such as `shop.api.**`. |

Every rule starts disabled. `true`, a number, or a table enables it, unless the table sets `enabled: false`. `severity: off` disables it.

An enabled rule that sets no `min` or `max` gets this one:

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

Top-level `rules` are the default policy. `overrides` replace selected values for matching languages and/or paths.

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

Resolution for each package or type:

1. Start with top-level `rules`.
2. Apply matching overrides from least specific to most specific: language, then path, then language + path.
3. Within the same specificity, later overrides win.
4. Unmentioned keys inherit the current resolved value.

`severity` in an override applies to every rule that is on for the matching code, including rules that set their own severity at the top level. To change one rule, set `severity` in the table of that rule.

It does not turn a rule on. A rule that is off, through `false`, `enabled: false`, or its own `severity: off`, stays off until an override or a nested config names that rule again. Top-level `severity: off` is different: it leaves the rules on and silent, so an override with another `severity` makes them report for its code.

Packages are language-scoped. A Java package uses the Java-resolved limits. A TypeScript directory uses the TypeScript-resolved limits. Type-level rules such as `max_injected_dependencies` resolve against the type’s language and file path.

Overrides may also replace `encapsulation.internal_names` and `encapsulation.public_entries`.

`init` writes only top-level defaults. It adds commented override examples when it detects more than one language.

## Nested configs

A module can keep its own rules beside its code. Put a config in its directory, with the settings that differ:

```yaml
# modules/billing/archmonitor.yaml
rules:
  max_types_per_file: 1
  package_dependency_direction:
    layers: [api, domain, db]
```

A check of the project applies it to `modules/billing` and everything below. It works like an override for that directory:

1. The root config applies first, with all its overrides.
2. Each nested config on the way down to the file applies next, so the one closest to the file wins. Its top-level settings come before its own `overrides`.
3. Unmentioned rules and settings inherit the current resolved value. So does `encapsulation`: a nested config without `internal_names` of its own keeps the names from above. A list such as `layers` or `forbidden` replaces the inherited one. An empty list, as in `layers: []`, clears it.

A nested config can therefore relax a rule of the root config, or turn it off. Its `severity` applies to every rule that is on in the directory, inherited ones included. As in an override, it does not turn on a rule that is off.

Paths and globs are relative to the directory of the nested config. `../` reaches other modules, and a plain name matches a package of that name anywhere:

```yaml
# modules/billing/archmonitor.yaml
rules:
  forbidden_dependencies:
    forbidden:
      - {from: "**", to: "../legacy/**"}
```

`exclude` and `exclude_from` add to the excluded files of the root config. `roots`, `respect_gitignore`, and `scip` apply to the whole project, so a nested config that sets them gets a note. The baseline stays beside the root config.

A nested config that `exclude` or `.gitignore` names does not apply. To turn all of them off, add `**/archmonitor.yaml`, `**/archmonitor.yml`, and `**/archmonitor.toml` to `exclude` in the root config. With `--config`, nested configs still apply.

A check that starts in the directory of a nested config, or below it, uses that config as the root config. It checks this module alone and does not read the configs above it. Run the check from the project root to apply them all.

## Encapsulation

Frontends emit paths and module names. Core classifies a unit as public or internal from `encapsulation` config.

Defaults:

- TypeScript/JavaScript public entries: `index.ts`, `index.js`, `index.tsx`
- Python public entries: `__init__.py`
- Go: `x/internal` is open to packages below `x`, as in Go itself
- Java, C#, Go, Kotlin, and Rust packages are otherwise public unless an internal name marks them
- C/C++: headers are public, source files are not
- Java and C#: a type in a directory below other files of its package or namespace is internal
- Internal directory/file names: `internal`, `impl`, and in C# also `Internal`. Your own `internal_names` replace them.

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

A name matches a path segment or a file stem. `internal_names: [detail]` matches `detail/` and `detail.rs`. It does not match `OrderDetail` as a type-name substring. `internal_names: []` means that no name is internal.

A package with no declared or default entry point is treated as fully public.

## SCIP indexes

[`no_unused_code`](rules.md#no_unused_code) uses an index to tell which function a call reaches. [Eight architecture rules](rules.md#scip-and-the-architecture-graph) use SCIP to resolve imports, implementations and injected types. They work with `no_unused_code` off. In a change check, `weakened_tests` can also use indexes to tell same-named helpers apart.

For example, turn on the cycle check and build indexes in a checkout you trust.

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

`archmonitor index` can install tools and run project build scripts. It enables automatic refresh for the builds it indexes in this checkout, including after a branch switch. A config alone never enables builds. The command exits with code `2` if it cannot generate any usable index. In `auto`, a partial build succeeds with a note about coverage. In CI, restore dependencies first and run `archmonitor index` in the same job as the check.

| `scip.mode` | What happens |
| --- | --- |
| `auto` (default) | Read indexes when a rule needs them, including in an override or a nested config. Where coverage is missing, use the source. |
| `off` | Use only source, even with `--scip`. The `index` command exits with code `2`. |
| `required` | Exit with code `2` if a named index is missing, an index looks stale, or any source file in the check lacks indexed symbols. This also applies with `--fail-on never` and when all ten rules are off. Full coverage does not guarantee a link for every name. |

`check` and `baseline` reuse the indexes. Changes to the source files, their paths, or the build manifests and lockfiles archMonitor reads trigger a refresh. Run `archmonitor index` again for a new build, a toolchain change, or a change to dependencies outside the checkout. The command prints the paths it wrote. Tools and indexes go under `archmonitor/scip` in `XDG_CACHE_HOME`, `LOCALAPPDATA`, or `~/.cache`, in that order.

To find out which links a check used, run `archmonitor check --verbose`. It lists lookups and accepted answers by revision, language and kind, with examples of missing or rejected links. A file can have indexed symbols and still lack the link for an import.

Use `--require-scip-links` on `check` or `baseline` to require file coverage and the supported project-local lookups requested by active rules. For instance, a missing link inside a local alias chain can fail the check. Exact source answers, external packages and unsupported syntax do not need links. The verbose report counts optional misses separately. An import skipped by `no_package_cycles` under `skip_type_imports` needs a link only if another active rule checks it. A missing required answer exits with code `2` even with `--fail-on never`. A failed check writes no baseline. The flag conflicts with `scip.mode: off`.

If your build already writes indexes, name them relative to the project root.

```yaml
scip:
  indexes: ["build/index.scip"]
```

In `auto`, a failed refresh or an unreadable or missing configured index gives a note. Use `--scip <file>` on `check`, `baseline`, `graph` or `allows` to add an index relative to the current directory. Repeat the flag for more files. When indexing is active, an unreadable or missing command-line index exits with code `2`. With no managed or named index, the CLI looks for `index.scip` in the project root.

Build external indexes from the same revision you check. archMonitor can spot declarations that no longer match the source, but an external index has no record of the inputs archMonitor tracks for its own builds.

`graph` and `allows` read available indexes even when no rules are on. They only reuse a managed index if its receipt, inputs and file contents still match. They never run an indexer. Notes go to standard error.

With `check --base`, file coverage applies to the current checkout. archMonitor keeps the current and one previous complete managed build. Each revision resolves its own declarations. If only one index resolves an unchanged call, both sides use source for that call. Other calls keep their links. If a project adds or removes a build, archMonitor keeps the matching builds that share no checked files with an unmatched build. Without a matching pair, a direct module link can still be used when its endpoints, build inputs and possible targets agree. Type and usage links need unchanged sources in that case.

For [separate CI jobs](ci.md#scip-in-change-checks), use `index --export DIR` and `check --base main --base-scip DIR`. This requires managed indexes on the current checkout and an export for the actual merge base. Use raw `--scip` files or named indexes separately. A missing, damaged or mismatched explicit snapshot exits with code `2`. This includes a pair with no independent build in common. The comparison never runs an indexer in the old checkout.

## Legacy exclusions

```yaml
exclude: ["**/node_modules/**", "**/generated/**"]
exclude_from: archmonitor.exclude
```

If `exclude` is not set, discovery uses `**/node_modules/**`, `**/target/**`, `**/build/**`, `**/dist/**`, `**/obj/**`, `**/.venv/**`, and `**/venv/**`. Your own `exclude` list replaces these defaults, so repeat the ones you need. An empty list, `exclude: []`, turns them off. Globs in `exclude_from` are added to the list.

Files that `.gitignore` names are skipped too. Like Git, archMonitor reads each `.gitignore` from the file up to the root of its repository, and none above that. The patterns mean what they mean to Git, so braces in them are plain characters. A glob in `exclude` expands braces: `src/{gen,tmp}` names both directories. A `.gitignore` that is a link does not count, and neither do global ignore files, so every machine checks the same files. Set `respect_gitignore: false` to check ignored files.

A link to a file is checked like the file, unless the file itself is in the project too. Links to directories are not followed. A root is the exception: `roots: [src]` is walked when `src`, or a directory above it, is a link. The `.gitignore` files that count there are those of the directory that the link points to.

`archmonitor.exclude` is a newline-delimited list. Each line is a glob or a concrete path. Blank lines and `#` comments are ignored.

A finding in an excluded file is omitted. Package metrics ignore excluded files.

archMonitor does not read a directory that `exclude` names. `archmonitor check --verbose` lists each of these directories, and each source file that an exclude names on its own, as `**/*.generated.ts` does. A source file is a file that one of the languages reads.

```text
note excluded_directory build
note excluded_file src/api/client.generated.ts
```

The JSON report has their numbers as `directories_excluded` and `files_excluded`. The files in an excluded directory are not counted, because nothing reads them. A directory or file that `.gitignore` names does not count either.

The default excludes can hide code that you want checked, such as a Python package named `build`. When `exclude` is not set and they leave something out, the report says so:

```text
note the default excludes left out 2 directories; list them with --verbose
```

A root is walked even when it lies in one of these directories, as `roots: [build]` does. Each of its source files is then left out, and the note gives their number as well:

```text
note the default excludes left out 1 directory and 2 source file(s); list them with --verbose
```

Set `exclude` to make the choice your own. The note is then gone.

## Editor completion

The config has a JSON Schema. `init` writes this comment, which the YAML language server reads:

```yaml
# yaml-language-server: $schema=https://miestroongit.github.io/archMonitor/assets/archmonitor.schema.json
```

`archmonitor schema` prints the schema of the installed version.

## Accept existing findings

`archmonitor baseline` writes the current findings to `archmonitor.baseline.json` beside the config. Another config has its own baseline: `strict.yaml` uses `strict.baseline.json`. Commit the file. Later checks leave those findings out of the report and the exit code, and count them in the summary line.

```bash
archmonitor baseline
archmonitor check
archmonitor check --no-baseline
```

A finding stays accepted when its line number changes. One more finding of the same kind in the same place is new. Functions of the same name are told apart by the class or function around them, and a JavaScript callback by its call, as in `it('adds', …)`. Functions that share all of that, such as overloads, the methods of two unnamed classes in one function, or callbacks without a label as in `each(…)`, share their recorded values too. A function whose class or label has a new name takes over the recorded value of a function that is gone. When accepted findings are fixed, the check says so, and running `archmonitor baseline` again drops them.

For a rule with a limit, the baseline records the measured value. An accepted finding may get 10% worse than that. Beyond it, the check reports the finding again and names the recorded value:

```text
error max_function_lines src/load.py:1 function load has 131 line(s); maximum is 80, and the baseline accepted 100
```

The allowance is rounded down, so a function that was accepted at a nesting depth of 5 may not reach 6. It always counts from the recorded value, so small steps do not add up. With `check --base`, a value that has become better than the recorded one is the new limit, so it cannot climb back. Writing the baseline again keeps the recorded value of a finding that got worse within the allowance. To accept its current value, delete the file first. A finding beyond the allowance is recorded at its current value. `growth` sets another percentage, `0` allows none, and `any` lets accepted findings grow without a limit:

```yaml
baseline:
  growth: 25
```

Only the config of the project root can set it. A baseline that 0.6.0 or earlier wrote has no values. Its findings may keep growing until `archmonitor baseline` runs again, and a note says how many there are. 0.6.0 does not read the baselines of later versions.

## Suppress one finding

A comment accepts a finding and says why:

```ts
// archmonitor:ignore no_nested_types -- mirrors the wire format
// archmonitor:ignore-file max_lines_per_file -- generated table
```

`archmonitor:ignore` covers its own line, or the item directly below it, without a blank line, when the comment stands alone. Decorators, attributes, and other comments may stand in between. `archmonitor:ignore-file` covers the whole file. For `no_package_cycles`, a comment on an import accepts that dependency between the two packages, and cycles that do not need it are still reported. Separate several rules with commas. The reason after `--` is required: a comment without one, or with an unknown rule, suppresses nothing and is reported. A comment that matches no finding is named in a note.

Findings about a whole package have no line. Use `archmonitor:ignore-file` in any file of the package, or an override.

## Check a change

A baseline and ignore comments help a person adopt the rules. The author of a change, a coding agent for example, can also use them to get a failing check to pass. `--base` compares a change with the code it started from, and judges it by the rules from there:

```bash
archmonitor check --base origin/main
```

The base is the commit in which the current branch left `origin/main`. Any branch, tag, or commit works. The check includes files that are not committed yet, and leaves the working tree and the index alone. Files that Git ignores, such as generated ones, are no part of the change and count for both versions. An ignored baseline is the exception, because it accepts findings. It runs the `git` program.

### What is reported

- A finding that the base does not have.
- A finding that got worse. It may grow by [`baseline.growth`](#accept-existing-findings), 10% unless the base sets something else. The allowance counts from the value in the baseline of the base, or from the value in the base when no baseline has it.

With [`weakened_tests`](rules.md#weakened_tests) on, the check also warns about tests that check less than in the base. With [`missed_edits`](rules.md#missed_edits) on, it warns about files that nearly always change with a file of the change and are not in it. These warnings never fail it.

The summary line counts the findings from before the change. The baseline accepts nothing else here, so a finding that was fixed and comes back is new.

### Loosened rules

When the change edits a config, the check applies the old and the new one. A finding that only the old config or baseline reports is still listed, and says why the plain check does not:

```text
error max_function_lines src/load.py:1 function load has 31 line(s); maximum is 10; the changed config accepts it
  fix: Take back what this change does to the config or the baseline.
error max_function_lines src/save.py:1 function save has 40 line(s); maximum is 10; the changed baseline accepts it
  fix: Take back what this change does to the config or the baseline.
error max_function_lines src/send.py:2 function send has 25 line(s); maximum is 10; a new comment accepts it
  fix: Remove the new ignore comment.
```

A config change that hides no new finding is a note. A comment on a finding that the base has is fine. When a source root or the directory of the project moves, the old rules move with it. A file that moves by itself is judged by the settings of its new place.

### Allow it

All of these fail the check. When the change is right, a person can accept what it hides:

```bash
archmonitor check --base origin/main --allow-loosened
```

The report then lists these findings as `allowed`, and they do not count. New findings that nothing hides still do.

A repository can choose to only list them, for every change:

```yaml
change_check:
  loosened_rules: report    # changed configs and baselines
  ignore_comments: report   # new archmonitor:ignore comments
```

Both are `fail` when not set. The check reads them from the config of the base, so they take effect once they are merged. Only the config of the project root can set them.

### In CI

The job needs the history of the branch. See [GitHub Actions](integrations/github-actions.md#check-only-what-a-pull-request-changes).

A change can also edit the workflow that runs the check. Protect the main branch, and require a review for the workflow, the configs, and the baseline.

### Limits

- A renamed file keeps its findings when Git detects the rename, and so does a package when most of its files moved with it. The findings of a renamed type or function are new.
- Files that Git ignores count as part of both versions, such as a `tsconfig.json` or a `compile_commands.json` that a build writes.
- The rules of the base come from the project that held the code there. When the change adds a config in a directory below it, the check covers that whole project, and a note says so.
- Submodules are not part of the base, so their findings are new. Exclude them.
- A file that a change adds to `.gitignore` is not checked, even when it is committed.
- The check runs twice, or four times when the config changed.

## TOML

The same keys are accepted in TOML:

```toml
version = 1
roots = ["src"]
severity = "warn"
exclude = ["**/target/**"]

[rules]
max_package_width = 20
no_package_cycles = true
```
