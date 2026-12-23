# .NET

.NET projects invoke the same CLI. There is no MSBuild adapter in v1. Put `archmonitor` on `PATH`, then run `archmonitor check` from the project root.

## Run the check

```bash
archmonitor init
archmonitor check
```

`init` detects C# from `.cs` files and from `.csproj`, `.sln`, or `.slnx` files. It writes `archmonitor.yaml` and `archmonitor.exclude`. When a .NET project is present, it also prints:

```text
.NET: run `archmonitor check` once the CLI is on PATH.
```

## Keep generated output out of the check

Default excludes include `**/obj/**`, where the build writes generated C# files. Keep that glob in your own `exclude` list, and list extra generated paths there or in `archmonitor.exclude`. `bin` holds compiled output and no C# files, so it is not excluded.

## MSBuild or Make

Call the CLI from a target or script. Analysis stays in the CLI.

```make
.PHONY: archmonitor
archmonitor:
	archmonitor check
```

See [shell.md](shell.md) for the same snippet, and [languages.md](../languages.md) for what the C# frontend extracts.
