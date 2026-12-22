"use strict";

const { describe, it, before, after } = require("node:test");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { spawn, spawnSync } = require("node:child_process");
const { archiveName, downloadBinary, usesProxy } = require("../lib/download");

describe("binary download", { skip: process.platform === "win32" }, () => {
  // The server of these tests is on this machine.
  for (const name of ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]) {
    delete process.env[name];
  }

  let tmp;
  let server;
  let releases;
  let sums;
  let archive;

  before(async () => {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "archmonitor-download-"));
    fs.writeFileSync(path.join(tmp, "archmonitor"), "#!/bin/sh\necho hi\n", { mode: 0o755 });
    spawnSync("tar", ["-czf", "release.tar.gz", "archmonitor"], { cwd: tmp });
    archive = fs.readFileSync(path.join(tmp, "release.tar.gz"));
    const sum = crypto.createHash("sha256").update(archive).digest("hex");
    sums = `${sum}  ${archiveName()}\n`;
    server = http.createServer((request, response) => {
      const url = request.url.replace("/download/", "/");
      if (url === `/v1.2.3/${archiveName()}`) {
        response.end(archive);
      } else if (url === "/v1.2.3/SHA256SUMS") {
        response.end(sums);
      } else {
        response.statusCode = 404;
        response.end();
      }
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    releases = `http://127.0.0.1:${server.address().port}`;
  });

  after(() => {
    server.close();
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it("unpacks the binary of its version", async () => {
    const target = path.join(tmp, "native", "archmonitor");
    await downloadBinary({ version: "1.2.3", releases, target });
    assert.equal(spawnSync(target, { encoding: "utf8" }).stdout, "hi\n");
    assert.deepEqual(fs.readdirSync(path.dirname(target)), ["archmonitor"]);
  });

  it("gives the binary to the user who installs", { skip: process.getuid?.() !== 0 }, async () => {
    const flags = ["--owner=1001", "--group=1001"];
    spawnSync("tar", [...flags, "-czf", "owned.tar.gz", "archmonitor"], { cwd: tmp });
    archive = fs.readFileSync(path.join(tmp, "owned.tar.gz"));
    const good = sums;
    const sum = crypto.createHash("sha256").update(archive).digest("hex");
    sums = `${sum}  ${archiveName()}\n`;
    const target = path.join(tmp, "owned", "archmonitor");
    await downloadBinary({ version: "1.2.3", releases, target });
    sums = good;
    archive = fs.readFileSync(path.join(tmp, "release.tar.gz"));
    assert.equal(fs.statSync(target).uid, 0);
  });

  it("rejects a wrong checksum and a missing release", async () => {
    const target = path.join(tmp, "bad", "archmonitor");
    const good = sums;
    sums = `${"0".repeat(64)}  ${archiveName()}\n`;
    await assert.rejects(downloadBinary({ version: "1.2.3", releases, target }), /checksum/);
    sums = good;
    await assert.rejects(downloadBinary({ version: "9.9.9", releases, target }), /404/);
    assert.equal(fs.existsSync(target), false);
  });

  it("downloads on the first run when no install step ran", async () => {
    const app = path.join(tmp, "app");
    fs.cpSync(path.join(__dirname, ".."), app, { recursive: true });
    fs.rmSync(path.join(app, "native"), { recursive: true, force: true });
    const manifest = path.join(app, "package.json");
    const pkg = JSON.parse(fs.readFileSync(manifest, "utf8"));
    fs.writeFileSync(manifest, JSON.stringify({ ...pkg, version: "1.2.3" }));
    // This process serves the files, so it must not wait in spawnSync.
    const run = (extra) =>
      new Promise((resolve) => {
        const env = { ...process.env, ARCHMONITOR_RELEASES: releases, ...extra };
        const child = spawn(process.execPath, [path.join(app, "bin/archmonitor.js")], {
          cwd: tmp,
          env,
        });
        let stdout = "";
        let stderr = "";
        child.stdout.on("data", (data) => (stdout += data));
        child.stderr.on("data", (data) => (stderr += data));
        child.on("close", (status) => resolve({ status, stdout, stderr }));
      });

    const skipped = await run({ ARCHMONITOR_SKIP_DOWNLOAD: "1" });
    assert.equal(skipped.status, 2);
    const missing = await run({ ARCHMONITOR_RELEASES: `${releases}/none` });
    assert.equal(missing.status, 2);
    assert.match(missing.stderr, /answered 404/);

    const first = await run({});
    assert.deepEqual([first.status, first.stdout], [0, "hi\n"], first.stderr);
    const second = await run({ ARCHMONITOR_RELEASES: "http://127.0.0.1:1" });
    assert.deepEqual([second.status, second.stdout, second.stderr], [0, "hi\n", ""]);
  });

  it("uses curl behind a proxy", () => {
    assert.equal(usesProxy({}), false);
    assert.equal(usesProxy({ https_proxy: "http://proxy" }), true);
  });

  it("names the archives of the release", () => {
    assert.equal(archiveName("darwin", "arm64"), "archmonitor-macos-aarch64.tar.gz");
    assert.equal(archiveName("win32", "x64"), "archmonitor-windows-x86_64.zip");
    assert.throws(() => archiveName("sunos", "x64"), /no archmonitor binary/);
  });
});
