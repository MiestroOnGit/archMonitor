package dev.archmonitor.maven;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Resolves the native {@code archmonitor} binary and builds {@code archmonitor check}.
 * Kept free of Maven types so it can be unit-tested with javac when Maven is absent.
 */
public final class ArchMonitorCommand {
    private ArchMonitorCommand() {}

    public static String resolveBinary(String configured, String archmonitorBinEnv, String pathEnv, File basedir) {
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
        if (basedir != null) {
            Path release = basedir.toPath().resolve("target/release/archmonitor");
            if (Files.isRegularFile(release) && Files.isExecutable(release)) {
                return release.toAbsolutePath().toString();
            }
            Path debug = basedir.toPath().resolve("target/debug/archmonitor");
            if (Files.isRegularFile(debug) && Files.isExecutable(debug)) {
                return debug.toAbsolutePath().toString();
            }
        }
        return "archmonitor";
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
        for (String dir : pathEnv.split(File.pathSeparator)) {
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
