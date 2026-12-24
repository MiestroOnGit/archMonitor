#!/usr/bin/env python3
"""Check and collect the licenses of the crates that the CLI is built from.

Usage:
    python3 scripts/third-party-licenses.py --check
    python3 scripts/third-party-licenses.py --output THIRD-PARTY-LICENSES.txt

archMonitor is MIT licensed and ships as a binary, so every crate in it needs a
license that allows this. `--check` fails on any other license. `--output` writes
the license texts, which have to go with each copy.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = "archmonitor-cli"

# Licenses that allow a binary under MIT. Adding one here is a legal decision.
ALLOWED = {
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "ISC",
    "MIT",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
}
MIT_TEXT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.IGNORECASE)


def shipped_crates():
    """The external crates in the binaries, for every platform."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    output = subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout
    metadata = json.loads(output)
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    members = set(metadata["workspace_members"])
    queue = [item for item in members if packages[item]["name"] == PACKAGE]
    seen = set(queue)
    while queue:
        for dependency in nodes[queue.pop()]["deps"]:
            # A kind of null is a normal dependency. Others do not ship.
            ships = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if ships and dependency["pkg"] not in seen:
                seen.add(dependency["pkg"])
                queue.append(dependency["pkg"])
    crates = [packages[item] for item in seen - members]
    return sorted(crates, key=lambda crate: (crate["name"], crate["version"]))


def is_allowed(expression):
    """Whether an SPDX expression can be met with allowed licenses alone."""
    # Older crates write `MIT/Apache-2.0` for `OR`.
    tokens = re.findall(r"\(|\)|[^\s()]+", (expression or "").replace("/", " OR "))
    position = 0

    def peek():
        return tokens[position] if position < len(tokens) else None

    def take():
        nonlocal position
        position += 1
        return tokens[position - 1]

    def single():
        if peek() is None:
            return False
        if peek() == "(":
            take()
            result = either()
            return peek() == ")" and bool(take()) and result
        name = take()
        if peek() == "WITH":
            take()
            name = f"{name} WITH {take() if peek() else ''}"
        return name in ALLOWED

    def both():
        result = single()
        while peek() == "AND":
            take()
            result = single() and result
        return result

    def either():
        result = both()
        while peek() == "OR":
            take()
            result = both() or result
        return result

    return either() and position == len(tokens)


def license_files(crate):
    """The license files of a crate, also those of C code that it bundles."""
    folder = Path(crate["manifest_path"]).parent
    found = (path for path in folder.rglob("*") if LICENSE_FILE.match(path.name))
    return sorted((path.relative_to(folder).as_posix(), path) for path in found if path.is_file())


def missing_text(crate):
    """The text for a crate that comes without a license file."""
    if crate["license"] != "MIT":
        sys.exit(f"{crate['name']} {crate['version']} has no license file; add its text by hand")
    authors = ", ".join(re.sub(r"\s*<[^>]*>", "", author) for author in crate["authors"])
    return f"Copyright (c) {authors or 'the authors of ' + crate['name']}\n\n{MIT_TEXT}"


def notices(crates):
    parts = [
        "archMonitor contains the following third-party crates.\n"
        "Each one is listed with its license and the license texts it comes with.\n"
    ]
    for crate in crates:
        parts.append("=" * 80 + "\n")
        parts.append(f"{crate['name']} {crate['version']}\nLicense: {crate['license']}\n")
        if crate["repository"]:
            parts.append(f"Source: {crate['repository']}\n")
        files = license_files(crate)
        if not files:
            parts.append(f"{missing_text(crate)}\n")
        for name, path in files:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            parts.append(f"--- {name} ---\n\n{text}\n")
    return "\n".join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="only check the licenses")
    parser.add_argument("--output", type=Path, help="write the license texts to this file")
    arguments = parser.parse_args()
    if not arguments.check and not arguments.output:
        parser.error("name --check or --output")

    crates = shipped_crates()
    refused = [crate for crate in crates if not is_allowed(crate["license"])]
    for crate in refused:
        name = f"{crate['name']} {crate['version']}"
        print(f"{name}: license {crate['license']!r} is not on the allowed list", file=sys.stderr)
    if refused:
        return 1
    if arguments.output:
        arguments.output.write_text(notices(crates), encoding="utf-8", newline="\n")
    print(f"{len(crates)} third-party crates have an allowed license")
    return 0


if __name__ == "__main__":
    sys.exit(main())
