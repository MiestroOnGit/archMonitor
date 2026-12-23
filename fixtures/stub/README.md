# Stub language fixture

This sample is the executable companion to [`docs/plugin-guide.md`](../../docs/plugin-guide.md).

The stub language is implemented by [`crates/lang-stub`](../../crates/lang-stub). Rust is a built-in analyzed language (`crates/lang-rust`), not this stub.

Contract used here:

- Language id: `stub`
- File extension: `.stub`
- Packages: one package per directory
- Types, edges, implementations, and injections: empty in the current stub

`pass/` keeps each directory small. `fail/` puts four `.stub` files in one directory, which `max_package_width` reports.

`archmonitor-plugin-stub` is a teaching binary for the external plugin protocol. It reads a `PluginRequest` JSON document on stdin and writes `PluginResponse` JSON on stdout.
