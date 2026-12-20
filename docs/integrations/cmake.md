# CMake

`archmonitor_check()` adds a custom target that runs `archmonitor check`. Pass `ALL` to include that target in the default build.

The module and a fixture project live in [`integrations/cmake`](../../integrations/cmake).

## Use the module

```cmake
list(APPEND CMAKE_MODULE_PATH "/path/to/archMonitor/integrations/cmake")
include(ArchMonitor)

archmonitor_check(
  CONFIG "${CMAKE_SOURCE_DIR}/archmonitor.yaml"
  WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
)
```

```bash
cmake --build build --target archmonitor_check
```

When `archmonitor init` finds `CMakeLists.txt` at the project root, it copies `ArchMonitor.cmake` and `archmonitor_run.cmake` into `cmake/` and appends the include plus `archmonitor_check()` call. Use `archmonitor init --no-hooks` to skip those files.

Add the check to the default build:

```cmake
archmonitor_check(ALL)
```

## Arguments

| Argument | Role |
| --- | --- |
| `ALL` | Add the target to `ALL` |
| `TARGET` | Custom target name. Default `archmonitor_check`. |
| `BINARY` | Native binary path |
| `CONFIG` | Passed as `--config` |
| `FORMAT` | Passed as `--format`. Default `text`. |
| `WORKING_DIRECTORY` | CLI working directory. Default `${CMAKE_SOURCE_DIR}`. |

## Binary lookup

The custom target resolves the native binary when it runs:

1. `BINARY`
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `${CMAKE_SOURCE_DIR}/target/release/archmonitor` or `target/debug/archmonitor`
5. `$CARGO_TARGET_DIR/release/archmonitor` or `$CARGO_TARGET_DIR/debug/archmonitor`

## Fixture

```bash
cmake -S integrations/cmake/fixture -B /tmp/archmonitor-cmake
cmake --build /tmp/archmonitor-cmake --target archmonitor_check
```
