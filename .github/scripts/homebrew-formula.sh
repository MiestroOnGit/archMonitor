#!/usr/bin/env bash
# Print the Homebrew formula for a release: homebrew-formula.sh 0.3.0 SHA256SUMS
set -euo pipefail

version="${1#v}"
sums="$2"
base="https://github.com/MiestroOnGit/archMonitor/releases/download/v${version}"

platform() {
  local archive="archmonitor-$1.tar.gz" sum
  sum="$(awk -v name="${archive}" '$2 == name { print $1 }' "${sums}")"
  if [[ -z "${sum}" ]]; then
    echo "${sums} does not list ${archive}" >&2
    exit 1
  fi
  printf '      url "%s/%s"\n      sha256 "%s"\n' "${base}" "${archive}" "${sum}"
}

macos_arm="$(platform macos-aarch64)"
macos_intel="$(platform macos-x86_64)"
linux_arm="$(platform linux-aarch64)"
linux_intel="$(platform linux-x86_64)"

cat <<FORMULA
# Written by .github/scripts/homebrew-formula.sh on each release.
class Archmonitor < Formula
  desc "Architecture fitness checker for many languages"
  homepage "https://github.com/MiestroOnGit/archMonitor"
  version "${version}"
  license "MIT"

  on_macos do
    on_arm do
${macos_arm}
    end
    on_intel do
${macos_intel}
    end
  end

  on_linux do
    on_arm do
${linux_arm}
    end
    on_intel do
${linux_intel}
    end
  end

  def install
    bin.install "archmonitor", "cargo-archmonitor"
  end

  test do
    system bin/"archmonitor", "rules"
  end
end
FORMULA
