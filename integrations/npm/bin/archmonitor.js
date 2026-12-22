#!/usr/bin/env node
"use strict";

// archmonitor-npm-wrapper
// Thin launcher: resolve the native binary and exec it. Analysis stays in the CLI.

const { spawnSync } = require("node:child_process");
const { resolveBinary } = require("../lib/resolve-binary");

// Set for the process that this wrapper starts. If that is the wrapper again,
// going on would start one process after the other without end.
const STARTED = "ARCHMONITOR_STARTED_BY_WRAPPER";

function main(argv) {
  if (process.env[STARTED]) {
    console.error(
      "archmonitor: the `archmonitor` on PATH is this npm wrapper. Set ARCHMONITOR_BIN to the binary."
    );
    process.exit(2);
  }

  let binary;
  try {
    binary = resolveBinary();
  } catch (err) {
    console.error(err.message);
    process.exit(2);
  }

  const args = argv.length === 0 ? ["check"] : argv;
  const result = spawnSync(binary, args, {
    stdio: "inherit",
    env: { ...process.env, [STARTED]: "1" },
  });

  if (result.error) {
    console.error(`failed to exec ${binary}: ${result.error.message}`);
    process.exit(2);
  }
  if (result.signal) {
    process.exit(1);
  }
  process.exit(result.status === null ? 2 : result.status);
}

main(process.argv.slice(2));
