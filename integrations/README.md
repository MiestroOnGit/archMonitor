# Build adapters

These adapters invoke `archmonitor check`. They look for the native binary on `PATH`, in `ARCHMONITOR_BIN`, or at a configured path.

- `npm/` — package `archmonitor` with a `bin` entry
- `gradle/` — plugin `dev.archmonitor`
- `maven/` — plugin `archmonitor-maven-plugin`
- `bazel/` — `archmonitor_test` rule
- `cmake/` — `archmonitor_check()`
- `cargo/` — Cargo subcommand notes
- `shell/` — Make and CI snippets

Wrapper smoke check:

```bash
python3 integrations/wrapper_check.py
```

User-facing docs live in [`docs/integrations`](../docs/integrations/README.md).
