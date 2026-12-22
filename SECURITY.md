# Security

Report a vulnerability privately through [GitHub security advisories](https://github.com/MiestroOnGit/archMonitor/security/advisories/new). Please do not open a public issue for it.

Say which version you use and how to reproduce the problem. Fixes go into the next release. Older releases do not get fixes.

archMonitor parses source and does not run it. External language plugins are different: `check`, `graph`, `baseline`, and `languages` run every executable named `archmonitor-plugin-*` that they find on `PATH` for a language that is not built in. It does not matter whether the config or the project uses that language. Only keep plugins you trust on `PATH`, and leave directories that others can write to out of it.
