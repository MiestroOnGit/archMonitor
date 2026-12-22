"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { nativeBinary } = require("./resolve-binary");

const RELEASES = "https://github.com/MiestroOnGit/archMonitor/releases/download";
const PLATFORMS = { linux: "linux", darwin: "macos", win32: "windows" };
const ARCHITECTURES = { x64: "x86_64", arm64: "aarch64" };

function archiveName(platform = process.platform, arch = process.arch) {
  const os = PLATFORMS[platform];
  const cpu = ARCHITECTURES[arch];
  if (!os || !cpu) {
    throw new Error(`no archmonitor binary for ${platform} ${arch}`);
  }
  return `archmonitor-${os}-${cpu}.${os === "windows" ? "zip" : "tar.gz"}`;
}

/** The proxy for release downloads. curl reads the same variables. */
function usesProxy(env = process.env) {
  return Boolean(env.HTTPS_PROXY || env.https_proxy || env.ALL_PROXY || env.all_proxy);
}

/** The fetch of Node ignores proxy settings, so curl downloads behind a proxy. */
function curlBytes(url) {
  const flags = ["--fail", "--silent", "--show-error", "--location"];
  const result = spawnSync("curl", [...flags, url], { maxBuffer: 256 * 1024 * 1024 });
  if (result.error) {
    throw new Error(`a proxy is set, and curl is needed to use it: ${result.error.message}`);
  }
  if (result.status !== 0) {
    throw new Error(`could not download ${url}: ${result.stderr.toString("utf8").trim()}`);
  }
  return result.stdout;
}

async function fetchBytes(url) {
  if (usesProxy()) {
    return curlBytes(url);
  }
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`${url} answered ${response.status}`);
  }
  return Buffer.from(await response.arrayBuffer());
}

function expectedSum(sums, archive) {
  for (const line of sums.split(/\r?\n/)) {
    const [sum, name] = line.trim().split(/\s+\*?/);
    if (name === archive) {
      return sum;
    }
  }
  throw new Error(`SHA256SUMS does not list ${archive}`);
}

/** The tar of Windows reads zip files. The one Git puts on PATH does not. */
function tarCommand() {
  return process.platform === "win32"
    ? path.join(process.env.SystemRoot || "C:\\Windows", "System32", "tar.exe")
    : "tar";
}

/** Download the release binary of this package version and check its hash. */
async function downloadBinary({ version, releases = RELEASES, target = nativeBinary() }) {
  const archive = archiveName();
  const base = `${releases}/v${version}`;
  const [bytes, sums] = await Promise.all([
    fetchBytes(`${base}/${archive}`),
    fetchBytes(`${base}/SHA256SUMS`),
  ]);
  const actual = crypto.createHash("sha256").update(bytes).digest("hex");
  if (actual !== expectedSum(sums.toString("utf8"), archive)) {
    throw new Error(`checksum mismatch for ${archive}`);
  }
  // Unpack beside the target and move the result, so that a second process never
  // sees half a file.
  const dir = path.dirname(target);
  fs.mkdirSync(dir, { recursive: true });
  const work = fs.mkdtempSync(path.join(dir, "download-"));
  try {
    fs.writeFileSync(path.join(work, archive), bytes);
    // As root, tar would keep the owner that the files had on the build machine.
    const flags = process.platform === "win32" ? ["-x"] : ["-x", "-o"];
    const result = spawnSync(tarCommand(), [...flags, "-f", archive], {
      cwd: work,
      encoding: "utf8",
    });
    if (result.error || result.status !== 0) {
      throw new Error(`could not unpack ${archive}: ${result.error || result.stderr}`);
    }
    fs.renameSync(path.join(work, path.basename(target)), target);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
  return target;
}

module.exports = { archiveName, downloadBinary, usesProxy };
