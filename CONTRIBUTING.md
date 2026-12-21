# Contributing

You need Rust 1.90 or later and a C compiler.

## Before you open a pull request

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask
```

`cargo xtask` checks this repository with archMonitor itself. It must report no errors and no warnings.

If you changed rules or languages:

- Update `docs/` and `docs-site/content/`. Both describe the same behavior.
- Regenerate the config schema: `cargo run -- schema > docs-site/assets/archmonitor.schema.json`.
- Regenerate the rule examples with `scripts/generate-rule-examples.py` and check them with `scripts/verify-rule-examples.py`.

Add a line to the top section of [CHANGELOG.md](CHANGELOG.md) when users will notice the change.

## Where things are

| Path | Content |
| --- | --- |
| `crates/archmonitor-plugin-api` | Types shared by core and the language frontends |
| `crates/extract-common` | Parsing and metrics shared by the frontends |
| `crates/lang-*` | One frontend per language |
| `crates/archmonitor-core` | Config, graph, rules, and reports |
| `crates/archmonitor-cli` | The command line |
| `integrations/` | Build tool adapters |

To add a language, see the [plugin guide](docs/plugin-guide.md). For releases, see [CI and releases](docs/ci.md).
