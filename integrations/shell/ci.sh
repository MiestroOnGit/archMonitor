#!/bin/sh
# Thin CI helper: locate archmonitor and run check.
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
  echo "archmonitor binary not found. Build with cargo build --release and put archmonitor on PATH." >&2
  exit 2
fi

exec "$binary" check "$@"
