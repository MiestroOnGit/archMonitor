"use strict";

const { describe, it, before, after } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { resolveBinary } = require("../lib/resolve-binary");

const binJs = path.join(__dirname, "..", "bin", "archmonitor.js");

function writeFakeBinary(dir, logFile) {
  const fake = path.join(dir, "archmonitor");
  const script = `#!/bin/sh
printf '%s\\n' "$@" > "${logFile}"
exit "\${ARCHMONITOR_FAKE_EXIT:-0}"
`;
  fs.writeFileSync(fake, script, { mode: 0o755 });
  return fake;
}

describe("npm wrapper", () => {
  let tmp;
  let logFile;
  let fake;

  before(() => {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "archmonitor-npm-"));
    logFile = path.join(tmp, "argv.log");
    fake = writeFakeBinary(tmp, logFile);
  });

  after(() => {
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it("resolves ARCHMONITOR_BIN", () => {
    const resolved = resolveBinary({ explicit: fake, cwd: tmp });
    assert.equal(resolved, fake);
  });

  it("execs the native binary with check", () => {
    const result = spawnSync(process.execPath, [binJs, "check", "--format", "json"], {
      encoding: "utf8",
      env: {
        ...process.env,
        ARCHMONITOR_BIN: fake,
        ARCHMONITOR_FAKE_EXIT: "0",
      },
    });
    assert.equal(result.status, 0, result.stderr);
    const argv = fs.readFileSync(logFile, "utf8").trim().split("\n");
    assert.deepEqual(argv, ["check", "--format", "json"]);
  });

  it("defaults to check when given no arguments", () => {
    const result = spawnSync(process.execPath, [binJs], {
      encoding: "utf8",
      env: {
        ...process.env,
        ARCHMONITOR_BIN: fake,
      },
    });
    assert.equal(result.status, 0, result.stderr);
    const argv = fs.readFileSync(logFile, "utf8").trim().split("\n");
    assert.deepEqual(argv, ["check"]);
  });

  it("skips scripts on PATH that start the wrapper", { skip: process.platform === "win32" }, () => {
    // What pnpm writes to node_modules/.bin.
    const shim = path.join(tmp, "shim");
    fs.mkdirSync(shim);
    fs.writeFileSync(
      path.join(shim, "archmonitor"),
      `#!/bin/sh\nexec node "$basedir/../archmonitor/bin/archmonitor.js" "$@"\n`,
      { mode: 0o755 }
    );
    const PATH = [shim, tmp, process.env.PATH].join(path.delimiter);
    const result = spawnSync(process.execPath, [binJs, "rules"], {
      encoding: "utf8",
      env: { ...process.env, PATH },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(fs.readFileSync(logFile, "utf8").trim(), "rules");
  });

  it("does not start itself again", { skip: process.platform === "win32" }, () => {
    const loop = path.join(tmp, "loop");
    fs.writeFileSync(loop, `#!/bin/sh\nexec "${process.execPath}" "${binJs}" "$@"\n`, {
      mode: 0o755,
    });
    const result = spawnSync(process.execPath, [binJs], {
      encoding: "utf8",
      env: { ...process.env, ARCHMONITOR_BIN: loop },
      timeout: 20000,
    });
    assert.equal(result.status, 2);
    assert.match(result.stderr, /Set ARCHMONITOR_BIN/);
  });

  it("forwards the CLI exit code", () => {
    const result = spawnSync(process.execPath, [binJs, "check"], {
      encoding: "utf8",
      env: {
        ...process.env,
        ARCHMONITOR_BIN: fake,
        ARCHMONITOR_FAKE_EXIT: "1",
      },
    });
    assert.equal(result.status, 1);
  });
});
