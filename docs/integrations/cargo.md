# Cargo

Cargo projects invoke the same CLI. Install the archMonitor binaries, then run either command:

```bash
archmonitor check
cargo archmonitor
```

`cargo archmonitor` is the Cargo subcommand provided by the `cargo-archmonitor` binary. Cargo looks for that binary on `PATH` and runs `archmonitor check`. Analysis stays in the CLI.

Cargo aliases can only expand to other Cargo commands. They cannot launch `archmonitor` directly. Use the installed `cargo-archmonitor` subcommand or an `xtask` launcher.

## Install

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

That directory should contain both `archmonitor` and `cargo-archmonitor`.

## xtask

A workspace `xtask` binary can exec the CLI:

```rust
fn main() {
    let status = std::process::Command::new("archmonitor")
        .arg("check")
        .status()
        .expect("failed to start archmonitor");
    std::process::exit(status.code().unwrap_or(2));
}
```

Add the alias to `.cargo/config.toml`:

```toml
[alias]
xtask = "run -p xtask --"
```

```bash
cargo xtask
```

Keep the xtask as a launcher. Architecture analysis stays in `archmonitor check`.

## Self-check

From the archMonitor repository:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo archmonitor
cargo xtask
archmonitor check --config archmonitor.yaml
```

This repository ships `cargo-archmonitor` from the CLI crate, and `.cargo/config.toml` maps `cargo xtask` to the `xtask` launcher. `cargo xtask` runs rustfmt, Clippy, then `archmonitor check --config archmonitor.yaml`. After `cargo build`, put the target directory on `PATH` or run `cargo xtask`. Those runs use the built-in Rust frontend against this workspace.

`archmonitor init` does not write a Cargo alias. After init, run `cargo archmonitor` or `archmonitor check`.
