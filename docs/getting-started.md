# Getting started

Run `archmonitor check` from your project root to find code that breaks your architecture rules.

## Install from a release

The installer checks the archive against `SHA256SUMS` and puts `archmonitor` and `cargo-archmonitor` in `~/.local/bin`. Run it on Linux, macOS, or Windows with Git Bash.

```bash
curl -fsSL https://raw.githubusercontent.com/MiestroOnGit/archMonitor/main/install.sh | sh
```

If the shell cannot find `archmonitor`, update `PATH`.

```bash
export PATH="$HOME/.local/bin:$PATH"
```

## First run

Run `init` once at the project root. If you already have a config, skip to `archmonitor check`.

```bash
archmonitor init
archmonitor check
```

`init` detects languages and build files, writes a commented `archmonitor.yaml`, and creates `archmonitor.exclude` if missing. It sets the source root to `src` if present or `.` otherwise.

- For TOML, run `archmonitor init --format toml`. `init` refuses to overwrite a config.
- If the root has `build.gradle`, `build.gradle.kts`, or `CMakeLists.txt`, `init` adds a build hook. Use `--no-hooks` to skip it.
- Cargo projects can use `cargo archmonitor`. [.NET projects](integrations/dotnet.md) call the CLI directly.

`check` looks for `archmonitor.yaml`, `archmonitor.yml`, then `archmonitor.toml` in each directory up to the Git root. YAML wins if [both formats exist](configuration.md#discovery).

### Read the report

The [five default rules](configuration.md#init-defaults) check package width and depth, cycles, interface implementations, and injected dependencies. You can [override them per module](configuration.md#nested-configs).

A clean run shows the file count.

```text
0 error(s), 0 warning(s) in 12 file(s)
```

A package with 21 files exceeds the default width of 20.

```text
warn max_package_width src/api/One.java package api: package api has width 21 (subpackages + source modules); maximum is 20
```

The default severity is `warn`, so the check passes. To fail the build, set `severity: error` on the rule or at the top of the config.

## Exit codes

A completed check exits `0` unless it meets a condition below. Config or tool errors exit `2` even with `--fail-on never`.

| `archmonitor check` | When it exits `1` |
| --- | --- |
| `--fail-on error` (default) | At least one error finding. |
| `--fail-on warn` | At least one error, warning, or diagnostic. A check with no matching files also fails. |
| `--fail-on never` | Never. |

[`weakened_tests`](rules.md#weakened_tests) and [`missed_edits`](rules.md#missed_edits) never affect the exit code.

Run [`archmonitor baseline`](configuration.md#accept-existing-findings) to accept current findings. Future checks report new findings and growth beyond the allowance.

## Useful commands

| Task | Command |
| --- | --- |
| List all or active rules | `archmonitor rules` or `archmonitor rules --active` |
| Show rules for a directory | `archmonitor rules --active src/api` |
| Check a proposed import | `archmonitor allows src/domain src/api` |
| Compare with the merge base | `archmonitor check --base origin/main` |
| List exclusions, unresolved imports, and index lookups | `archmonitor check --verbose` |
| Use another config | `archmonitor check --config path/to/archmonitor.yaml` |
| Print a report | `archmonitor check --format text` or `archmonitor check --format json` |
| Save SARIF and print text | `archmonitor check --format sarif --output report.sarif` |
| Inspect the graph | `archmonitor graph --format json` or `archmonitor graph --format dot` |
| Include token hashes | `archmonitor graph --format json --tokens` |
| Print the config schema or list languages | `archmonitor schema` or `archmonitor languages` |
| Set up a [coding agent](integrations/coding-agents.md) | `archmonitor agent-setup` or `archmonitor agent-setup --claude-hook` |

Run [`archmonitor index`](configuration.md#scip-indexes) only in a trusted checkout. It can install tools and run build scripts. Later checks can refresh these indexes automatically.

## Install a specific release

Set `ARCHMONITOR_VERSION` on the `sh` command.

```bash
curl -fsSL https://raw.githubusercontent.com/MiestroOnGit/archMonitor/main/install.sh | ARCHMONITOR_VERSION=0.9.0 sh
```

| Variable | Value |
| --- | --- |
| `ARCHMONITOR_VERSION` | `latest` (default), `nightly`, or a version such as `0.9.0`. CI builds `nightly` once a night if `main` changed. |
| `ARCHMONITOR_INSTALL_DIR` | Install directory. Defaults to `~/.local/bin`. |
| `ARCHMONITOR_RELEASES` | Mirror URL. Defaults to `https://github.com/MiestroOnGit/archMonitor/releases`. |

For a manual install, download the archive from [GitHub Releases](https://github.com/MiestroOnGit/archMonitor/releases), check it against `SHA256SUMS`, and extract it. Put `archmonitor` and `cargo-archmonitor` on `PATH`. Both use the `.exe` suffix on Windows.

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `archmonitor-linux-x86_64.tar.gz` |
| Linux ARM64 | `archmonitor-linux-aarch64.tar.gz` |
| macOS Apple Silicon | `archmonitor-macos-aarch64.tar.gz` |
| macOS Intel | `archmonitor-macos-x86_64.tar.gz` |
| Windows x86_64 | `archmonitor-windows-x86_64.zip` |
| Windows ARM64 | `archmonitor-windows-aarch64.zip` |

Archives include the archMonitor and third-party licenses. Linux binaries are statically linked as of 0.3.0. Version 0.2.0 requires glibc 2.39 or later.

## Install from source

You need Rust 1.90 or later and a C compiler. Cargo can install directly from GitHub.

```bash
cargo install --locked --git https://github.com/MiestroOnGit/archMonitor archmonitor-cli
```

From an archMonitor checkout, build both binaries and add them to `PATH`.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
archmonitor --help
```

[Build adapters](integrations/README.md) can also use `ARCHMONITOR_BIN` or a configured binary path.

## Next steps

- [Configuration](configuration.md)
- [Rules](rules.md)
- [Languages and source-level limits](languages.md)
- [Plugin guide](plugin-guide.md)
- [Integrations](integrations/README.md)
- [CI and releases](ci.md)
