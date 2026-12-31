# Getting started

archMonitor is an architecture fitness checker. It reads source, builds a language-neutral graph of packages, types, implementations, injections, and dependencies, then reports configured architecture rule results.

A repository has one config file, and a module can [adjust it](configuration.md#nested-configs) with its own. Build tools only invoke the CLI.

## Install from a release

```bash
curl -fsSL https://raw.githubusercontent.com/MiestroOnGit/archMonitor/main/install.sh | sh
```

The script checks the archive against `SHA256SUMS` and installs into `~/.local/bin`. It reads three variables:

| Variable | Meaning |
| --- | --- |
| `ARCHMONITOR_VERSION` | Release to install: a version such as `0.9.0`, `nightly`, or `latest` (default). |
| `ARCHMONITOR_INSTALL_DIR` | Directory for the binaries. |
| `ARCHMONITOR_RELEASES` | Address of the releases, for a mirror. Default is `https://github.com/MiestroOnGit/archMonitor/releases`. |

`nightly` is rebuilt from `main` once a night when something changed.

To install by hand:

Download the archive for your platform from [GitHub Releases](https://github.com/MiestroOnGit/archMonitor/releases), check it against `SHA256SUMS`, extract it, and put the binaries on `PATH`.

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `archmonitor-linux-x86_64.tar.gz` |
| Linux ARM64 | `archmonitor-linux-aarch64.tar.gz` |
| macOS Apple Silicon | `archmonitor-macos-aarch64.tar.gz` |
| macOS Intel | `archmonitor-macos-x86_64.tar.gz` |
| Windows x86_64 | `archmonitor-windows-x86_64.zip` |
| Windows ARM64 | `archmonitor-windows-aarch64.zip` |

Each archive contains `archmonitor` and `cargo-archmonitor`, and the licenses of archMonitor and of the crates in it. Windows binaries use the `.exe` suffix.

The Linux binaries are static from version 0.3.0 on and run on any distribution. Version 0.2.0 needs glibc 2.39 or later.

## Install from source

This needs Rust 1.90 or later and a C compiler.

```bash
cargo install --locked --git https://github.com/MiestroOnGit/archMonitor archmonitor-cli
```

From a checkout:

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
archmonitor --help
```

The release directory contains `archmonitor` and `cargo-archmonitor`. Keep `archmonitor` on `PATH` for Gradle, Maven, npm/bun, Bazel, CMake, Cargo, .NET, and shell hooks. See [.NET](integrations/dotnet.md). Adapters also accept `ARCHMONITOR_BIN` or a configured binary path.

## First run

From the project you want to check:

```bash
archmonitor init
archmonitor check
```

`init` detects languages and build files, writes a commented `archmonitor.yaml`, and writes matching Gradle and CMake hooks when those root build files are present. Cargo projects run `cargo archmonitor` or `archmonitor check` after the CLI is installed. .NET projects run `archmonitor check` once the CLI is on `PATH`. Pass `--no-hooks` to write only the config and exclude files. `check` loads config, discovers source, runs the language frontends, evaluates rules, and prints a report.

Config discovery order:

1. `archmonitor.yaml`
2. `archmonitor.yml`
3. `archmonitor.toml`

If both YAML and TOML exist, YAML wins and the run reports the ignored TOML file. A config that `--config` names gets no such note.

## Useful commands

```bash
archmonitor check --format text
archmonitor check --format json
archmonitor check --format sarif
archmonitor check --verbose
archmonitor check --config path/to/archmonitor.yaml
archmonitor check --fail-on warn
archmonitor check --base origin/main
archmonitor check --format sarif --output report.sarif
archmonitor baseline
archmonitor graph --format json
archmonitor graph --format json --tokens
archmonitor graph --format dot
archmonitor rules
archmonitor rules --active
archmonitor allows src/api src/domain
archmonitor agent-setup
archmonitor schema
archmonitor languages
```

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Check completed with no error-severity findings |
| `1` | One or more findings at `severity: error` |
| `2` | Config or tool error, including a missing binary in adapters |

The default top-level severity is `warn`. Warnings appear in the report and leave the exit code at `0` unless a rule or override sets `severity: error`. `--fail-on warn` makes warnings fail too, except those of [`weakened_tests`](rules.md#weakened_tests) and [`missed_edits`](rules.md#missed_edits), and a check in which no source file matched. `--fail-on never` always exits `0` when the check completes.

An existing project rarely starts clean. `archmonitor baseline` accepts the current findings so that only new ones fail. See [Accept existing findings](configuration.md#accept-existing-findings).

## Next steps

- [Configuration](configuration.md)
- [Rules](rules.md)
- [Languages and source-level limits](languages.md)
- [Plugin guide](plugin-guide.md)
- [Integrations](integrations/README.md)
- [CI and releases](ci.md)
