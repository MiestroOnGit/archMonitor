#!/usr/bin/env python3
"""Build the archMonitor documentation site from HTML fragments."""

from __future__ import annotations

import html
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "docs-site"
DIST = SITE / "dist"
CONTENT = SITE / "content"
TEMPLATE = SITE / "template.html"
NAV_PATH = SITE / "nav.json"

HEADING_RE = re.compile(r"<h([23])([^>]*)>(.*?)</h\1>", re.IGNORECASE | re.DOTALL)
ID_RE = re.compile(r'\bid=["\']([^"\']+)["\']')
HREF_RE = re.compile(r'''(?:href|src)=["']([^"']+)["']''', re.IGNORECASE)
TAG_RE = re.compile(r"<[^>]+>")


def slugify(text: str) -> str:
	plain = TAG_RE.sub("", text)
	plain = html.unescape(plain).strip().lower()
	plain = re.sub(r"[^a-z0-9]+", "-", plain).strip("-")
	return plain or "section"


def root_prefix(page_path: str) -> str:
	depth = page_path.count("/")
	return "../" * depth


def heading_html(title: str) -> str:
	return html.escape(title).replace("_", "_<wbr>")


def load_nav() -> list[dict]:
	data = json.loads(NAV_PATH.read_text(encoding="utf-8"))
	pages = []
	for group in data["groups"]:
		for page in group["pages"]:
			pages.append({**page, "group": group["title"]})
	return pages


def add_heading_ids(content: str) -> tuple[str, list[tuple[str, str, str]]]:
	toc: list[tuple[str, str, str]] = []
	used: set[str] = set()

	def replace(match: re.Match[str]) -> str:
		level, attrs, inner = match.group(1), match.group(2), match.group(3)
		found = ID_RE.search(attrs)
		heading_id = found.group(1) if found else slugify(inner)
		base = heading_id
		suffix = 2
		while heading_id in used:
			heading_id = f"{base}-{suffix}"
			suffix += 1
		used.add(heading_id)
		if not found:
			attrs = f'{attrs} id="{heading_id}"'
		toc.append((level, heading_id, TAG_RE.sub("", inner).strip()))
		return f"<h{level}{attrs}>{inner}</h{level}>"

	return HEADING_RE.sub(replace, content), toc


def render_nav(pages: list[dict], current: str, prefix: str) -> str:
	groups: dict[str, list[dict]] = {}
	for page in pages:
		groups.setdefault(page["group"], []).append(page)
	parts = []
	for title, items in groups.items():
		heading = html.escape(title)
		listed = items
		if items and items[0]["title"] == title:
			index_page = items[0]
			current_attr = ' aria-current="page"' if index_page["path"] == current else ""
			heading = (
				f'<a href="{prefix}{index_page["path"]}"{current_attr}>{heading}</a>'
			)
			listed = items[1:]
		links = []
		for page in listed:
			current_attr = ' aria-current="page"' if page["path"] == current else ""
			label = html.escape(page["title"])
			if page.get("mono"):
				label = f'<span class="rule-id">{label}</span>'
			links.append(
				f'<li><a href="{prefix}{page["path"]}"{current_attr}>{label}</a></li>'
			)
		parts.append(
			f'<div class="nav-group"><h2>{heading}</h2><ul>{"".join(links)}</ul></div>'
		)
	return "\n".join(parts)


def render_toc(toc: list[tuple[str, str, str]]) -> str:
	if not toc:
		return "<p>This page has no subsections.</p>"
	items = []
	for level, heading_id, text in toc:
		indent = ' class="toc-sub"' if level == "3" else ""
		items.append(f'<li{indent}><a href="#{heading_id}">{html.escape(text)}</a></li>')
	return f"<ul>{''.join(items)}</ul>"


