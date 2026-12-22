# Maven

The plugin artifact is `archmonitor-maven-plugin`. Goal `check` is bound to the `verify` phase. The goal execs `archmonitor check`.

Sources and a fixture POM live in [`integrations/maven`](../../integrations/maven).

Maven is not installed on the v1 development machine. The plugin sources, fixture POM, and a javac unit check of the wrapper command are still part of the tree. When Maven is available, install the plugin locally and run the fixture.

v1 does not publish this plugin to Maven Central.

## POM

```xml
<plugin>
  <groupId>dev.archmonitor</groupId>
  <artifactId>archmonitor-maven-plugin</artifactId>
  <version>0.3.0</version>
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

## Local install when Maven is available

```bash
mvn -f integrations/maven/pom.xml install
mvn -f integrations/maven/fixture/pom.xml verify
```

Until then, the wrapper command can be checked without Maven:

```bash
javac -d /tmp/am-maven \
  integrations/maven/src/main/java/dev/archmonitor/maven/ArchMonitorCommand.java \
  integrations/maven/ArchMonitorCommandTest.java
java -cp /tmp/am-maven ArchMonitorCommandTest
```
