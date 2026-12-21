#!/usr/bin/env bash
# Write SHA256SUMS for every packaged release archive in a directory.
set -euo pipefail

out_dir="${1:-dist}"
cd "${out_dir}"

shopt -s nullglob
archives=(archmonitor-*.tar.gz archmonitor-*.zip)
shopt -u nullglob

if ((${#archives[@]} == 0)); then
  echo "no release archives found in ${out_dir}" >&2
  exit 1
fi

IFS=$'\n' archives=($(printf '%s\n' "${archives[@]}" | sort))
unset IFS

if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "${archives[@]}" > SHA256SUMS
elif command -v shasum >/dev/null 2>&1; then
  shasum -a 256 "${archives[@]}" > SHA256SUMS
else
  echo "sha256sum or shasum is required" >&2
  exit 1
fi

printf 'Wrote %s/SHA256SUMS\n' "$(pwd)"
