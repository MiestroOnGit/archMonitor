# Gradle

Use the `dev.archmonitor` plugin or the [init hook](#init-hook). Both register `archMonitorCheck`, which runs `archmonitor check`.

## Apply the plugin

The [plugin](../../integrations/gradle) is not on the Gradle Plugin Portal. Include its build in `settings.gradle`.

```groovy
pluginManagement {
    includeBuild("/path/to/archMonitor/integrations/gradle")
}
```

Apply and configure the plugin in `build.gradle`.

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

`workingDirectory` defaults to the directory of the project that applies the plugin. Run `check` for all checks or `archMonitorCheck` for just this one.

```bash
./gradlew check
./gradlew archMonitorCheck
```

## Init hook

When the project root has `build.gradle` or `build.gradle.kts`, `archmonitor init` writes `archmonitor.gradle` and applies it from the build file. Use `archmonitor init --no-hooks` if you want the plugin and its `archMonitor { }` configuration.

## Binary lookup

The plugin checks these locations in order.

1. `archMonitor.binary` if set to a path or a command other than `archmonitor`
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `target/release/archmonitor` or `target/debug/archmonitor` under the root project
5. `release/archmonitor` or `debug/archmonitor` under `$CARGO_TARGET_DIR`

## Fixture

[Install the CLI](README.md#install-the-cli), then run the fixture from an archMonitor checkout. It includes the plugin build from `..`.

```bash
cd integrations/gradle/fixture
sh ../gradlew check
```
