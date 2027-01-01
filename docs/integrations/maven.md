# Maven

The `archmonitor-maven-plugin` runs `archmonitor check` during `mvn verify` when you add the execution below.

## Local install

The [plugin](../../integrations/maven) is not on Maven Central. From an archMonitor checkout, build the CLI, install the plugin, and run the fixture.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
mvn -f integrations/maven/pom.xml install
mvn -f integrations/maven/fixture/pom.xml verify
```

## POM

Add the plugin under `<build><plugins>` in your `pom.xml`.

```xml
<plugin>
  <groupId>dev.archmonitor</groupId>
  <artifactId>archmonitor-maven-plugin</artifactId>
  <version>0.9.0</version>
  <executions>
    <execution>
      <goals>
        <goal>check</goal>
      </goals>
    </execution>
  </executions>
  <configuration>
    <format>text</format>
    <!-- <binary>/opt/archmonitor</binary> -->
    <!-- <config>archmonitor.yaml</config> -->
  </configuration>
</plugin>
```

For a multi-module build, put the plugin in the root POM and add `<inherited>false</inherited>` below `<version>`. Otherwise, each module that finds the same root config repeats the check.

Run `mvn verify` for the full build or `mvn archmonitor:check` for this goal alone. You can also set each option with `-D` on the command line.

| Setting | Property | Meaning |
| --- | --- | --- |
| `<binary>` | `archmonitor.binary` | Path or command name. |
| `<config>` | `archmonitor.config` | Config path for `--config`. |
| `<format>` | `archmonitor.format` | Report format. Defaults to `text`. |
| `<skip>` | `archmonitor.skip` | Skip the check with `mvn verify -Darchmonitor.skip=true`. |

## Binary lookup

The plugin tries these locations in order.

1. `archmonitor.binary` or `<binary>`
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `target/release/archmonitor` or `target/debug/archmonitor` under the project base directory

To test the command builder without Maven, run the Java test from the archMonitor checkout.

```bash
javac -d /tmp/am-maven \
  integrations/maven/src/main/java/dev/archmonitor/maven/ArchMonitorCommand.java \
  integrations/maven/ArchMonitorCommandTest.java
java -cp /tmp/am-maven ArchMonitorCommandTest
```
