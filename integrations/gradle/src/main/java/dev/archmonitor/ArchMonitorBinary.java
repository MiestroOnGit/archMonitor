package dev.archmonitor;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Resolves the native {@code archmonitor} binary and builds the {@code check} command.
 * This class has no Gradle types so the same logic can be unit-tested with javac.
 */
public final class ArchMonitorBinary {
    private ArchMonitorBinary() {}

    public static String resolve(String configured, String archmonitorBinEnv, String pathEnv, File projectDir) {
        if (configured != null && !configured.isBlank() && !"archmonitor".equals(configured)) {
            return configured;
        }
        if (archmonitorBinEnv != null && !archmonitorBinEnv.isBlank()) {
            return archmonitorBinEnv;
        }
        String onPath = findOnPath("archmonitor", pathEnv);
        if (onPath != null) {
            return onPath;
        }
        if (projectDir != null) {
            String fromProject = findInTargetDir(projectDir.toPath().resolve("target"));
            if (fromProject != null) {
                return fromProject;
            }
        }
        String cargoTargetDir = System.getenv("CARGO_TARGET_DIR");
        if (cargoTargetDir != null && !cargoTargetDir.isBlank()) {
            String fromCargo = findInTargetDir(Path.of(cargoTargetDir));
            if (fromCargo != null) {
                return fromCargo;
            }
        }
        return configured == null || configured.isBlank() ? "archmonitor" : configured;
    }

    static String findInTargetDir(Path targetDir) {
        Path release = targetDir.resolve("release/archmonitor");
        if (Files.isRegularFile(release) && Files.isExecutable(release)) {
            return release.toAbsolutePath().toString();
        }
        Path debug = targetDir.resolve("debug/archmonitor");
        if (Files.isRegularFile(debug) && Files.isExecutable(debug)) {
            return debug.toAbsolutePath().toString();
        }
        return null;
    }

    public static List<String> checkCommand(String binary, String config, String format) {
        List<String> command = new ArrayList<>();
        command.add(binary == null || binary.isBlank() ? "archmonitor" : binary);
        command.add("check");
        if (config != null && !config.isBlank()) {
            command.add("--config");
            command.add(config);
        }
        if (format != null && !format.isBlank()) {
            command.add("--format");
            command.add(format);
        }
        return command;
    }

    static String findOnPath(String name, String pathEnv) {
        if (pathEnv == null || pathEnv.isBlank()) {
            return null;
        }
        String[] dirs = pathEnv.split(File.pathSeparator);
        for (String dir : dirs) {
            if (dir.isBlank()) {
                continue;
            }
            File candidate = new File(dir, name);
            if (candidate.isFile() && candidate.canExecute()) {
                return candidate.getAbsolutePath();
            }
        }
        return null;
    }
}
