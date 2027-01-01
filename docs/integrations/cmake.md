# CMake

`archmonitor_check()` creates a build target that runs `archmonitor check`.

## Use the module

With `CMakeLists.txt` at the root, `archmonitor init` adds the include and target. It copies `ArchMonitor.cmake` and `archmonitor_run.cmake` into `cmake/`.

For manual setup, use `archmonitor init --no-hooks` and add [the module](../../integrations/cmake) yourself.

```cmake
list(APPEND CMAKE_MODULE_PATH "/path/to/archMonitor/integrations/cmake")
include(ArchMonitor)

archmonitor_check(
  CONFIG "${CMAKE_SOURCE_DIR}/archmonitor.yaml"
  WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
)
```

For the default build, change the existing call to `archmonitor_check(ALL)`. You can also build the target directly.

```bash
cmake -S . -B build
cmake --build build --target archmonitor_check
```

## Arguments

| Argument | Meaning |
| --- | --- |
| `ALL` | Include the target in the default build. |
| `TARGET` | Target name. Defaults to `archmonitor_check`. |
| `BINARY` | Path to the native binary. |
| `CONFIG` | Config path for `--config`. |
| `FORMAT` | Report format for `--format`. Defaults to `text`. |
| `WORKING_DIRECTORY` | CLI working directory. Defaults to `${CMAKE_SOURCE_DIR}`. |

## Binary lookup

At build time, the target tries these locations in order.

1. `BINARY`
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `target/release/archmonitor` or `target/debug/archmonitor` under `${CMAKE_SOURCE_DIR}`
5. `release/archmonitor` or `debug/archmonitor` under `$CARGO_TARGET_DIR`

## Fixture

Run from an archMonitor checkout with the CLI on `PATH`.

```bash
cmake -S integrations/cmake/fixture -B /tmp/archmonitor-cmake
cmake --build /tmp/archmonitor-cmake --target archmonitor_check
```
