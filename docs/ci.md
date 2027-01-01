# CI and releases

This guide covers the archMonitor repository. To check your own project, see [GitHub Actions](integrations/github-actions.md) or [Run archMonitor in CI](https://archmonitor.miestro.dev/ci.html).

## Pull requests

Open a pull request from your fork against `main`. A [code owner](../.github/CODEOWNERS) must approve it. New pushes dismiss that approval. The repository owner can merge through a pull request without review, including their own changes.

[CI](../.github/workflows/ci.yml) runs on every pull request. To reproduce the main Linux x86_64 checks locally, run these commands at the repository root.

```bash
bash .github/scripts/check-version.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked --release
export PATH="$PWD/target/release:$PATH"
archmonitor check --config archmonitor.yaml --fail-on warn
python3 scripts/verify-rule-examples.py
```

[Clippy](../clippy.toml) checks function length and nesting. archMonitor checks file, type, and cyclomatic limits. The tests include the [language and rule matrix](../crates/archmonitor-cli/tests/language_checks.rs).

A separate job builds archMonitor from the base commit and runs `check --base` with `--fail-on warn` on the proposed merge. This catches findings hidden by looser rules or new ignore comments.

CI verifies the Gradle wrapper checksum, installs Temurin 21, and tests the adapters and npm package. It runs the Gradle fixture with the committed wrapper, installs the Maven plugin before running its fixture, and builds the CMake fixture.

| Job | Coverage |
| --- | --- |
| [CI](../.github/workflows/ci.yml) | Tests, release builds, self-checks, and packaging on Linux ARM64 and Windows x86_64 and ARM64. The Linux x86_64 job packages static binaries on push. |
| [macOS](../.github/workflows/macos.yml) | The same checks on Apple Silicon and Intel. To test a branch, choose **Actions → macOS → Run workflow**. |
| Oldest supported Rust | `cargo check --workspace --locked` with `rust-version` from `Cargo.toml`. |
| [GitHub Action](integrations/github-actions.md) | Linux, Windows, and macOS use release 0.2.0. Keep that release available. |

## SCIP in change checks

Run `archmonitor index --export ../base-scip` in a trusted checkout of the merge base with dependencies installed. Export requires coverage of every checked file.

Save the directory as a build artifact. Restore it beside the current checkout. Install the current dependencies and run these commands in a trusted build environment.

```bash
archmonitor index
archmonitor check --base main --base-scip ../base-scip --verbose
```

The revisions must share at least one independent build. A build present in only one revision does not invalidate links in shared builds. If one side lacks a link for an unchanged call, both sides use source for that call.

Use `--require-scip-links` to exit `2` if either revision lacks a supported local link an active check needs. `--verbose` shows the first location for each reason and counts optional misses.

Exports include source information. Use artifacts from trusted builds. The digests check consistency, and importing a snapshot never authorizes a build.

## Merges

Pushes to `main` or `master` rerun CI and macOS checks. Both skip pushes limited to Markdown, `docs/`, `docs-site/`, `LICENSE`, or `.github/dependabot.yml`. Merging does not publish a release.

## Dependency audit

[Audit dependencies](../.github/workflows/audit.yml) runs weekly and on pull requests that change `Cargo.lock`, a `Cargo.toml`, the audit workflow, or the license script.

- `cargo audit` fails on known vulnerabilities in locked crates. New advisories can fail the job even if the code has not changed, so unrelated pull requests skip it.
- `python3 scripts/third-party-licenses.py --check` fails if a crate in the binaries has a license outside the script's list.

## Documentation site

[Publish documentation](../.github/workflows/pages.yml) builds the site when a pull request changes `docs-site/`, either docs build script, or the workflow. A push to `main` with those changes deploys `docs-site/dist/` to GitHub Pages. A successful manual release also updates the [version selector](../docs-site/README.md).

## Nightly release

[Release](../.github/workflows/release.yml) runs at 02:23 UTC. If `main` has changed since the last nightly, the workflow checks formatting, runs Clippy and tests, builds all six platforms, and replaces the `nightly-build` prerelease. The notes name the commit and the merged pull request title or commit subject.

Use `nightly` in the installer or action. Keep release immutability off so the workflow can reuse `nightly-build`. GitHub already reserved the old `nightly` tag for an immutable release.

Every release includes `SHA256SUMS` and six archives.

- `archmonitor-linux-x86_64.tar.gz`
- `archmonitor-linux-aarch64.tar.gz`
- `archmonitor-macos-aarch64.tar.gz`
- `archmonitor-macos-x86_64.tar.gz`
- `archmonitor-windows-x86_64.zip`
- `archmonitor-windows-aarch64.zip`

Each archive contains `archmonitor` and `cargo-archmonitor` (`.exe` on Windows), `LICENSE`, and `THIRD-PARTY-LICENSES.txt` with crate licenses. Linux binaries link statically with musl.

The workflow keeps intermediate artifacts for one day. If a build fails before publication, use **Re-run failed jobs** that day. After the artifacts expire, start a new run.

## Full releases

1. Check that `main` is ready and [CHANGELOG.md](../CHANGELOG.md) lists the changes under `## Unreleased`.
2. As a repository admin, choose **Actions → Release → Run workflow**. Select `main` and enter a version such as `0.9.0`. On a retry, both the original and retrying users need admin access.
3. After publication, [approve the staged npm package](#npm) if the package is already on npm.

The workflow runs [prepare-release.py](../scripts/prepare-release.py) to update versions and name the changelog section. It builds and tests that commit on all six platforms and checks that every crate packages. It then pushes the commit to `main` and publishes the version tag, release notes, and archives.

Only the push job uses the `release-main` environment. It accepts runs from `main`, stores `RELEASE_DEPLOY_KEY`, and checks the changed files before pushing. GitHub gives all write deploy keys in the repository the same exception to the pull request rule.

| If | Action |
| --- | --- |
| `main` moved during the build | Start a new run. |
| `main` already has the version but no tag | Run the release again. It can reuse that commit. |
| Upload failed after tag creation | Use **Re-run failed jobs** on the same run. |

Stable releases become `latest`. A suffix such as `-rc.1` creates a prerelease. The installer and action skip prereleases by default. npm uses `next`, and Homebrew skips them.

## Package registries

The workflow skips crates.io or Homebrew if its secret is missing. If a job stops midway, use **Re-run failed jobs**. It skips published versions.

| Registry | Secret | Before the first release |
| --- | --- | --- |
| crates.io | `CARGO_REGISTRY_TOKEN` | If the account hits the new-crate limit, request a higher limit or retry until all crates publish. |
| Homebrew | `HOMEBREW_TAP_TOKEN` | Create `homebrew-tap` under the same owner. Give the token write access to its contents. |

### npm

npm uses GitHub's workflow identity without a secret. The job stages a version. A maintainer must approve it with a second factor before it goes public.

For the first release, publish by hand.

1. Run the release workflow. The npm job skips packages that do not exist yet.
2. Check out the new tag, then sign in and publish with your second factor. Replace `<tag>` with the release tag.

   ```bash
   git fetch --tags
   git switch --detach <tag>
   cd integrations/npm
   npm login
   npm publish --access public
   ```

3. Shortly before the next release, add a trusted GitHub Actions publisher in the package settings on npmjs.com. Use owner `MiestroOnGit`, repository `archMonitor`, workflow `release.yml`, and no environment. Allow `npm stage publish` and leave `npm publish` off. If the publisher expires after two days without publishing, delete it and add it again.

For later releases, approve the version under **Staged Packages** on npmjs.com or use npm 11.15 or later.

```bash
npm stage list archmonitor
npm stage approve <stage-id>
```

To inspect or discard a staged version, use `npm stage download <stage-id>` or `npm stage reject <stage-id>`.
