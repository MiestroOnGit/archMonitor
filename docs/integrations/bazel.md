# Bazel

`archmonitor_test` is a Bazel test rule that runs `archmonitor check` over declared sources. The declared `srcs` and optional `config` invalidate the test when they change. Analysis stays in the CLI.

Rule files and a fixture workspace live in [`integrations/bazel`](../../integrations/bazel).

Bazel is not installed on the v1 development machine. The rule, runner script, and fixture are still part of the tree. When Bazel is available, run the fixture. Until then, [`integrations/bazel/run_archmonitor.sh`](../../integrations/bazel/run_archmonitor.sh) can be checked with a fake or real binary.

v1 does not publish this rule to Bazel Central. Vendor `archmonitor.bzl` into the consuming workspace.

## Rule

```python
load("//tools:archmonitor.bzl", "archmonitor_test")

archmonitor_test(
    name = "architecture",
    srcs = glob(["src/**/*.java", "src/**/*.ts"]),
    config = "archmonitor.yaml",
)
```

Attributes:

| Attribute | Role |
| --- | --- |
| `srcs` | Sources that invalidate the test |
| `config` | Optional `archmonitor.yaml` / `.yml` / `.toml` |
| `binary` | Native binary path or command name. Default `archmonitor`. |
| `format` | `--format` value. Default `text`. |

List [nested configs](../configuration.md#nested-configs) and the `exclude_from` file, such as `archmonitor.exclude`, in `srcs`. Bazel hides files that are not declared.

```bash
bazel test //:architecture
```

## Binary lookup

The generated test script resolves the native binary in this order:

1. `ARCHMONITOR_BIN`
2. the `binary` attribute
3. `archmonitor` on `PATH`
4. `./target/release/archmonitor` or `./target/debug/archmonitor`

## Fixture

The fixture workspace vendors the rule as `archmonitor.bzl`:

```bash
cd integrations/bazel/fixture
bazel test //:architecture
```

## Runner without Bazel

```bash
integrations/bazel/run_archmonitor.sh
ARCHMONITOR_CONFIG=archmonitor.yaml integrations/bazel/run_archmonitor.sh
```
