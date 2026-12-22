"use strict";

const { describe, it, before, after } = require("node:test");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { archiveName, downloadBinary } = require("../lib/download");

describe("binary download", { skip: process.platform === "win32" }, () => {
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
      if (request.url === `/v1.2.3/${archiveName()}`) {
        response.end(archive);
      } else if (request.url === "/v1.2.3/SHA256SUMS") {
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

  it("names the archives of the release", () => {
    assert.equal(archiveName("darwin", "arm64"), "archmonitor-macos-aarch64.tar.gz");
    assert.equal(archiveName("win32", "x64"), "archmonitor-windows-x86_64.zip");
    assert.throws(() => archiveName("sunos", "x64"), /no archmonitor binary/);
  });
});
