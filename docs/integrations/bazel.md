# Bazel

`archmonitor_test` runs `archmonitor check` on the files you declare. Changes to `srcs` or `config` invalidate the cached result.

## Rule

The rule is not in the Bazel Central Registry. Copy [archmonitor.bzl](../../integrations/bazel/archmonitor.bzl) into `tools/`. Add `tools/BUILD.bazel` if missing. It can be empty.

In the root `BUILD.bazel`, declare the test.

```python
load("//tools:archmonitor.bzl", "archmonitor_test")

archmonitor_test(
    name = "architecture",
    srcs = glob(["src/**/*.java", "src/**/*.ts"]),
    config = "archmonitor.yaml",
)
```

| Attribute | Meaning |
| --- | --- |
| `srcs` | Files visible to the test. Include [nested configs](../configuration.md#nested-configs) and the `exclude_from` file, such as `archmonitor.exclude`. |
| `config` | Optional YAML or TOML config. |
| `binary` | Path or command name. Defaults to `archmonitor`. |
| `format` | Report format. Defaults to `text`. |

```bash
bazel test //:architecture
```

Bazel can reuse a result from an older binary. After an upgrade, run the test once with `--nocache_test_results`.

## Binary lookup

`ARCHMONITOR_BIN` overrides `binary`. For the default name `archmonitor`, the runner checks `PATH`, then `./target/release/archmonitor` and `./target/debug/archmonitor`.

## Fixture

CI skips Bazel. If you edit [the rule](../../integrations/bazel), update the copy in `fixture/` and run the test from an archMonitor checkout.

```bash
cd integrations/bazel/fixture
bazel test //:architecture
```

## Runner without Bazel

From the repository root, the shell runner accepts `ARCHMONITOR_CONFIG` for `--config` and `ARCHMONITOR_FORMAT` for `--format`. The format defaults to `text`.

```bash
integrations/bazel/run_archmonitor.sh
ARCHMONITOR_CONFIG=archmonitor.yaml integrations/bazel/run_archmonitor.sh
ARCHMONITOR_FORMAT=json integrations/bazel/run_archmonitor.sh
```
