# CI and releases

GitHub Actions covers pull requests, merge releases, and manually triggered full releases.

## Pull requests

[`.github/workflows/ci.yml`](../.github/workflows/ci.yml) runs on every pull request. It:

- checks formatting with `cargo fmt --all -- --check`
- runs `cargo clippy --workspace --all-targets --locked -- -D warnings`
- runs `cargo test --workspace --locked`, including the language-by-rule matrix in `crates/archmonitor-cli/tests/language_checks.rs`
- builds the release binaries
- runs the repository self-check
- installs Temurin 21 and verifies adapter wrappers plus the Gradle and CMake fixtures
- runs the Gradle fixture through the committed wrapper in `integrations/gradle`

Clippy uses [`clippy.toml`](../clippy.toml) for function-length and nesting limits. File, type, and cyclomatic limits are enforced by `archmonitor check`.

## Merge releases

[`.github/workflows/release.yml`](../.github/workflows/release.yml) runs when a change lands on `main` or `master`. It checks formatting, runs Clippy, tests, builds, and publishes a prerelease tagged `dev-<full-commit-sha>`. The release body is a one-line changelog: the merged pull request title when GitHub can resolve it, otherwise the commit subject.

Merge releases attach `archmonitor-linux-x86_64.tar.gz` and `SHA256SUMS`. They are marked as prereleases and are not set as latest.

## Full releases

Full releases are manual. In GitHub, open **Actions → Release → Run workflow** and enter a version such as `0.1.0`. The workflow tests and builds again, then publishes `v0.1.0` with GitHub's generated release notes and the same Linux artifacts. Full releases are marked latest.

The workflow fails if the version is malformed or the tag already exists.
