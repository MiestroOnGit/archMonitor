#!/usr/bin/env bash
# Print a one-line changelog summary for the current commit.
set -euo pipefail

sha="${GITHUB_SHA:-HEAD}"
summary=""

if command -v gh >/dev/null 2>&1 && [[ -n "${GITHUB_REPOSITORY:-}" ]]; then
  summary="$(gh api "repos/${GITHUB_REPOSITORY}/commits/${sha}/pulls" --jq '.[0].title // empty' 2>/dev/null || true)"
fi

if [[ -z "${summary}" ]]; then
  summary="$(git log -1 --pretty=%s "${sha}")"
fi

summary="$(printf '%s' "${summary}" | tr '\n' ' ' | sed -E 's/[[:space:]]+/ /g; s/^ //; s/ $//')"

if [[ -z "${summary}" ]]; then
  echo "one-line changelog is empty" >&2
  exit 1
fi

printf '%s\n' "${summary}"
