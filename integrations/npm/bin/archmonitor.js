#!/usr/bin/env node
"use strict";

// archmonitor-npm-wrapper
// Thin launcher: resolve the native binary and exec it. Analysis stays in the CLI.

const { spawnSync } = require("node:child_process");
const { resolveBinary } = require("../lib/resolve-binary");

function main(argv) {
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
    env: process.env,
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
