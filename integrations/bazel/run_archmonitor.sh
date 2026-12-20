#!/bin/sh
# Thin Bazel/shell runner: locate the native binary and exec `archmonitor check`.
set -eu

binary="${ARCHMONITOR_BIN:-archmonitor}"
if [ "$binary" = "archmonitor" ]; then
  if command -v archmonitor >/dev/null 2>&1; then
    binary="$(command -v archmonitor)"
  elif [ -x "./target/release/archmonitor" ]; then
    binary="./target/release/archmonitor"
  elif [ -x "./target/debug/archmonitor" ]; then
    binary="./target/debug/archmonitor"
  fi
fi

if [ ! -x "$binary" ] && ! command -v "$binary" >/dev/null 2>&1; then
  echo "archmonitor binary not found. Put archmonitor on PATH or set ARCHMONITOR_BIN." >&2
  exit 2
fi

format="${ARCHMONITOR_FORMAT:-text}"
set -- check --format "$format"
if [ -n "${ARCHMONITOR_CONFIG:-}" ]; then
  set -- "$@" --config "$ARCHMONITOR_CONFIG"
fi
exec "$binary" "$@"
