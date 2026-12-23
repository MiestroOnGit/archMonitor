# Bazel

`archmonitor_test` is a Bazel test rule that runs `archmonitor check` over declared sources. The declared `srcs` and optional `config` invalidate the test when they change. Analysis stays in the CLI.

Rule files and a fixture workspace live in [`integrations/bazel`](../../integrations/bazel).

CI does not run Bazel. After a change to the rule, run the fixture. The fixture has its own copy of the rule, so change both.

The rule is not in the Bazel Central Registry. Vendor `archmonitor.bzl` into the consuming workspace. The directory that holds it, such as `tools`, needs a `BUILD.bazel` file, which can be empty.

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

Bazel does not see when the `archmonitor` binary changes, so it may keep a cached result of the old version. After an upgrade, run the test once with `--nocache_test_results`.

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
ARCHMONITOR_FORMAT=json integrations/bazel/run_archmonitor.sh
```

`ARCHMONITOR_CONFIG` is passed as `--config` and `ARCHMONITOR_FORMAT` as `--format`. The format defaults to `text`.
