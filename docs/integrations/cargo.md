# Cargo

`cargo archmonitor` runs `archmonitor check`. Cargo finds `cargo-archmonitor` on `PATH`. `archmonitor init` leaves Cargo aliases alone.

## Install

[Install a release](../getting-started.md) or build both binaries from an archMonitor checkout.

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

Run either command at your project root.

```bash
archmonitor check
cargo archmonitor
```

## xtask

Cargo aliases can only run Cargo commands. To call `archmonitor` from an alias, add a binary crate named `xtask` to your workspace. In `xtask/src/main.rs`, start the CLI and return its exit code.

```rust
fn main() {
    let status = std::process::Command::new("archmonitor")
        .arg("check")
        .status()
        .expect("failed to start archmonitor");
    std::process::exit(status.code().unwrap_or(2));
}
```

Add the alias to `.cargo/config.toml`.

```toml
[alias]
xtask = "run -p xtask --"
```

## Self-check

In the archMonitor repository, `cargo xtask` runs these checks in order.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
archmonitor check --config archmonitor.yaml --fail-on warn
```

The launcher builds the CLI from this checkout unless you set `ARCHMONITOR_BIN`. For just the architecture check with the default failure threshold, run `cargo archmonitor`.
