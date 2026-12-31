# CI and releases

GitHub Actions checks pull requests and merges, rebuilds the nightly release once a night, and makes full releases when you start them.

## Pull requests

Open a pull request from your fork against `main`. A [code owner](../.github/CODEOWNERS) has to approve it. If you push more changes, GitHub dismisses the approval. The repository owner can merge through a pull request without a review, including on their own changes.

[`.github/workflows/ci.yml`](../.github/workflows/ci.yml) runs on every pull request. The Linux x86_64 job:

- checks that the committed Gradle wrapper is a jar that Gradle released
- checks that every manifest names the version in `Cargo.toml`
- checks formatting with `cargo fmt --all -- --check`
- runs `cargo clippy --workspace --all-targets --locked -- -D warnings`
- runs `cargo test --workspace --locked`, including the language-by-rule matrix in `crates/archmonitor-cli/tests/language_checks.rs`
- builds the release binaries
- runs the repository self-check, which fails on warnings as well as errors
- checks the change against the commit before it, with an archMonitor built from that commit, so that a loosened rule or a new ignore comment does not make the self-check pass
- checks that the rule examples in the docs still print what they record, with `scripts/verify-rule-examples.py`
- installs Temurin 21 and verifies adapter wrappers, the npm package, and the Gradle, Maven, and CMake fixtures
- runs the Gradle fixture through the committed wrapper in `integrations/gradle`
- installs the Maven plugin in `integrations/maven` before it runs the Maven fixture

The same workflow also tests, builds, self-checks, and packages these platforms:

- Linux ARM64 (`linux-aarch64`)
- Windows x86_64 (`windows-x86_64`)
- Windows ARM64 (`windows-aarch64`)

Two more jobs build with the oldest supported Rust version (`rust-version` in `Cargo.toml`) and run the [GitHub Action](integrations/github-actions.md) on Linux and Windows. The action installs release 0.2.0 there and on macOS, so do not delete that release.

## SCIP in change checks

To compare indexed calls across separate jobs, restore dependencies and run this in a trusted checkout of the merge base.

```bash
archmonitor index --export ../base-scip
```

Save the new directory as a build artifact. The export requires coverage of all checked files. Restore it beside the current checkout, install the current dependencies and run the following in a trusted build environment.

```bash
archmonitor index
archmonitor check --base main --base-scip ../base-scip --verbose
```

If a build appears in only one revision, independent builds common to both keep their links. An explicit comparison needs at least one such build. A missing link for an unchanged call makes both revisions use source for that call.

Add `--require-scip-links` to exit `2` when an active check needs a supported local link that either revision lacks. Use `--verbose` to see the first location for each reason and how many misses are optional.

An export includes source information and should come only from a trusted build. Its digests check consistency. The export grants no permission to run a build.

## Merges

When a change lands on `main` or `master`, `ci.yml` runs again, and the Linux x86_64 job also builds and packages the static binaries. The macOS checks below run too. Merges that only touch documentation skip both. A merge does not publish a release.

## Dependency audit

[`.github/workflows/audit.yml`](../.github/workflows/audit.yml) runs `cargo audit` once a week, and on pull requests that change `Cargo.lock` or a `Cargo.toml`. It fails when a crate in `Cargo.lock` has a known vulnerability. A new advisory can fail it without any change in the repository, so it is a workflow of its own and other pull requests do not wait for it.

The same workflow runs `python3 scripts/third-party-licenses.py --check`. It fails when a crate in the binaries has a license that is not on the list in that script.

## macOS

Pull requests do not run on macOS. GitHub gives an account five macOS jobs at once, so several open pull requests would wait on each other.

After a merge, [`.github/workflows/macos.yml`](../.github/workflows/macos.yml) tests, builds, self-checks, and packages on Apple Silicon and Intel, and runs the GitHub Action on macOS.

To test a branch on macOS before merging it, open **Actions → macOS → Run workflow** and pick the branch. Do this for changes to file paths, plugins, or `install.sh`. The branch has to contain `macos.yml`.

Clippy uses [`clippy.toml`](../clippy.toml) for function-length and nesting limits. File, type, and cyclomatic limits are enforced by `archmonitor check`.

## Documentation site

[`.github/workflows/pages.yml`](../.github/workflows/pages.yml) builds the HTML site when a pull request changes `docs-site/`, either docs build script or the workflow itself. On a push to `main` with any of those changes, it also deploys `docs-site/dist/` to GitHub Pages. After a successful manual release it runs again to add the new tag to the [version selector](../docs-site/README.md).

