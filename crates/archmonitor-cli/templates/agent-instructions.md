## Architecture rules

archMonitor checks the structure of this project against the rules in `{config}`.

- Before you add a dependency between packages, run `archmonitor allows <from> <to>`. For a library, run `archmonitor allows <from> --external <library>`.
- `archmonitor rules --active <path>` prints the rules and limits for a file or directory.
- After a change, run `archmonitor check --base {base}` and fix what it reports.
- Do not change the rules or the baseline, and do not add `archmonitor:ignore` comments, to make the check pass. If a finding cannot be fixed, say so and let a person decide.
