#!/usr/bin/env python3
"""Build the current documentation and one site per release tag."""

import html
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "docs-site" / "dist"
BUILDER = "scripts/build-docs-site.py"


def release_tags():
    tags = subprocess.check_output(
        ["git", "tag", "--merged", "HEAD", "--sort=-version:refname", "--list", "v*"],
        cwd=ROOT, text=True,
    )
    for tag in tags.splitlines():
        if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
            continue
        # The first releases predate the HTML site.
        if subprocess.check_output(["git", "ls-tree", f"refs/tags/{tag}", BUILDER], cwd=ROOT):
            yield tag


def build_release(tag):
    # Templates, examples and the script that reads them changed together.
    archive = subprocess.check_output(["git", "archive", f"refs/tags/{tag}", "docs-site", BUILDER], cwd=ROOT)
    with tempfile.TemporaryDirectory() as tmp:
        with tarfile.open(fileobj=io.BytesIO(archive)) as source:
            source.extractall(tmp, filter="data")
        subprocess.run([sys.executable, BUILDER], cwd=tmp, check=True)
        shutil.move(Path(tmp) / "docs-site" / "dist", DIST / tag)


def relative(target: Path, page: Path) -> str:
    return html.escape(Path(os.path.relpath(target, page.parent)).as_posix())


def selector(sites: dict[str, Path], version: str, page: Path) -> str:
    path = page.relative_to(sites[version])
    options = []
    for name, root in sites.items():
        target = root / path
        attrs = " selected" if name == version else ""
        label = name
        if not target.is_file():
            target = root / "index.html"
            attrs += " data-home"
            label += " (home)"
        options.append(f'<option value="{relative(target, page)}"{attrs}>{label}</option>')
    return (
        '<select class="docs-version" aria-label="Documentation version" autocomplete="off">'
        + "".join(options) + "</select>"
    )


def add_selector(page: Path, menu: str):
    # The same header is in all the released templates, including those before the selector.
    assets = relative(DIST / "assets", page)
    links = (
        f'\t<link rel="stylesheet" href="{assets}/versions.css">\n'
        f'\t<script defer src="{assets}/versions.js"></script>\n'
    )
    tools = '<div class="header-tools">'
    markup = page.read_text(encoding="utf-8")
    if tools not in markup or "</head>" not in markup:
        raise ValueError(f"Cannot find the header in {page}")
    markup = markup.replace("</head>", links + "</head>", 1)
    markup = markup.replace(tools, menu + "\n\t\t" + tools, 1)
    page.write_text(markup, encoding="utf-8")


def main():
    tags = list(release_tags())
    if not tags:
        sys.exit("No releases with HTML documentation found. Fetch the full history and release tags.")
    subprocess.run([sys.executable, BUILDER], cwd=ROOT, check=True)
    sites = {"main": DIST}
    pages = {"main": list(DIST.rglob("*.html"))}
    for tag in tags:
        build_release(tag)
        sites[tag] = DIST / tag
        pages[tag] = list(sites[tag].rglob("*.html"))

    for version, root in sites.items():
        index = root / "index.html"
        if not index.is_file() or not index.stat().st_size:
            sys.exit(f"{version} has a missing or empty index.html")
    for version, files in pages.items():
        for page in files:
            add_selector(page, selector(sites, version, page))
        print(f"{version}: {len(files)} pages")


if __name__ == "__main__":
    main()
