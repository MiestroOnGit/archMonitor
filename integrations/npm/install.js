"use strict";

// Runs after `npm install`, and again from the wrapper when the package manager
// did not run it. A failed download does not fail the install, because the wrapper
// also accepts ARCHMONITOR_BIN and a binary on PATH.

const { downloadBinary } = require("./lib/download");
const { version } = require("./package.json");

const required = process.argv.includes("--required");

if (!process.env.ARCHMONITOR_BIN && !process.env.ARCHMONITOR_SKIP_DOWNLOAD) {
  // The install script reads the same variable, for a mirror of the releases.
  const mirror = process.env.ARCHMONITOR_RELEASES;
  const releases = mirror ? `${mirror}/download` : undefined;
  downloadBinary({ version, releases }).catch((error) => {
    console.warn(`archmonitor: ${error.message}`);
    if (required) {
      process.exitCode = 1;
    } else {
      console.warn("archmonitor: put the binary on PATH or set ARCHMONITOR_BIN");
    }
  });
}
