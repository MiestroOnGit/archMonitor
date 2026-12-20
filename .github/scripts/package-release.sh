#!/usr/bin/env bash
# Package the release CLI binaries and write checksums.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-${root}/target}"
out_dir="${1:-${root}/dist}"
archive="archmonitor-linux-x86_64.tar.gz"

mkdir -p "${out_dir}"
test -x "${target_dir}/release/archmonitor"
test -x "${target_dir}/release/cargo-archmonitor"

tar -C "${target_dir}/release" -czf "${out_dir}/${archive}" archmonitor cargo-archmonitor
(
  cd "${out_dir}"
  sha256sum "${archive}" > SHA256SUMS
)

printf 'Wrote %s and SHA256SUMS\n' "${out_dir}/${archive}"
