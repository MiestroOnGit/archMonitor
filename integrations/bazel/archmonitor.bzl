"""Bazel rule that runs `archmonitor check` over declared sources.

The rule declares source and config inputs so the test reruns when they change.
Analysis stays in the native CLI.
"""

def _archmonitor_test_impl(ctx):
    runner = ctx.actions.declare_file(ctx.label.name + ".sh")
    binary = ctx.attr.binary if ctx.attr.binary else "archmonitor"
    format = ctx.attr.format if ctx.attr.format else "text"
    # The test runs in its runfiles, where a file lies at its short path.
    config = ctx.file.config.short_path if ctx.file.config else ""

    src_paths = " ".join([f.path for f in ctx.files.srcs])
    script = """#!/bin/sh
set -eu
# Declared sources are inputs to this test: {srcs}
binary="{binary}"
if [ -n "${{ARCHMONITOR_BIN:-}}" ]; then
  binary="$ARCHMONITOR_BIN"
fi
if [ "$binary" = "archmonitor" ]; then
  if command -v archmonitor >/dev/null 2>&1; then
    binary="$(command -v archmonitor)"
  elif [ -x "./target/release/archmonitor" ]; then
    binary="./target/release/archmonitor"
  elif [ -x "./target/debug/archmonitor" ]; then
    binary="./target/debug/archmonitor"
  fi
fi
if [ ! -x "$binary" ] && ! command -v "$binary" >/dev/null 2>&1; then
  echo "archmonitor binary not found. Put archmonitor on PATH or set ARCHMONITOR_BIN." >&2
  exit 2
fi
set -- check --format "{format}"
if [ -n "{config}" ]; then
  set -- "$@" --config "{config}"
fi
exec "$binary" "$@"
""".format(
        srcs = src_paths,
        binary = binary,
        format = format,
        config = config,
    )
    ctx.actions.write(output = runner, content = script, is_executable = True)

    runfiles = ctx.runfiles(files = ctx.files.srcs + ([ctx.file.config] if ctx.file.config else []))
    return [
        DefaultInfo(executable = runner, runfiles = runfiles),
        # Bazel hides both from tests, and the runner looks for the binary there.
        RunEnvironmentInfo(inherited_environment = ["ARCHMONITOR_BIN", "PATH"]),
    ]

archmonitor_test = rule(
    implementation = _archmonitor_test_impl,
    test = True,
    attrs = {
        "srcs": attr.label_list(
            allow_files = True,
            doc = "Sources that should invalidate the architecture check.",
        ),
        "config": attr.label(
            allow_single_file = [".yaml", ".yml", ".toml"],
            doc = "Optional archMonitor config file.",
        ),
        "binary": attr.string(
            default = "archmonitor",
            doc = "Native archmonitor binary path or command name.",
        ),
        "format": attr.string(
            default = "text",
            doc = "Report format passed to archmonitor check --format.",
        ),
    },
    doc = "Run archmonitor check over the declared sources.",
)
