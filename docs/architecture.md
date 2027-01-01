# How archMonitor checks a project

In [`fixtures/stub/fail`](../fixtures/stub/fail), `archmonitor check` exits `1`. The `src/wide` package has four files, and the [config](../fixtures/stub/fail/archmonitor.yaml) allows two. In an unchanged checkout, `archmonitor check --base HEAD` exits `0`. The package was already that wide at `HEAD`.

## Where a finding comes from

The [build adapters](../integrations), [Cargo subcommand](../crates/archmonitor-cli/src/bin/cargo-archmonitor.rs), and [GitHub Action](../action.yml) launch the same CLI. [`main.rs`](../crates/archmonitor-cli/src/main.rs) parses the command and runs it in a Rayon worker pool. The CLI passes the language frontends to [`CheckFacade`](../crates/archmonitor-core/src/facade.rs). The source, graph, and report stay in memory for the run.

```mermaid
sequenceDiagram
    box rgba(55,135,204,0.12) CLI
        participant C as CheckArgs
    end
    box rgba(33,160,115,0.12) core
        participant F as CheckFacade
        participant R as RuleEngine
    end
    box rgba(175,125,45,0.12) frontend
        participant L as LanguageFrontend
    end
    C->>F: check(options)
    F->>F: Load config and find files
    loop Each language with files
        F->>L: extract or extract_with_links
        break Extraction failed
            L-->>F: FrontendError
            F-->>C: FacadeError
            Note over C: CLI exits 2
        end
        L-->>F: LanguageFacts
    end
    F->>F: Merge facts and add metrics
    F->>F: Mark ignored imports
    F->>R: evaluate(graph, policies)
    R-->>F: Findings
    F->>F: Apply ignore comments
    F-->>C: CheckReport
    C->>C: Apply optional baseline
    C->>C: Print and set exit code
```

In the fixture, [`StubFrontend`](../crates/lang-stub/src/lib.rs) groups files by directory. [`MaxPackageWidth`](../crates/archmonitor-core/src/rules/max_package_width.rs) adds the number of child packages to the file count in the fullest directory. The config sets `severity: error`, so the finding fails the check.

### Which files count

[`check_options`](../crates/archmonitor-cli/src/check.rs) calls [`find_project_root`](../crates/archmonitor-core/src/config/mod.rs) to find the nearest config. It checks each directory from the current one up to and including the Git root, in this order.

1. `archmonitor.yaml`
2. `archmonitor.yml`
3. `archmonitor.toml`

With `--config`, the current directory stays the project root. `load_config` rejects unknown rules and settings a rule does not support.

[`Code::discover`](../crates/archmonitor-core/src/facade/moves.rs) calls [`discover_with_configs_of`](../crates/archmonitor-core/src/discovery.rs) to walk the roots, apply exclusions, and load nested configs parent first. By default, it skips files in `.gitignore` before counting exclusions. A nested config can exclude more files. It cannot restore files or add a source root.

[`assign_language`](../crates/archmonitor-core/src/discovery/language.rs) picks one frontend per file by extension. For example, a `.cpp` file that survives exclusions switches `.h` files to C++. Files without a frontend drop out. If the walk skips a directory it cannot read, the report includes a note. A missing root or an unreadable source file stops a plain check.

### What the frontends know

[`LanguageFrontend::extract`](../crates/archmonitor-plugin-api/src/frontend.rs) receives the files for one language. Its [`ExtractContext`](../crates/archmonitor-plugin-api/src/context.rs) includes all discovered source files and no rule settings. The built-ins except Stub use [`run_frontend_pipeline`](../crates/extract-common/src/pipeline.rs) to parse batches with Tree-sitter, collect declarations, and resolve references. A recovered tree can produce both facts and diagnostics.

[`registry::frontends`](../crates/archmonitor-cli/src/registry.rs) also finds `archmonitor-plugin-<lang>` executables on `PATH`. The [plugin client](../crates/archmonitor-cli/src/plugin/mod.rs) first sends an empty file list to learn the language and extensions. If that request fails, the CLI warns and skips the plugin. The extraction request includes the full context. If extraction fails, the check stops.

