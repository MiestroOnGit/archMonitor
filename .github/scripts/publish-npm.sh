#!/usr/bin/env bash
# Publish the npm package in the current directory. Does nothing when npm has this
# version, or when the package does not exist yet.
set -euo pipefail

version="$1"
registry="${NPM_REGISTRY:-https://registry.npmjs.org}"

# HTTP status of a path in the registry. Any answer but 200 and 404 is an error.
status() {
  local code
  code="$(curl --silent --show-error --location --retry 3 --output /dev/null --write-out '%{http_code}' \
    "${registry}/$1")"
  if [[ "${code}" != 200 && "${code}" != 404 ]]; then
    echo "${registry} answered ${code} for $1" >&2
    return 1
  fi
  echo "${code}"
}

package="$(status archmonitor)"
if [[ "${package}" == 404 ]]; then
  echo "::notice::archmonitor is not on npm yet, so publish the first version by hand. See docs/ci.md."
  exit 0
fi

release="$(status "archmonitor/${version}")"
if [[ "${release}" == 200 ]]; then
  echo "archmonitor ${version} is already published"
  exit 0
fi

channel=latest
if [[ "${version}" == *-* ]]; then
  channel=next
fi
npm publish --access public --tag "${channel}"