def example_search_text(page_path: str) -> str:
	if not page_path.startswith("rules/") or page_path.endswith("index.html"):
		return ""
	rule = Path(page_path).stem.replace("-", "_")
	example_path = SITE / "examples" / f"{rule}.json"
	if not example_path.is_file():
		return ""
	payload = json.loads(example_path.read_text(encoding="utf-8"))
	parts = [rule, "examples", "passing", "failing"]
	for lang, pair in payload.get("languages", {}).items():
		parts.append(lang)
		parts.append(pair.get("pass", {}).get("markdown", ""))
		parts.append(pair.get("fail", {}).get("markdown", ""))
	return " ".join(parts)


def pager_link(page: dict | None, prefix: str, label: str) -> str:
	if page is None:
		return "<span></span>"
	return f'<a href="{prefix}{page["path"]}">{label}: {html.escape(page["title"])}</a>'


def collect_links(page_path: str, markup: str) -> list[str]:
	links = []
	for href in HREF_RE.findall(markup):
		if href.startswith(("http://", "https://", "mailto:", "#")):
			continue
		links.append(href)
	return links


def resolve_link(page_path: str, href: str) -> Path:
	base = (DIST / page_path).parent
	target = (base / href.split("#", 1)[0]).resolve()
	return target


def main() -> int:
	pages = load_nav()
	template = TEMPLATE.read_text(encoding="utf-8")
	if DIST.exists():
		shutil.rmtree(DIST)
	DIST.mkdir(parents=True)
	(DIST / ".nojekyll").write_text("", encoding="utf-8")
	shutil.copytree(SITE / "assets", DIST / "assets")
	examples_src = SITE / "examples"
	if examples_src.is_dir():
		shutil.copytree(examples_src, DIST / "examples")

	errors: list[str] = []
	search_index = []
	built: dict[str, str] = {}

	for index, page in enumerate(pages):
		content_path = CONTENT / page["content"]
		if not content_path.is_file():
			errors.append(f"missing content fragment: {page['content']}")
			continue
		raw = content_path.read_text(encoding="utf-8")
		content, toc = add_heading_ids(raw)
		prefix = root_prefix(page["path"])
		prev_page = pages[index - 1] if index else None
		next_page = pages[index + 1] if index + 1 < len(pages) else None
		markup = (
			template.replace("{{TITLE}}", html.escape(page["title"]))
			.replace("{{HEADING}}", heading_html(page["title"]))
			.replace("{{DESCRIPTION}}", html.escape(page.get("description", page["title"])))
			.replace("{{ROOT}}", prefix)
			.replace("{{NAV}}", render_nav(pages, page["path"], prefix))
			.replace("{{TOC}}", render_toc(toc))
			.replace("{{CONTENT}}", content)
			.replace("{{PREV}}", pager_link(prev_page, prefix, "Previous"))
			.replace("{{NEXT}}", pager_link(next_page, prefix, "Next"))
		)
		out_path = DIST / page["path"]
		out_path.parent.mkdir(parents=True, exist_ok=True)
		out_path.write_text(markup, encoding="utf-8")
		built[page["path"]] = markup
		text = TAG_RE.sub(" ", content)
		text = html.unescape(text)
		example_text = example_search_text(page["path"])
		search_index.append(
			{
				"title": page["title"],
				"path": page["path"],
				"text": f"{page['title']} {page['group']} {text} {example_text}".lower(),
			}
		)

	index_js = "window.ARCHMONITOR_SEARCH = " + json.dumps(search_index, indent=2) + ";\n"
	(DIST / "assets" / "search-index.js").write_text(index_js, encoding="utf-8")

	for page_path, markup in built.items():
		for href in collect_links(page_path, markup):
			target = resolve_link(page_path, href)
			try:
				target.relative_to(DIST.resolve())
			except ValueError:
				errors.append(f"{page_path}: link leaves the site: {href}")
				continue
			if not target.exists():
				errors.append(f"{page_path}: broken link: {href}")

	if errors:
		for error in errors:
			print(error, file=sys.stderr)
		return 1

	print(f"built {len(built)} pages into {DIST}")
	return 0


if __name__ == "__main__":
	sys.exit(main())