When [SCIP indexes](configuration.md#scip-indexes) supply links, [`Extraction::read`](../crates/archmonitor-core/src/facade/evidence.rs) calls `extract_with_links`. In `auto` mode, a missing configured index adds a note and the check uses source where needed. An unreadable `--scip` file stops a check that tries to use it. `required` demands full coverage. `off` ignores indexes.

[`merge_graph`](../crates/archmonitor-core/src/graph.rs) combines [`LanguageFacts`](../crates/archmonitor-plugin-api/src/facts/mod.rs) into one `ArchGraph`. It merges packages by ID, links supertypes, and fills in child packages. Core adds file metrics. The graph keeps unresolved imports separate from dependency edges. A missing edge can hide a cycle, but [`forbidden_dependencies`](../crates/archmonitor-core/src/rules/forbidden_dependencies.rs) can still match the name against an `external` pattern.

### Which rules apply

[`PolicyIndex`](../crates/archmonitor-core/src/policy.rs) starts with all rules off. It caches one policy per combination of matching overrides. For each config, it applies the config settings first, then [orders the overrides](../crates/archmonitor-core/src/policy_paths.rs) by language, path, and finally both. At equal specificity, later entries win for the settings they supply. Nested configs repeat the process from parent to child.

[`RuleEngine::evaluate`](../crates/archmonitor-core/src/rules/mod.rs) runs each registered rule and drops findings with severity `off`. Each rule selects a policy for the item it checks. For example, [`import_rule`](../crates/archmonitor-core/src/rules/support.rs) reads the importing package's policy and checks the importing file against that rule's exclusions. Other rules still see the file.

Two rules ask frontends for more data after extraction. External plugins use the [trait defaults](../crates/archmonitor-plugin-api/src/frontend.rs).

- `no_duplicate_code` compares [tokens](../crates/archmonitor-core/src/graph/tokens.rs) and skips files from frontends that supply none.
- [`no_unused_code`](../crates/archmonitor-core/src/graph/usage/mod.rs) compares declarations with possible uses across files. Without [usage data](../crates/archmonitor-core/src/graph/usage/extract.rs), it skips that language's functions and treats every word in its files as a possible use.

### What reaches the caller

`CheckFacade::judge` reads [ignore comments](../crates/archmonitor-core/src/suppressions.rs) before evaluation so cycle and forbidden path searches can skip accepted imports. After evaluation it removes accepted findings. An invalid comment adds a diagnostic.

For a plain check, [`CheckArgs::check`](../crates/archmonitor-cli/src/check.rs) applies the saved [baseline](../crates/archmonitor-core/src/baseline.rs) unless you pass `--no-baseline`. A malformed baseline stops a check that loads it. Library callers get the report from `CheckFacade::check` before this step.

`archmonitor baseline` writes `archmonitor.baseline.json` beside `archmonitor.yaml`, replacing a baseline it cannot parse. It records counts and measurements. [`FindingKey`](../crates/archmonitor-core/src/baseline/key.rs) ignores line numbers, so moving a function down a page preserves the match. An extra occurrence or growth beyond the allowance can still fail the check.

[`render_report`](../crates/archmonitor-core/src/report/mod.rs) produces text, JSON, or SARIF. With `--output` the CLI saves that format and prints text to stdout. [`CheckArgs::exit_code`](../crates/archmonitor-cli/src/check.rs) returns `0` unless a completed check meets one of these conditions.

| `--fail-on` | When a completed check exits `1` |
| --- | --- |
| `error` (default) | At least one error finding. |
| `warn` | A finding other than `weakened_tests` or `missed_edits`, a diagnostic, or no files checked. |
| `never` | Never. |

Notes and unresolved imports alone do not fail a check. If the CLI cannot load the config, extract facts, or write the report, it prints the error to stderr and exits `2` even with `--fail-on never`.

## What changes with `check --base`

In [`a_raised_limit_hides_nothing`](../crates/archmonitor-cli/tests/check_base.rs), a change lengthens `load` and raises `max_function_lines` enough to pass. The old limit still catches the longer function. `check --base main` prints “the changed config accepts it” and exits `1`.

```mermaid
sequenceDiagram
    box rgba(55,135,204,0.12) CLI
        participant C as check.rs
        participant O as OldVersion
    end
    box rgba(33,160,115,0.12) core
        participant F as CheckFacade
        participant P as Comparison
    end
    C->>O: unpack(options, commit)
    O->>O: Find merge base with HEAD
    alt Git cannot find a common commit
        O-->>C: Error with fetch instructions
        Note over C: CLI exits 2
    else Git can unpack the base
        O-->>C: Temporary copy
        C->>F: check_change(options, base)
        opt Settings differ
            F->>P: Both versions under old rules
        end
        F->>P: Both versions under current rules
        P-->>F: New and worse findings
        F->>F: Account for hidden findings
        F-->>C: CheckReport
    end
```

[`OldVersion::unpack`](../crates/archmonitor-cli/src/old_version.rs) copies the merge base into a temporary directory using a separate Git index. The other side is the working tree, including unstaged edits. [`TemporaryDirectory`](../crates/archmonitor-cli/src/temporary.rs) cleans up on drop. Killing the process can leave the copy behind.

The CLI passes [`Base`](../crates/archmonitor-core/src/facade/change.rs) to `CheckFacade::check_change` with the old project and config paths, renames, and Git history. Each comparison applies the same rules to both sides. If the base has no config, both sides use the current config and the report says so. `Comparison::worse` uses the base's growth allowance. [`change/merge.rs`](../crates/archmonitor-core/src/facade/change/merge.rs) matches comments and follows renames.

JSON marks findings hidden by config or baseline changes as `loosened` and those hidden by new ignore comments as `ignored`. Both count by default. The base's `change_check` settings or `--allow-loosened` can move them to `allowed`.

Two rules need the comparison.

- [`weakened_tests`](../crates/archmonitor-core/src/rules/test_code/weakened_tests/mod.rs) loads affected tests and helpers into [SQLite in memory](../crates/queries/src/lib.rs) and runs [`weakened_tests.sql`](../crates/archmonitor-core/src/rules/test_code/weakened_tests/weakened_tests.sql).
- [`missed_edits`](../crates/archmonitor-core/src/rules/missed_edits.rs) reads [Git history](../crates/archmonitor-cli/src/old_version/history.rs) to find files that usually change together.

Both can only warn, including on query or history errors. [Validation](../crates/archmonitor-core/src/config/validate.rs) rejects an explicit `error` severity, and `settle_severities` caps inherited severity at `warn`. A plain check adds a note for each of these rules that is on.

## Other ways into the code

| Command | What runs |
| --- | --- |
| `init` | [`init_project`](../crates/archmonitor-core/src/init.rs) detects languages and builds, writes a new config, and creates a missing `archmonitor.exclude`. It refuses to overwrite a config. Use `--no-hooks` to skip [Gradle and CMake edits](../crates/archmonitor-core/src/init_hooks.rs). A write failure leaves earlier writes in place. |
| `index` | [`index::run`](../crates/archmonitor-cli/src/index/mod.rs) can install tools and run builds. Use a trusted checkout. Later checks can refresh the indexes. `graph` and `allows` only read them. |
| `graph` | [`GraphSnapshot`](../crates/archmonitor-core/src/facade/snapshot.rs) shows JSON facts, including tests where available and token hashes with `--tokens`. DOT shows package dependencies. Neither format runs rules. |
| `rules`, `schema`, `languages` | [`run_command`](../crates/archmonitor-cli/src/main.rs) lists built-in rules, prints the config schema, or lists frontends including broken plugins. [`rules --active`](../crates/archmonitor-core/src/facade/active.rs) builds the graph and shows root settings or the policy for a path. |
| `allows` | [`CheckFacade::allows`](../crates/archmonitor-core/src/facade/question.rs) evaluates the graph with and without a proposed import. For packages it tries production files, or all files if there are only tests. Even a warning means `no` and exit `1`. |
| `agent-setup` | [`SetupArgs::run`](../crates/archmonitor-cli/src/agent/setup.rs) updates a marked section of `AGENTS.md`. With `--claude-hook` it creates `.claude/settings.json` only if missing. |
| `agent-hook` | [`HookArgs::run`](../crates/archmonitor-cli/src/agent/hook.rs) compares against a base and tracks findings in a [temporary session file](../crates/archmonitor-cli/src/agent/hook/reported.rs) when available. |

`agent-hook` exits `0` without errors and requests another attempt with `2` for new errors. It exits `1` if the comparison fails, only repeated errors remain, or a retry with errors lacks session state. An invalid `ARCHMONITOR_PLUGIN_TIMEOUT` exits directly from `registry::frontends` with `2`, bypassing cleanup.

## Where to make changes

| Change | Start here |
| --- | --- |
| Language syntax or resolution | `crates/lang-*/src` and [`extract-common`](../crates/extract-common/src) for shared parsing. See the [plugin guide](plugin-guide.md). Built-ins also need entries in the CLI registry, discovery, and `init.rs`. |
| Rule or setting | [`builtin_rules`](../crates/archmonitor-core/src/rules/mod.rs) registers rules. [`BUILTIN_RULE_IDS`](../crates/archmonitor-core/src/config/mod.rs) and [`rule_fields`](../crates/archmonitor-core/src/config/validate.rs) feed validation and the schema. See `policy.rs` for defaults and [`rules/texts`](../crates/archmonitor-core/src/rules/texts) for summaries and remedies. |
| Finding or output | The rule writes the message. Check `FindingKey` before editing it. Most keys include the message with standalone numbers replaced by `#`. [`report/`](../crates/archmonitor-core/src/report) formats findings. |

[Core tests](../crates/archmonitor-core/tests) exercise the graph and policies. [CLI tests](../crates/archmonitor-cli/tests) run the binary against fixtures and temporary projects. [`cargo xtask`](../xtask/src/main.rs) checks formatting, runs Clippy, and checks this repository with `--fail-on warn`.
