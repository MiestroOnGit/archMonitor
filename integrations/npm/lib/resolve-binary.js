"use strict";

const fs = require("node:fs");
const path = require("node:path");

const WRAPPER_MARKER = "archmonitor-npm-wrapper";

function isExecutable(filePath) {
  try {
    fs.accessSync(filePath, fs.constants.X_OK);
    return fs.statSync(filePath).isFile();
  } catch {
    return false;
  }
}

function realPath(filePath) {
  try {
    return fs.realpathSync(filePath);
  } catch {
    return path.resolve(filePath);
  }
}

/**
 * Whether a file is this wrapper, or a script that starts it. npm links to the
 * wrapper itself. pnpm and Windows write a small script that names it.
 */
function looksLikeWrapper(filePath) {
  try {
    const resolved = realPath(filePath);
    if (resolved === realPath(__filename)) {
      return true;
    }
    const fd = fs.openSync(resolved, "r");
    try {
      const buf = Buffer.alloc(8192);
      const n = fs.readSync(fd, buf, 0, buf.length, 0);
      const head = buf.slice(0, n).toString("utf8");
      return head.includes(WRAPPER_MARKER) || /bin[\\/]archmonitor\.js/.test(head);
    } finally {
      fs.closeSync(fd);
    }
  } catch {
    return false;
  }
}

/** Where the install step puts the binary of this package. */
function nativeBinary() {
  const name = process.platform === "win32" ? "archmonitor.exe" : "archmonitor";
  return path.join(__dirname, "..", "native", name);
}

function pathCandidates(binaryName) {
  const pathEnv = process.env.PATH || "";
  const names =
    process.platform === "win32"
      ? [binaryName, `${binaryName}.exe`, `${binaryName}.cmd`, `${binaryName}.bat`]
      : [binaryName];
  const found = [];
  for (const dir of pathEnv.split(path.delimiter)) {
    if (!dir) {
      continue;
    }
    for (const name of names) {
      found.push(path.join(dir, name));
    }
  }
  return found;
}

function localCandidates(cwd) {
  const names =
    process.platform === "win32" ? ["archmonitor.exe", "archmonitor"] : ["archmonitor"];
  const dirs = [
    path.join(cwd, "target", "release"),
    path.join(cwd, "target", "debug"),
  ];
  const found = [];
  for (const dir of dirs) {
    for (const name of names) {
      found.push(path.join(dir, name));
    }
  }
  return found;
}

/**
 * Resolve the native archmonitor binary.
 * Order: explicit path, ARCHMONITOR_BIN, the binary downloaded on install, PATH
 * (skipping this npm wrapper),
 * then ./target/release and ./target/debug.
 */
function resolveBinary(options = {}) {
  const cwd = options.cwd || process.cwd();
  const explicit = options.explicit || process.env.ARCHMONITOR_BIN || "";
  if (explicit) {
    const resolved = path.isAbsolute(explicit) ? explicit : path.resolve(cwd, explicit);
    if (!isExecutable(resolved) && !fs.existsSync(resolved)) {
      const error = new Error(`archmonitor binary not found at ${resolved}`);
      error.code = "ARCHMONITOR_NOT_FOUND";
      throw error;
    }
    return resolved;
  }

  const native = nativeBinary();
  if (isExecutable(native)) {
    return native;
  }

  for (const candidate of pathCandidates("archmonitor")) {
    if (isExecutable(candidate) && !looksLikeWrapper(candidate)) {
      return candidate;
    }
  }

  for (const candidate of localCandidates(cwd)) {
    if (isExecutable(candidate)) {
      return candidate;
    }
  }

  const error = new Error(
    "archmonitor binary not found. Put `archmonitor` on PATH or set ARCHMONITOR_BIN. See https://github.com/MiestroOnGit/archMonitor#install."
  );
  error.code = "ARCHMONITOR_NOT_FOUND";
  throw error;
}

module.exports = {
  WRAPPER_MARKER,
  nativeBinary,
  resolveBinary,
  looksLikeWrapper,
};
