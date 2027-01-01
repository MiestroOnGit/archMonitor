#!/usr/bin/env python3
"""Build the current documentation and one site per release tag."""

import html
import io
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import xml.etree.ElementTree as ET
from importlib import import_module
from pathlib import Path
from urllib.parse import quote

builder = import_module("build-docs-site")
ROOT = builder.ROOT
DIST = builder.DIST
SITE_URL = "https://archmonitor.miestro.dev/"


def release_tags():
    tags = subprocess.check_output(
        ["git", "tag", "--merged", "HEAD", "--sort=-version:refname", "--list", "v*"],
        cwd=ROOT, text=True,
    )
    for tag in tags.splitlines():
        if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
            continue
        # The first releases predate the HTML site.
        if subprocess.check_output(["git", "ls-tree", f"refs/tags/{tag}", "docs-site/nav.json"], cwd=ROOT):
            yield tag


def build_release(tag):
    archive = subprocess.check_output([
        "git", "archive", f"refs/tags/{tag}", "docs-site/nav.json", "docs-site/content",
        "docs-site/examples", "docs-site/assets",
    ], cwd=ROOT)
    with tempfile.TemporaryDirectory() as tmp:
        with tarfile.open(fileobj=io.BytesIO(archive)) as source:
            data = (item for item in source if item.isfile() and item.name.endswith((".html", ".json")))
            source.extractall(tmp, members=data, filter="data")
        return builder.build_site(Path(tmp) / "docs-site", DIST / tag)


def relative(target: Path, page: Path) -> str:
    return html.escape(Path(os.path.relpath(target, page.parent)).as_posix())


def page_url(page: Path) -> str:
    path = page.relative_to(DIST).as_posix()
    if page.name == "index.html":
        path = path.removesuffix("index.html")
    return SITE_URL + quote(path)


def refresh_metadata(release: Path, current: Path):
    # A tag can predate a title or description fix. Keep any other release differences intact.
    if not current.is_file():
        return
    old = release.read_text(encoding="utf-8")
    new = current.read_text(encoding="utf-8")
    metadata = re.compile(r'<title>[^<]*</title>\s*<meta name="description" content="[^"]*">')
    # Compare the pages at the same depth, but keep the release's asset URLs.
    assets = DIST / "assets"
    comparable = old.replace(f'"{relative(assets, release)}/', f'"{relative(assets, current)}/')
    updated = metadata.search(new)
    if updated and comparable != new and metadata.sub("", comparable, count=1) == metadata.sub("", new, count=1):
        release.write_text(metadata.sub(lambda _: updated.group(), old, count=1), encoding="utf-8")


def write_sitemap(pages: list[Path]):
    urls = ET.Element("urlset", xmlns="http://www.sitemaps.org/schemas/sitemap/0.9")
    for page in sorted(pages):
        url = ET.SubElement(urls, "url")
        ET.SubElement(url, "loc").text = page_url(page)
    ET.indent(urls)
    ET.ElementTree(urls).write(DIST / "sitemap.xml", encoding="utf-8", xml_declaration=True)
    (DIST / "robots.txt").write_text(f"Sitemap: {SITE_URL}sitemap.xml\n", encoding="utf-8")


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


def prepare_page(page: Path, menu: str, canonical: str):
    assets = relative(DIST / "assets", page)
    icon = relative(DIST / "favicon.ico", page)
    links = (
        f'\t<link rel="canonical" href="{html.escape(canonical)}">\n'
        f'\t<link rel="icon" href="{icon}">\n'
        f'\t<link rel="icon" type="image/svg+xml" sizes="any" href="{assets}/favicon.svg">\n'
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
    sites = {"main": DIST}
    pages = {"main": builder.build_current()}
    for tag in tags:
        sites[tag] = DIST / tag
        pages[tag] = build_release(tag)

    for version, root in sites.items():
        index = root / "index.html"
        if not index.is_file() or not index.stat().st_size:
            sys.exit(f"{version} has a missing or empty index.html")
    latest = tags[0]
    for page in pages[latest]:
        refresh_metadata(page, DIST / page.relative_to(sites[latest]))
    write_sitemap(pages[latest])
    for version, files in pages.items():
        for page in files:
            released = sites[latest] / page.relative_to(sites[version])
            canonical = page_url(released if released.is_file() else page)
            prepare_page(page, selector(sites, version, page), canonical)
        print(f"{version}: {len(files)} pages")


if __name__ == "__main__":
    main()
