package dev.archmonitor.maven;

import java.io.File;
import java.io.IOException;
import java.util.List;
import org.apache.maven.plugin.AbstractMojo;
import org.apache.maven.plugin.MojoExecutionException;
import org.apache.maven.plugin.MojoFailureException;
import org.apache.maven.plugins.annotations.LifecyclePhase;
import org.apache.maven.plugins.annotations.Mojo;
import org.apache.maven.plugins.annotations.Parameter;

/**
 * Runs {@code archmonitor check} during {@code verify}.
 * Analysis stays in the native CLI.
 */
@Mojo(name = "check", defaultPhase = LifecyclePhase.VERIFY, threadSafe = true)
public class CheckMojo extends AbstractMojo {

    @Parameter(defaultValue = "${project.basedir}", readonly = true, required = true)
    private File basedir;

    /** Native binary path or command name. Defaults to ARCHMONITOR_BIN, then PATH. */
    @Parameter(property = "archmonitor.binary")
    private String binary;

    /** Optional config path passed as {@code --config}. */
    @Parameter(property = "archmonitor.config")
    private String config;

    /** Report format passed as {@code --format}. */
    @Parameter(property = "archmonitor.format", defaultValue = "text")
    private String format;

    /** Skip the architecture check. */
    @Parameter(property = "archmonitor.skip", defaultValue = "false")
    private boolean skip;

    @Override
    public void execute() throws MojoExecutionException, MojoFailureException {
        if (skip) {
            getLog().info("archmonitor check skipped");
            return;
        }

        String resolved = ArchMonitorCommand.resolveBinary(
                binary, System.getenv("ARCHMONITOR_BIN"), System.getenv("PATH"), basedir);
        List<String> command = ArchMonitorCommand.checkCommand(resolved, config, format);
        getLog().info("Running " + String.join(" ", command));

        ProcessBuilder builder = new ProcessBuilder(command);
        builder.directory(basedir);
        builder.inheritIO();
        try {
            Process process = builder.start();
            int code = process.waitFor();
            if (code == 0) {
                return;
            }
            if (code == 1) {
                throw new MojoFailureException("archmonitor check reported architecture violations");
            }
            throw new MojoExecutionException("archmonitor check failed with exit code " + code);
        } catch (IOException e) {
            throw new MojoExecutionException(
                    "failed to start " + resolved + ". Put archmonitor on PATH or set archmonitor.binary.", e);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new MojoExecutionException("archmonitor check interrupted", e);
        }
    }
}
