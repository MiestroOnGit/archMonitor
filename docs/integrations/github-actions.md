# GitHub Actions

GitHub Actions runs the CLI directly. The workflow builds or installs `archmonitor`, puts it on `PATH`, then runs `archmonitor check`.

v1 does not publish a dedicated Action. Use a normal job step.

## Check after a local release build

```yaml
name: architecture
on:
  push:
  pull_request:

jobs:
  archmonitor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - name: Build archMonitor
        run: cargo build --release
        working-directory: path/to/archMonitor
      - name: Architecture check
        run: |
          export PATH="$GITHUB_WORKSPACE/path/to/archMonitor/target/release:$PATH"
          archmonitor check
```

If the repository being checked is archMonitor itself:

```yaml
      - name: Build archMonitor
        run: cargo build --release
      - name: Architecture check
        run: |
          export PATH="$PWD/target/release:$PATH"
          archmonitor check
```

## Preinstalled binary

```yaml
      - name: Architecture check
        run: archmonitor check --format sarif
        env:
          ARCHMONITOR_BIN: /usr/local/bin/archmonitor
```

When `ARCHMONITOR_BIN` is unset, the CLI on `PATH` is enough.

## Make target

```yaml
      - name: Architecture check
        run: make archmonitor
```

See [shell.md](shell.md) for the Make snippet.
