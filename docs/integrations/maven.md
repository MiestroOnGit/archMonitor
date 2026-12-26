# Maven

The plugin artifact is `archmonitor-maven-plugin`. Goal `check` is bound to the `verify` phase. The goal execs `archmonitor check`.

Sources and a fixture POM live in [`integrations/maven`](../../integrations/maven).

The plugin is not on Maven Central.

## POM

```xml
<plugin>
  <groupId>dev.archmonitor</groupId>
  <artifactId>archmonitor-maven-plugin</artifactId>
  <version>0.7.0</version>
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

In a build with several modules, declare the plugin in the root POM and add `<inherited>false</inherited>` below `<version>`. `archmonitor check` reads the whole project wherever it starts, so a plugin that every module inherits runs the same check once per module.

Each setting is also a property for the command line:

| Setting | Property | Meaning |
| --- | --- | --- |
| `<binary>` | `archmonitor.binary` | Path or command name of the native binary. |
| `<config>` | `archmonitor.config` | Passed as `--config`. |
| `<format>` | `archmonitor.format` | Passed as `--format`. Default `text`. |
| `<skip>` | `archmonitor.skip` | `true` skips the check, as in `mvn verify -Darchmonitor.skip=true`. |

Because `check` is bound to `verify`, this also runs:

```bash
mvn verify
mvn archmonitor:check
```

## Binary lookup

The Mojo resolves the native binary in this order:

1. `archmonitor.binary` / `<binary>`
2. `ARCHMONITOR_BIN`
3. `archmonitor` on `PATH`
4. `target/release/archmonitor` or `target/debug/archmonitor` under the project base directory

## Local install

Build the CLI first, then install the plugin and run the fixture. CI runs the same commands.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
mvn -f integrations/maven/pom.xml install
mvn -f integrations/maven/fixture/pom.xml verify
```

The wrapper command can also be checked without Maven:

```bash
javac -d /tmp/am-maven \
  integrations/maven/src/main/java/dev/archmonitor/maven/ArchMonitorCommand.java \
  integrations/maven/ArchMonitorCommandTest.java
java -cp /tmp/am-maven ArchMonitorCommandTest
```
