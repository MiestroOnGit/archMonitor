# Gradle

The plugin id is `dev.archmonitor`. It registers `archMonitorCheck` and wires that task into `check`. The task execs `archmonitor check`.

Plugin sources and a fixture project live in [`integrations/gradle`](../../integrations/gradle). The plugin is not on the Gradle Plugin Portal. Consume it as an included build.

## Apply the plugin

`settings.gradle`:

```groovy
pluginManagement {
    includeBuild("/path/to/archMonitor/integrations/gradle")
}
```

`build.gradle`:

```groovy
plugins {
    id "java"
    id "dev.archmonitor"
}

archMonitor {
    binary = "archmonitor"
    format = "text"
    // config = "archmonitor.yaml"
    // workingDirectory = "/path/to/project"
}
```

`workingDirectory` is the directory that the CLI runs in. It defaults to the directory of the project that applies the plugin.

Then:

```bash
./gradlew check
./gradlew archMonitorCheck
```

`check` depends on `archMonitorCheck`, so a normal verification build runs the architecture check.

## Init hook

When `archmonitor init` finds `build.gradle` or `build.gradle.kts` at the project root, it writes `archmonitor.gradle` and applies that script from the build file. The script registers `archMonitorCheck` and execs `archmonitor check`. Use `archmonitor init --no-hooks` to skip those files.

The included-build plugin remains available when you want the `dev.archmonitor` plugin id and `archMonitor { }` configuration.

## Binary lookup

The plugin resolves the native binary in this order:

1. `archMonitor.binary` when it is an explicit path
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `target/release/archmonitor` or `target/debug/archmonitor` under the root project
5. `$CARGO_TARGET_DIR/release/archmonitor` or `$CARGO_TARGET_DIR/debug/archmonitor`

Install the CLI first:

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

## Fixture

```bash
cd integrations/gradle/fixture
sh ../gradlew check
```

The fixture includes the plugin build from `..` and applies `dev.archmonitor`.
