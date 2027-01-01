# archMonitor

archMonitor checks your source code against architecture rules. You can limit package size, forbid dependencies between modules, or catch cycles before you merge.

Set the rules in `archmonitor.yaml` at the root of your repository. A module can [override them](docs/configuration.md#nested-configs) in its own config.

## Install

On Linux, macOS, or Windows with Git Bash, run the installer.

```bash
curl -fsSL https://raw.githubusercontent.com/MiestroOnGit/archMonitor/main/install.sh | sh
```

It verifies the archive against `SHA256SUMS` and installs `archmonitor` and `cargo-archmonitor` in `~/.local/bin`. Add that directory to `PATH` if needed.

Cargo can also install both binaries from source.

```bash
cargo install --locked --git https://github.com/MiestroOnGit/archMonitor archmonitor-cli
```

See [Getting started](docs/getting-started.md) for specific versions, install locations, and manual downloads.

## First run

At the project root, run `init` once. Skip it if you already have a config.

```bash
archmonitor init
archmonitor check
```

`init` adds hooks for Gradle and CMake builds at the root unless you use `--no-hooks`. Cargo projects can run `cargo archmonitor`. In this repository, [`cargo xtask`](docs/integrations/cargo.md#self-check) also runs rustfmt and Clippy.

`check` lists findings and exits `0` for a clean run or warnings, `1` for error findings, and `2` for config or tool errors. [`--fail-on warn`](docs/getting-started.md#exit-codes) also fails on warnings, except those from `weakened_tests` and `missed_edits`.

In GitHub Actions, add this step after checkout.

```yaml
- uses: MiestroOnGit/archMonitor@v0.9.0
```

## Docs

Read the [documentation site](https://archmonitor.miestro.dev/) or the Markdown guides below. GitHub Actions publishes [site changes](docs-site/README.md) from `main`.

- [Getting started](docs/getting-started.md)
- [Configuration](docs/configuration.md)
- [Rules](docs/rules.md)
- [Languages](docs/languages.md)
- [Integrations](docs/integrations/README.md)
- [How archMonitor checks a project](docs/architecture.md)
- [Plugin guide](docs/plugin-guide.md)
- [CI and releases](docs/ci.md)
- [Changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)

## License

archMonitor is available under the [MIT License](LICENSE).
