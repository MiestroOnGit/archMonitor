# GitHub Actions

The action installs archMonitor on Linux, macOS, or Windows and runs `archmonitor check`. Later steps in the job can use the same binary.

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
      - uses: actions/checkout@v7
      - uses: MiestroOnGit/archMonitor@v0.9.0
```

| Input | Default | Meaning |
| --- | --- | --- |
| `version` | The action tag, the version in `Cargo.toml` for a pinned commit, or `latest` for a branch. | Install `latest`, `nightly`, or a version such as `0.9.0`. |
| `args` | `check` | CLI arguments split on whitespace. Quotes do not protect spaces in paths. |
| `working-directory` | `.` | Directory where the CLI runs. |

## Show findings on the pull request

Save the report as SARIF and upload it even if the check fails.

```yaml
jobs:
  archmonitor:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - uses: actions/checkout@v7
      - uses: MiestroOnGit/archMonitor@v0.9.0
        with:
          args: check --format sarif --output archmonitor.sarif
      - uses: github/codeql-action/upload-sarif@v4
        if: always()
        with:
          sarif_file: archmonitor.sarif
```

## Check only what a pull request changes

Use `--base` with archMonitor 0.7.0 or later. Fetch the full history so Git can find the merge base. Run this job on `pull_request` events, which set `github.base_ref`.

```yaml
jobs:
  archmonitor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - uses: MiestroOnGit/archMonitor@v0.9.0
        with:
          args: check --base origin/${{ github.base_ref }}
```

The check reports new or worse findings. By default, findings hidden by looser rules still count toward the exit code. To let reviewers accept those findings, rerun the workflow on label changes.

```yaml
on:
  pull_request:
    types: [opened, synchronize, reopened, labeled, unlabeled]
```

Replace the `args` line in the job above. Anyone who can add `rules-approved` can accept loosened rules. See [Check a change](../configuration.md#check-a-change).

```yaml
          args: check --base origin/${{ github.base_ref }} ${{ contains(github.event.pull_request.labels.*.name, 'rules-approved') && '--allow-loosened' || '' }}
```

## Preinstalled binary

Put `archmonitor` on `PATH` or call it by path. The CLI ignores `ARCHMONITOR_BIN`.

```yaml
      - name: Architecture check
        run: archmonitor check --format sarif
```

## Make target

If you have a [Make target](shell.md#make), run it directly.

```yaml
      - name: Architecture check
        run: make archmonitor
```
