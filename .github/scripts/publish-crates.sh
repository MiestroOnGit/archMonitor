#!/usr/bin/env bash
# Publish the crates of the workspace, dependencies first. Versions that crates.io
# already has are skipped, so a run that stopped midway can be repeated.
#
#   CARGO_REGISTRY_TOKEN  token to publish with
#   DRY_RUN=1             only print what would happen
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."

index="${CRATES_INDEX:-https://index.crates.io}"

# Name and version of each crate, in an order that puts dependencies first.
crates() {
  cargo metadata --no-deps --format-version 1 --locked | python3 -c '
import json, sys

packages = {
    package["name"]: package
    for package in json.load(sys.stdin)["packages"]
    if package["publish"] != []
}
done = []

def add(name):
    if name in done:
        return
    for dependency in packages[name]["dependencies"]:
        if dependency["name"] in packages and dependency["kind"] != "dev":
            add(dependency["name"])
    done.append(name)

for name in sorted(packages):
    add(name)
for name in done:
    print(name, packages[name]["version"])
'
}

# Whether crates.io has this version. Any answer but 200 and 404 is an error.
is_published() {
  local name="$1" version="$2" body status
  body="$(mktemp)"
  status="$(curl --silent --show-error --location --retry 3 --output "${body}" --write-out '%{http_code}' \
    "${index}/${name:0:2}/${name:2:2}/${name}")"
  case "${status}" in
    200) grep -qF "\"vers\":\"${version}\"" "${body}" ;;
    404) return 1 ;;
    *)
      echo "${index} answered ${status} for ${name}" >&2
      exit 1
      ;;
  esac
}

list="$(crates)"
while read -r name version; do
  if is_published "${name}" "${version}"; then
    echo "${name} ${version} is already published"
  elif [[ -n "${DRY_RUN:-}" ]]; then
    echo "would publish ${name} ${version}"
  else
    # The release job built and verified the crates without the token. Building
    # them here would show it to the build script of every dependency.
    cargo publish --package "${name}" --locked --no-verify
  fi
done <<<"${list}"