## Nightly release

[`.github/workflows/release.yml`](../.github/workflows/release.yml) runs every night at 02:23 UTC. If `main` has changed since the last nightly, it checks formatting, runs Clippy, tests, builds each release platform, and replaces the prerelease with the tag `nightly-build`. The release body names the commit and the merged pull request title, or the commit subject when there is no pull request.

The install script and the GitHub Action call this release `nightly`. Leave release immutability off in the repository settings. GitHub does not let the tag of an immutable release be used again, so the next nightly would fail. That is why the tag is no longer `nightly`.

Every release attaches these archives and `SHA256SUMS`:

- `archmonitor-linux-x86_64.tar.gz`
- `archmonitor-linux-aarch64.tar.gz`
- `archmonitor-macos-aarch64.tar.gz`
- `archmonitor-macos-x86_64.tar.gz`
- `archmonitor-windows-x86_64.zip`
- `archmonitor-windows-aarch64.zip`

Each archive contains `archmonitor` and `cargo-archmonitor` (`.exe` on Windows), `LICENSE`, and `THIRD-PARTY-LICENSES.txt` with the license texts of the crates in the binaries. The Linux binaries are linked statically with musl.

The jobs pass the archives to each other as workflow artifacts, which GitHub deletes after one day. If a run fails before it makes the release, use **Re-run failed jobs** on the same day. After that, start the workflow again.

## Full releases

Check that `main` has everything you want to ship and that `## Unreleased` in [CHANGELOG.md](../CHANGELOG.md) lists the changes. Open **Actions → Release → Run workflow**, leave the branch on `main`, and enter the version, such as `0.9.0`.

The Release workflow requires repository admin access. On a retry, it checks both the person who started the run and the person who retried it.

The workflow runs [`scripts/prepare-release.py`](../scripts/prepare-release.py) to set the version and name the changelog section. It builds and tests that commit on all six platforms and checks that every crate packages. Once those checks pass, it pushes the commit directly to `main` and publishes `v0.9.0` with GitHub's generated release notes and the archives.

Only the job that pushes the version uses the `release-main` environment. It accepts runs from the `main` branch and stores the write deploy key as `RELEASE_DEPLOY_KEY`. The job checks which files changed before it pushes. GitHub gives every write deploy key in the repository the same exception to the pull request rule.

If `main` moves during the build, start a new run. If the version is already on `main` and has no tag, the workflow can release it without another commit. If an upload fails after GitHub creates the tag, use **Re-run failed jobs** on the same run.

Full releases are marked latest. A version with a suffix, such as `0.4.0-rc.1`, becomes a prerelease instead, so the install script and the action do not pick it up. npm gets it under the tag `next`, and the Homebrew tap does not get it.

## Package registries

When a registry job stops midway, use **Re-run failed jobs**. It skips what is already published.

A full release also publishes to each registry whose secret exists in the repository settings. Without the secret, that registry is skipped.

| Registry | Secret | Before the first release |
| --- | --- | --- |
| crates.io | `CARGO_REGISTRY_TOKEN` | crates.io limits how many new crates one account can publish at once. Ask crates.io for a higher limit, or repeat the job until all are out. |
| Homebrew | `HOMEBREW_TAP_TOKEN` | Create the repository `homebrew-tap` under the same owner. The token needs write access to its contents. |

### npm

npm needs no secret. It trusts the release workflow of this repository, which it recognizes by the identity that GitHub gives the job. The workflow only stages a version. It is not public until a maintainer approves it with a second factor, so a compromised workflow cannot publish on its own.

The package has to exist first, so publish the first version by hand:

1. Run the release workflow. The npm job skips itself while the package does not exist.
2. Check out the new tag and publish from your computer. npm asks for your second factor.

   ```bash
   git fetch --tags && git checkout v0.3.0
   cd integrations/npm && npm login && npm publish --access public
   ```

3. Shortly before the next release, open the settings of the package on npmjs.com and add a trusted publisher for GitHub Actions: user `MiestroOnGit`, repository `archMonitor`, workflow `release.yml`, no environment. Allow it to run `npm stage publish`, and leave `npm publish` off.

npm drops a trusted publisher that has not published within two days. If that happens, delete it and add it again.

After each release, approve the staged version under **Staged Packages** on npmjs.com, or with npm 11.15 or later:

```bash
npm stage list archmonitor
npm stage approve <stage-id>
```

To look at the files first, run `npm stage download <stage-id>`. To discard the version, run `npm stage reject <stage-id>`.
