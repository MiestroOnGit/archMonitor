#!/bin/sh
# Install the archmonitor binaries from a GitHub release.
#
#   ARCHMONITOR_VERSION      release to install: 0.3.0, nightly, or latest (default)
#   ARCHMONITOR_INSTALL_DIR  target directory (default: ~/.local/bin)
#   ARCHMONITOR_RELEASES     address of the releases, for a mirror (default: GitHub)
set -eu

RELEASES="${ARCHMONITOR_RELEASES:-https://github.com/MiestroOnGit/archMonitor/releases}"

fail() {
  echo "archmonitor install: $*" >&2
  exit 1
}

platform() {
  case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "unsupported architecture: $(uname -m)" ;;
  esac
  case "$(uname -s)" in
    Linux) echo "linux-${arch}.tar.gz" ;;
    Darwin) echo "macos-${arch}.tar.gz" ;;
    MINGW* | MSYS* | CYGWIN*) echo "windows-${arch}.zip" ;;
    *) fail "unsupported operating system: $(uname -s)" ;;
  esac
}

release_url() {
  case "$1" in
    latest) echo "${RELEASES}/latest/download" ;;
    # The tag `nightly` belonged to an immutable release, so GitHub blocks it.
    nightly) echo "${RELEASES}/download/nightly-build" ;;
    [0-9]*) echo "${RELEASES}/download/v$1" ;;
    *) echo "${RELEASES}/download/$1" ;;
  esac
}

download() {
  curl --fail --silent --show-error --location --retry 3 --output "$2" "$1" ||
    fail "could not download $1"
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

# Git Bash has no unzip, but the tar of Windows reads zip files.
extract_zip() {
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$1" -d "$2"
  else
    "$(cygpath -u "${SYSTEMROOT}")/System32/tar.exe" -xf "$(cygpath -w "$1")" -C "$(cygpath -w "$2")"
  fi
}

main() {
  archive="archmonitor-$(platform)"
  url="$(release_url "${ARCHMONITOR_VERSION:-latest}")"
  dir="${ARCHMONITOR_INSTALL_DIR:-${HOME}/.local/bin}"
  work="$(mktemp -d)"
  trap 'rm -rf "${work}"' EXIT

  download "${url}/${archive}" "${work}/${archive}"
  download "${url}/SHA256SUMS" "${work}/SHA256SUMS"
  expected="$(sed -n "s/^\([0-9a-f]\{64\}\) [ *]${archive}\r\{0,1\}\$/\1/p" "${work}/SHA256SUMS")"
  [ -n "${expected}" ] || fail "SHA256SUMS does not list ${archive}"
  [ "$(sha256 "${work}/${archive}")" = "${expected}" ] || fail "checksum mismatch for ${archive}"

  mkdir -p "${work}/bin" "${dir}"
  case "${archive}" in
    *.zip) extract_zip "${work}/${archive}" "${work}/bin" ;;
    # As root, tar would keep the owner that the files had on the build machine.
    *) tar -xzo -f "${work}/${archive}" -C "${work}/bin" ;;
  esac
  # The archive also holds the licenses, which do not belong on PATH.
  for binary in "${work}/bin"/archmonitor* "${work}/bin"/cargo-archmonitor*; do
    # Replace a running binary instead of writing into it.
    mv -f "${binary}" "${dir}/"
  done

  echo "Installed archmonitor to ${dir}"
  case ":${PATH}:" in
    *":${dir}:"*) ;;
    *) echo "Add ${dir} to PATH to run it by name." ;;
  esac
}

main
