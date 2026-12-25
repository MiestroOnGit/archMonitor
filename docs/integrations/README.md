# Integrations

Every adapter is a thin wrapper around `archmonitor check`. Adapters look for the native binary on `PATH`, in `ARCHMONITOR_BIN`, or at a configured path. Analysis stays in the CLI.

Local install:

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

The release directory contains `archmonitor` and `cargo-archmonitor`.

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
