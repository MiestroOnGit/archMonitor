# Integrations

Build tools run `archmonitor check` and use its [exit code](../getting-started.md#exit-codes) to pass or fail the build.

## Install the CLI

[Install a release](../getting-started.md) or build both `archmonitor` and `cargo-archmonitor` from an archMonitor checkout.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

Most adapters also accept `ARCHMONITOR_BIN` or a path in the build config.

## Choose a build tool

- [Shell, Make, and CI](shell.md)
- [npm and bun](npm.md)
- [Gradle](gradle.md)
- [Maven](maven.md)
- [Bazel](bazel.md)
- [CMake](cmake.md)
- [Cargo](cargo.md)
- [.NET](dotnet.md)
- [GitHub Actions](github-actions.md)
- [Coding agents](coding-agents.md)
