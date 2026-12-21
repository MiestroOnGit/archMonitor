# archMonitor

Architecture fitness checker. It reads source, builds a language-neutral graph of packages, types, implementations, injections, and dependencies, then reports configured architecture rules.

One repository uses one config file. Build tools only invoke `archmonitor check`.

## Install

Download a platform archive from [GitHub Releases](https://github.com/MiestroOnGit/archMonitor/releases): Linux x86_64 or ARM64, macOS Apple Silicon or Intel, and Windows x86_64 or ARM64. Each archive contains `archmonitor` and `cargo-archmonitor`. Verify the download with `SHA256SUMS`.

You can also build from this repository:

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

The release directory contains `archmonitor` and `cargo-archmonitor`. See [Getting started](docs/getting-started.md) for the archive names.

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

The v1 design notes remain in [PLAN.md](PLAN.md).

## License

archMonitor is available under the [MIT License](LICENSE).
