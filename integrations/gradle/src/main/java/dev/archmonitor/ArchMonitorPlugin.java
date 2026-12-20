package dev.archmonitor;

import java.io.File;
import java.util.List;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.tasks.Exec;

/**
 * Registers {@code archMonitorCheck} and wires it into {@code check}.
 * The task execs {@code archmonitor check}; it does not analyze source.
 */
public class ArchMonitorPlugin implements Plugin<Project> {
    @Override
    public void apply(Project project) {
        project.getPluginManager().apply("base");

        ArchMonitorExtension extension =
                project.getExtensions().create("archMonitor", ArchMonitorExtension.class);
        extension.getBinary().convention(
                project.getProviders().environmentVariable("ARCHMONITOR_BIN").orElse("archmonitor"));
        extension.getConfig().convention("");
        extension.getFormat().convention("text");
        extension
                .getWorkingDirectory()
                .convention(project.getLayout().getProjectDirectory().getAsFile().getAbsolutePath());

        project.getTasks().register("archMonitorCheck", Exec.class, task -> {
            task.setGroup("verification");
            task.setDescription("Run archmonitor check");
            task.getOutputs().upToDateWhen(t -> false);
            task.doFirst(ignored -> {
                String binary = ArchMonitorBinary.resolve(
                        extension.getBinary().get(),
                        System.getenv("ARCHMONITOR_BIN"),
                        System.getenv("PATH"),
                        project.getRootDir());
                List<String> command = ArchMonitorBinary.checkCommand(
                        binary, extension.getConfig().get(), extension.getFormat().get());
                task.setWorkingDir(new File(extension.getWorkingDirectory().get()));
                task.commandLine(command);
            });
        });

        project.getTasks().named("check").configure(check -> check.dependsOn("archMonitorCheck"));
    }
}
