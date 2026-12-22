# archMonitor

Architecture fitness checker. It reads source, builds a language-neutral graph of packages, types, implementations, injections, and dependencies, then reports configured architecture rules.

A repository has one config file, and a module can [adjust it](docs/configuration.md#nested-configs) with its own. Build tools only invoke `archmonitor check`.

## Install

Linux, macOS, and Git Bash on Windows:

```bash
curl -fsSL https://raw.githubusercontent.com/MiestroOnGit/archMonitor/main/install.sh | sh
```

The script picks the archive for your platform, checks it against `SHA256SUMS`, and puts `archmonitor` and `cargo-archmonitor` in `~/.local/bin`. Or build with Cargo:

```bash
cargo install --locked --git https://github.com/MiestroOnGit/archMonitor archmonitor-cli
```

In GitHub Actions, add one step:

```yaml
- uses: MiestroOnGit/archMonitor@v0.4.0
```

See [Getting started](docs/getting-started.md) for versions, other directories, and the archives.

## First run

```bash
archmonitor init
archmonitor check
```

`init` writes Gradle and CMake hooks when those build files are at the project root. Cargo projects run `cargo archmonitor` after the CLI is installed. This repository also supports `cargo archmonitor` and `cargo xtask` for the self-check.

Exit `0` means the check completed without error-severity findings. Exit `1` means architecture violations. Exit `2` means a config or tool error.

## Docs

The HTML documentation site is published at [https://miestroongit.github.io/archMonitor/](https://miestroongit.github.io/archMonitor/). Source lives in [`docs-site/`](docs-site/README.md) on `main`. A merge to `main` that changes `docs-site/` publishes `gh-pages`.

- [Getting started](docs/getting-started.md)
- [Configuration](docs/configuration.md)
- [Rules](docs/rules.md)
- [Languages](docs/languages.md)
- [Plugin guide](docs/plugin-guide.md)
- [Integrations](docs/integrations/README.md)
- [CI and releases](docs/ci.md)
- [Changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)

## License

archMonitor is available under the [MIT License](LICENSE).
