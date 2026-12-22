# GitHub Actions

The action installs a release and runs `archmonitor check`. It works on Linux, macOS, and Windows runners.

```yaml
name: architecture
on:
  push:
    branches: [main]
  pull_request:

jobs:
  archmonitor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: MiestroOnGit/archMonitor@v0.4.0
```

| Input | Default | Meaning |
| --- | --- | --- |
| `version` | the tag of the action, otherwise `latest` | Release to install: `0.4.0`, `nightly`, or `latest`. |
| `args` | `check` | Arguments for `archmonitor`, split on spaces and line breaks. Quotes have no meaning. |
| `working-directory` | `.` | Directory to run in. |

Later steps in the job can call `archmonitor` too.

## Show findings on the pull request

```yaml
jobs:
  archmonitor:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - uses: actions/checkout@v4
      - uses: MiestroOnGit/archMonitor@v0.4.0
        with:
          args: check --format sarif --output archmonitor.sarif
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: archmonitor.sarif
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
