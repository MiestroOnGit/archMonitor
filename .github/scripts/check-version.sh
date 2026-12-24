#!/usr/bin/env bash
# Check that every manifest names the version in Cargo.toml. With an argument,
# also check that this is the version about to be released.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
requested="${1:-${version}}"
requested="${requested#v}"
status=0

if [[ "${requested}" != "${version}" ]]; then
  echo "the release is ${requested}, but Cargo.toml says ${version}; update the version first" >&2
  status=1
fi

expect() {
  if ! grep -qF -- "$2" "$1"; then
    echo "$1 does not contain: $2" >&2
    status=1
  fi
}

expect integrations/npm/package.json "\"version\": \"${version}\""
expect integrations/gradle/build.gradle "version = \"${version}\""
expect integrations/maven/pom.xml "<version>${version}</version>"
expect integrations/maven/fixture/pom.xml "        <version>${version}</version>"
expect docs/integrations/maven.md "<version>${version}</version>"
expect docs-site/content/integrations/maven.html "&lt;version&gt;${version}&lt;/version&gt;"
expect CHANGELOG.md "## ${version}"
for file in README.md docs-site/content/ci.html docs-site/content/integrations/github-actions.html docs/integrations/github-actions.md; do
  expect "${file}" "archMonitor@v${version}"
done
expect docs/getting-started.md "a version such as \`${version}\`"
expect docs-site/content/first-check.html "ARCHMONITOR_VERSION=${version} sh"

# The crates of the workspace depend on each other by version when published.
while read -r line; do
  if [[ "${line}" != *"version = \"${version}\""* ]]; then
    echo "Cargo.toml needs version ${version} in: ${line}" >&2
    status=1
  fi
done < <(grep -F 'path = "crates/' Cargo.toml)

exit "${status}"
