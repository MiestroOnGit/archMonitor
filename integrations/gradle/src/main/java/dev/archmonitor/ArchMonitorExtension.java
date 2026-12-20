package dev.archmonitor;

import org.gradle.api.provider.Property;

/**
 * Configuration for the {@code dev.archmonitor} plugin.
 *
 * <p>The plugin only locates the native CLI and invokes {@code archmonitor check}.
 */
public abstract class ArchMonitorExtension {
    /** Absolute path or command name of the native binary. */
    public abstract Property<String> getBinary();

    /** Optional {@code --config} path. Empty means CLI discovery. */
    public abstract Property<String> getConfig();

    /** Report format passed as {@code --format}. */
    public abstract Property<String> getFormat();

    /** Working directory for the CLI process. */
    public abstract Property<String> getWorkingDirectory();
}
