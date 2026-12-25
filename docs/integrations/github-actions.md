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
      - uses: actions/checkout@v7
      - uses: MiestroOnGit/archMonitor@v0.6.0
```

| Input | Default | Meaning |
| --- | --- | --- |
| `version` | the release that the tag or the pinned commit of the action names, otherwise `latest` | Release to install: `0.6.0`, `nightly`, or `latest`. |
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
      - uses: actions/checkout@v7
      - uses: MiestroOnGit/archMonitor@v0.6.0
        with:
          args: check --format sarif --output archmonitor.sarif
      - uses: github/codeql-action/upload-sarif@v4
        if: always()
        with:
          sarif_file: archmonitor.sarif
```

## Check only what a pull request changes

With `--base`, the check reports only what the pull request makes worse, and it fails when the pull request loosens the rules to pass. It needs a release after 0.6.0, and the whole history, which `fetch-depth: 0` fetches:

```yaml
jobs:
  archmonitor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - uses: MiestroOnGit/archMonitor@vX.Y.Z  # a release after 0.6.0
        with:
          args: check --base origin/${{ github.base_ref }}
```

To let a person accept loosened rules, start the workflow on labels too, and pass `--allow-loosened` when the label is there:

```yaml
on:
  pull_request:
    types: [opened, synchronize, reopened, labeled, unlabeled]
```

```yaml
          args: check --base origin/${{ github.base_ref }} ${{ contains(github.event.pull_request.labels.*.name, 'rules-approved') && '--allow-loosened' || '' }}
```

Use this in a workflow for pull requests, because other events have no `github.base_ref`. Anyone who can add the label can accept loosened rules. See [Check a change](../configuration.md#check-a-change).

## Preinstalled binary

```yaml
      - name: Architecture check
        run: archmonitor check --format sarif
```

Put `archmonitor` on `PATH`, or call the binary by path. Only the build-tool adapters read `ARCHMONITOR_BIN`.

## Make target

```yaml
      - name: Architecture check
        run: make archmonitor
```

See [shell.md](shell.md) for the Make snippet.
