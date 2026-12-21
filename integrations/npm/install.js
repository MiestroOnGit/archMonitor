"use strict";

// Runs after `npm install`. A failed download does not fail the install, because
// the wrapper also accepts ARCHMONITOR_BIN and a binary on PATH.

const { downloadBinary } = require("./lib/download");
const { version } = require("./package.json");

if (!process.env.ARCHMONITOR_BIN && !process.env.ARCHMONITOR_SKIP_DOWNLOAD) {
  downloadBinary({ version }).catch((error) => {
    console.warn(`archmonitor: ${error.message}`);
    console.warn("archmonitor: put the binary on PATH or set ARCHMONITOR_BIN");
  });
}
