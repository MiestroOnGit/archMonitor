# Coding agents

Agents can check a proposed dependency before editing and compare the change with the base branch afterward.

## Set it up

```bash
archmonitor agent-setup
```

This adds instructions to `AGENTS.md` at the project root. Running it again replaces only the section between the markers. The instructions point to commands that read the current rules.

The default base is `origin/main`. For another branch, run `archmonitor agent-setup --base origin/develop`. If the project has a `CLAUDE.md`, add `@AGENTS.md` there so Claude Code reads the instructions.

## Ask before a change

The first argument to `allows` is the importer. The second names a project dependency. Use `--external` for a library.

```bash
archmonitor allows src/domain src/api
archmonitor allows src/domain --external django
```

With [layers](../rules.md#package_dependency_direction) ordered `[api, domain]` and `severity: error`, the first command reports the forbidden import.

```text
no: src/domain may not use src/api
error package_dependency_direction src/domain/order.py package src/domain: package src/domain may not depend on package src/api
```

`allows` tests the import in the graph. Any finding, even a warning, means no. This includes cycles and paths to [forbidden packages](../rules.md#forbidden_dependencies). A second path from the importer counts even if it already reaches the forbidden package. For other packages that depend on the importer, only the first path counts.

- Name a package by its full name, path, or unique last component. Use a path for a file.
- For a new package or file, give its path relative to the current directory or project root. archMonitor infers the package name from nearby packages.
- For a package, every non-test file must allow the import. If the package has only tests, archMonitor checks those files.

`allows` exits `0` for yes, `1` for no, and `2` for errors such as an unknown or ambiguous name.

`archmonitor rules --active` lists the enabled rules, limits, and layers. Add a path to see the overrides and nested configs for a file or directory.

```bash
archmonitor rules --active src/api
```

## Check after a change

```bash
archmonitor check --base origin/main
```

This reports new or worse findings, including ones hidden by config changes, baseline updates, or ignore comments. See [Check a change](../configuration.md#check-a-change).

## Let Claude Code check before it finishes

```bash
archmonitor agent-setup --claude-hook
```

This updates `AGENTS.md` and adds a [Stop hook](https://code.claude.com/docs/en/hooks#stop) to `.claude/settings.json`. If that file exists, setup leaves it alone and prints the hook for you to add.

When Claude Code tries to finish, `archmonitor agent-hook` checks the change. New errors send it back to work. Each finding blocks it once per turn. If only repeat errors remain, Claude Code can finish and shows them to you. A fixed finding that returns in a later turn counts as new.

The hook stores session history in the system temporary directory. If the check cannot run, for example because the base branch is missing, Claude Code can still finish.

Agents can edit their own instructions and hooks. Enforce the rules [in CI](github-actions.md#check-only-what-a-pull-request-changes).
