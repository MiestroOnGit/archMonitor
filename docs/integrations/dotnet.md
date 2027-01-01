# .NET

Put `archmonitor` on `PATH` and run it at the project root. There is no MSBuild adapter.

## Run the check

```bash
archmonitor init
archmonitor check
```

`init` detects C# from `.cs`, `.csproj`, `.sln`, or `.slnx` files. It writes `archmonitor.yaml` and `archmonitor.exclude`. For a .NET project, it also prints this reminder.

```text
.NET: run `archmonitor check` once the CLI is on PATH.
```

## Keep generated output out of the check

The default exclusions skip generated C# files in `obj`. A custom `exclude` list replaces the defaults, so keep `**/obj/**` in it. Use `archmonitor.exclude` to skip other generated files. The defaults leave `bin` alone because it usually contains compiled output.

## MSBuild or Make

Call `archmonitor check` from an MSBuild target or a [Makefile](shell.md#make).

```make
.PHONY: archmonitor
archmonitor:
	archmonitor check
```

See [what archMonitor reads from C#](../languages.md).
