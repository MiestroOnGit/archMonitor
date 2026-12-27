# Coding agents

A coding agent can ask before it adds a dependency, and check its change afterwards. The commands are plain ones, so they work for any agent, for scripts, and for people.

## Set it up

```bash
archmonitor agent-setup
archmonitor agent-setup --base origin/develop
```

This adds a short section to `AGENTS.md` in the project root, which many agents read. It names the commands below, and not the rules, so it does not go out of date. The section stands between two markers. Running the command again replaces that section and leaves the rest of the file alone.

`--base` is the branch that the agent compares its change with, `origin/main` by default. Claude Code reads `CLAUDE.md` instead when a project has one. The command then asks you to add the line `@AGENTS.md` there.

## Ask before a change

```bash
archmonitor allows src/api src/domain
archmonitor allows src/domain --external django
```

The command adds the dependency to the graph and runs the rules of the config on it, so the answer is that of a later check:

```text
no: src/domain may not use src/api
error package_dependency_direction src/domain/order.py package src/domain: package src/domain may not depend on package src/api
  fix: Remove the import. Declare what the importing package needs as an interface there and let the other package implement it, or move the code to a package that may have this import.
```

It also finds a cycle that the dependency would close, or a path to a [forbidden package](../rules.md#forbidden_dependencies). A finding of any severity is a no. So is a second path from the package that you ask about to a forbidden one that it reaches already. A new path of another package through it counts only if that package had none.

- A package goes by its name, its path, or the last part of its name if only one package has it. A file goes by its path.
- A package or file that does not exist yet goes by its path, from the current directory or from the project root. It gets the package name that the packages around it suggest.
- For a package, the answer is yes only if each of its files may have the import. Test files do not count.
- The exit code is `0` for yes, `1` for no, and `2` for a name that fits nothing or several packages.

`archmonitor rules --active` prints the rules that are on, with their limits and layers. With a path, it prints those for a file or directory, with overrides and nested configs applied:

```bash
archmonitor rules --active src/api
```

## Check after a change

```bash
archmonitor check --base origin/main
```

This reports what the change makes worse, and what it hides with new rules, a new baseline, or ignore comments. See [Check a change](../configuration.md#check-a-change).

## Let Claude Code check before it finishes

```bash
archmonitor agent-setup --claude-hook
```

This also writes `.claude/settings.json` with a [Stop hook](https://code.claude.com/docs/en/hooks#stop). When the file exists, the command prints the hook for you to add, and changes nothing.

The hook runs `archmonitor agent-hook`, which makes the same check when Claude Code wants to finish. When it finds errors, Claude Code gets them and goes on working. The agent gets each finding once in a turn. If only errors are left that it got before, Claude Code finishes and the person sees them. A finding that was fixed and comes back in a later turn is new. The hook remembers the findings of a session in the temporary directory of the system. A check that cannot run, for example without the base branch, does not hold up Claude Code either.

An agent can edit its own instructions and hooks. They help it to get things right early. The check that counts is the one [in CI](github-actions.md#check-only-what-a-pull-request-changes).
