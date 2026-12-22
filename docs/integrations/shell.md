# Shell, Make, and CI

The smallest integration is the CLI itself:

```bash
archmonitor check
archmonitor check --format json
archmonitor check --format sarif --output report.sarif
archmonitor check --config archmonitor.yaml
```

Exit `0` means the check completed without error-severity findings. Exit `1` means architecture violations. Exit `2` means a config or tool error.

## Make

```make
.PHONY: archmonitor
archmonitor:
	archmonitor check
```

A copy-ready snippet lives in [`integrations/shell/Makefile.example`](../../integrations/shell/Makefile.example).

To override the binary:

```make
ARCHMONITOR ?= archmonitor
.PHONY: archmonitor
archmonitor:
	$(ARCHMONITOR) check
```

## CI script

[`integrations/shell/ci.sh`](../../integrations/shell/ci.sh) locates the binary and execs `archmonitor check`:

```bash
integrations/shell/ci.sh
integrations/shell/ci.sh --format sarif
ARCHMONITOR_BIN=/opt/archmonitor integrations/shell/ci.sh
```

## Generic CI step

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
archmonitor check
```

If the binary is already installed on the runner, the job only needs `archmonitor check`.
