# Shell, Make, and CI

Run the CLI at the project root.

```bash
archmonitor check
archmonitor check --format json
archmonitor check --format sarif --output report.sarif
archmonitor check --config archmonitor.yaml
```

By default, the check exits `0` for a clean run or warnings, `1` for error findings, and `2` for config or tool errors. See [exit codes](../getting-started.md#exit-codes) for `--fail-on`.

## Make

Add a target to your Makefile. Set `ARCHMONITOR` to override the binary.

```make
ARCHMONITOR ?= archmonitor
.PHONY: archmonitor
archmonitor:
	$(ARCHMONITOR) check
```

See [Makefile.example](../../integrations/shell/Makefile.example).

## CI script

[ci.sh](../../integrations/shell/ci.sh) finds the binary and passes arguments to `archmonitor check`.

```bash
integrations/shell/ci.sh
integrations/shell/ci.sh --format sarif
ARCHMONITOR_BIN=/opt/archmonitor integrations/shell/ci.sh
```

## Generic CI step

With the CLI on `PATH`, run `archmonitor check`. For an archMonitor checkout, build the CLI first.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
archmonitor check
```
