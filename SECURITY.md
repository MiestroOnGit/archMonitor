# Security

Report a vulnerability privately through [GitHub security advisories](https://github.com/MiestroOnGit/archMonitor/security/advisories/new). Please do not open a public issue for it.

Say which version you use and how to reproduce the problem. Fixes go into the next release. Older releases do not get fixes.

archMonitor parses source and does not run it. External language plugins are different: `archmonitor check` runs an `archmonitor-plugin-<language>` executable that it finds for a configured language. Only check projects with plugins you trust.
