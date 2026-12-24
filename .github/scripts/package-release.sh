#!/usr/bin/env bash
# Package the release CLI binaries for one target platform.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-${root}/target}"
out_dir="${1:-${root}/dist}"
target="${2:-}"

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${arch}" in
    x86_64 | amd64) arch="x86_64" ;;
    aarch64 | arm64) arch="aarch64" ;;
    *)
      echo "unsupported architecture: ${arch}" >&2
      exit 1
      ;;
  esac
  case "${os}" in
    Linux) echo "linux-${arch}" ;;
    Darwin) echo "macos-${arch}" ;;
    MINGW* | MSYS* | CYGWIN*) echo "windows-${arch}" ;;
    *)
      echo "unsupported operating system: ${os}" >&2
      exit 1
      ;;
  esac
}

if [[ -z "${target}" ]]; then
  target="$(detect_target)"
fi

exe=""
archive_ext="tar.gz"
if [[ "${target}" == windows-* ]]; then
  exe=".exe"
  archive_ext="zip"
fi

bin_dir="${target_dir}/release"
cli="${bin_dir}/archmonitor${exe}"
cargo_cli="${bin_dir}/cargo-archmonitor${exe}"
archive="archmonitor-${target}.${archive_ext}"

test -f "${cli}"
test -f "${cargo_cli}"
if [[ -z "${exe}" ]]; then
  test -x "${cli}"
  test -x "${cargo_cli}"
fi

# The licenses of archMonitor and of the crates in it have to go with each copy.
python="$(command -v python3 || command -v python)"
cp "${root}/LICENSE" "${bin_dir}/LICENSE"
"${python}" "${root}/scripts/third-party-licenses.py" --output "${bin_dir}/THIRD-PARTY-LICENSES.txt"
files=("archmonitor${exe}" "cargo-archmonitor${exe}" LICENSE THIRD-PARTY-LICENSES.txt)

mkdir -p "${out_dir}"
out_dir="$(cd "${out_dir}" && pwd)"
archive_path="${out_dir}/${archive}"
rm -f "${archive_path}"

if [[ "${archive_ext}" == "zip" ]]; then
  if command -v zip >/dev/null 2>&1; then
    (
      cd "${bin_dir}"
      zip -q -X "${archive_path}" "${files[@]}"
    )
  elif command -v 7z >/dev/null 2>&1; then
    (
      cd "${bin_dir}"
      7z a -tzip "${archive_path}" "${files[@]}" >/dev/null
    )
  elif command -v 7z.exe >/dev/null 2>&1; then
    (
      cd "${bin_dir}"
      7z.exe a -tzip "${archive_path}" "${files[@]}" >/dev/null
    )
  else
    powershell.exe -NoProfile -Command \
      "Compress-Archive -Force -Path '$(cygpath -w "${cli}")','$(cygpath -w "${cargo_cli}")','$(cygpath -w "${bin_dir}/LICENSE")','$(cygpath -w "${bin_dir}/THIRD-PARTY-LICENSES.txt")' -DestinationPath '$(cygpath -w "${archive_path}")'"
  fi
else
  # The user of the build machine means nothing where the archive is unpacked.
  if [[ "$(tar --version)" == *GNU* ]]; then
    owner=(--owner=0 --group=0 --numeric-owner)
  else
    owner=(--uid 0 --gid 0 --numeric-owner)
  fi
  tar "${owner[@]}" -C "${bin_dir}" -czf "${archive_path}" "${files[@]}"
fi

printf 'Wrote %s\n' "${archive_path}"
