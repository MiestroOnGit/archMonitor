import dev.archmonitor.maven.ArchMonitorCommand;
import java.util.List;

/** javac-runnable check that the Maven helper builds {@code archmonitor check}. */
public final class ArchMonitorCommandTest {
    public static void main(String[] args) {
        List<String> command = ArchMonitorCommand.checkCommand("/opt/archmonitor", "archmonitor.yaml", "sarif");
        expect(command.size() == 6, "command size");
        expect("/opt/archmonitor".equals(command.get(0)), "binary");
        expect("check".equals(command.get(1)), "check verb");
        expect("--config".equals(command.get(2)), "config flag");
        expect("archmonitor.yaml".equals(command.get(3)), "config path");
        expect("--format".equals(command.get(4)), "format flag");
        expect("sarif".equals(command.get(5)), "format value");

        List<String> defaults = ArchMonitorCommand.checkCommand(null, null, null);
        expect(defaults.equals(List.of("archmonitor", "check")), "default check command");

        String resolved = ArchMonitorCommand.resolveBinary("/custom/archmonitor", null, "", null);
        expect("/custom/archmonitor".equals(resolved), "configured path wins");

        String fromEnv = ArchMonitorCommand.resolveBinary(null, "/env/archmonitor", "", null);
        expect("/env/archmonitor".equals(fromEnv), "ARCHMONITOR_BIN");

        System.out.println("ArchMonitorCommandTest PASS");
    }

    private static void expect(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }
}
