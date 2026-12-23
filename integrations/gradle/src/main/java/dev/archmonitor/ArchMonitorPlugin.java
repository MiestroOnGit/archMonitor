package dev.archmonitor;

import java.io.File;
import java.util.List;
import org.gradle.api.Action;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.Task;
import org.gradle.api.provider.Provider;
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
            task.doFirst(new BuildCommand(
                    extension.getBinary(),
                    extension.getConfig(),
                    extension.getFormat(),
                    extension.getWorkingDirectory(),
                    project.getRootDir()));
        });

        project.getTasks().named("check").configure(check -> check.dependsOn("archMonitorCheck"));
    }

    /**
     * Sets the command when the task runs. The configuration cache stores this action,
     * so it holds values and no {@link Project}.
     */
    private record BuildCommand(
            Provider<String> binary,
            Provider<String> config,
            Provider<String> format,
            Provider<String> workingDirectory,
            File rootDir)
            implements Action<Task> {
        @Override
        public void execute(Task task) {
            String resolved = ArchMonitorBinary.resolve(
                    binary.get(), System.getenv("ARCHMONITOR_BIN"), System.getenv("PATH"), rootDir);
            List<String> command =
                    ArchMonitorBinary.checkCommand(resolved, config.get(), format.get());
            Exec exec = (Exec) task;
            exec.setWorkingDir(new File(workingDirectory.get()));
            exec.commandLine(command);
        }
    }
}
