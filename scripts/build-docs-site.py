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
EXAMPLES = SITE / "examples"

HEADING_RE = re.compile(r"<h([23])([^>]*)>(.*?)</h\1>", re.IGNORECASE | re.DOTALL)
ID_RE = re.compile(r'\bid=["\']([^"\']+)["\']')
HREF_RE = re.compile(r'''(?:href|src)=["']([^"']+)["']''', re.IGNORECASE)
TAG_RE = re.compile(r"<[^>]+>")
RESULT_RE = re.compile(r"\{\{RESULT ([a-z_]+) ([a-z]+) (pass|fail)\}\}")
FINDING_RE = re.compile(r"\{\{FINDING ([a-z_]+)\}\}")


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


def load_examples() -> dict[str, dict]:
	examples = {}
	for path in sorted(EXAMPLES.glob("*.json")):
		payload = json.loads(path.read_text(encoding="utf-8"))
		examples[payload["rule"]] = payload["languages"]
	return examples


def result_panel(pair: dict, outcome: str) -> str:
	"""Same markup as resultPanel in site.js."""
	example = pair[outcome]
	if not pair[f"expect_{outcome}"]:
		state, label = "skip", "Does not apply"
	elif outcome == "pass":
		state, label = "pass", "Passed"
	else:
		state, label = "fail", "Failed"
	return (
		f'<figure class="check-result check-result-{state}">'
		f'<figcaption><code>archmonitor check</code>'
		f'<span class="check-result-status">{label}, exit code {example["exit_code"]}</span></figcaption>'
		f'<pre><code>{html.escape(example["output"].rstrip())}</code></pre></figure>'
	)


def finding_section(pair: dict) -> str:
	"""The Java finding. site.js replaces it with the one for the selected language."""
	return (
		'<div class="rule-finding">'
		"<p>The failing Java example on this page prints:</p>"
		f'{result_panel(pair, "fail")}</div>'
	)


def language_results(lang: str, title: str, rules: list[str], examples: dict[str, dict]) -> str:
	parts = [
		"<h2>Results for each check</h2>",
		f"<p>This is what <code>archmonitor check</code> prints for a small {html.escape(title)} project that passes each check "
		"and for one that fails it, where the check applies. The projects set <code>severity: error</code> and use low limits. "
		"Follow a rule name to see the source files.</p>",
	]
	for rule in rules:
		pair = examples[rule][lang]
		parts.append(
			f'<h3 id="{rule}"><a href="../rules/{rule.replace("_", "-")}.html#examples" data-language="{lang}">'
			f"{heading_html(rule)}</a></h3>"
		)
		if pair["expect_fail"]:
			parts.append(result_panel(pair, "pass"))
			parts.append(result_panel(pair, "fail"))
		else:
			parts.append(f"<p>{html.escape(title)} has nothing for this check to report, so it never fails.</p>")
			parts.append(result_panel(pair, "pass"))
	return "\n".join(parts)


def example_search_text(page_path: str) -> str:
	if not page_path.startswith("rules/") or page_path.endswith("index.html"):
		return ""
	rule = Path(page_path).stem.replace("-", "_")
	example_path = EXAMPLES / f"{rule}.json"
	if not example_path.is_file():
		return ""
	payload = json.loads(example_path.read_text(encoding="utf-8"))
	parts = [rule, "examples", "passing", "failing"]
	for lang, pair in payload.get("languages", {}).items():
		parts.append(lang)
		parts.append(pair.get("pass", {}).get("markdown", ""))
		parts.append(pair.get("fail", {}).get("markdown", ""))
		parts.append(pair.get("fail", {}).get("output", ""))
	return " ".join(parts)


def pager_link(page: dict | None, prefix: str, label: str) -> str:
	if page is None:
		return "<span></span>"
	return f'<a href="{prefix}{page["path"]}">{label}: {html.escape(page["title"])}</a>'


def collect_links(page_path: str, markup: str) -> list[str]:
	links = []
	for href in HREF_RE.findall(markup):
		if href.startswith(("http://", "https://", "mailto:")):
			continue
		links.append(href)
	return links


def unlisted_fragments(pages: list[dict]) -> list[str]:
	"""Content that no page of nav.json uses, so the site would leave it out."""
	listed = {page["content"] for page in pages}
	found = {path.relative_to(CONTENT).as_posix() for path in CONTENT.rglob("*.html")}
	return sorted(found - listed)


def missing_anchor(built: dict[str, str], target: Path, href: str) -> bool:
	"""Whether the link names a section that its page does not have."""
	anchor = href.partition("#")[2]
	markup = built.get(target.relative_to(DIST.resolve()).as_posix())
	if not anchor or markup is None:
		return False
	return anchor not in ID_RE.findall(markup)


def resolve_link(page_path: str, href: str) -> Path:
	path = href.split("#", 1)[0]
	if not path:
		return (DIST / page_path).resolve()
	return ((DIST / page_path).parent / path).resolve()


def main() -> int:
	pages = load_nav()
	template = TEMPLATE.read_text(encoding="utf-8")
	examples = load_examples()
	rules = [
		Path(page["path"]).stem.replace("-", "_")
		for page in pages
		if page["path"].startswith("rules/") and page.get("mono")
	]
	if DIST.exists():
		shutil.rmtree(DIST)
	DIST.mkdir(parents=True)
	(DIST / ".nojekyll").write_text("", encoding="utf-8")
	shutil.copytree(SITE / "assets", DIST / "assets")
	shutil.copytree(EXAMPLES, DIST / "examples")

	errors: list[str] = [f"content fragment is not in nav.json: {path}" for path in unlisted_fragments(pages)]
	search_index = []
	built: dict[str, str] = {}

	for index, page in enumerate(pages):
		content_path = CONTENT / page["content"]
		if not content_path.is_file():
			errors.append(f"missing content fragment: {page['content']}")
			continue
		raw = content_path.read_text(encoding="utf-8")
		raw = RESULT_RE.sub(
			lambda match: result_panel(examples[match.group(1)][match.group(2)], match.group(3)), raw
		)
		raw = FINDING_RE.sub(lambda match: finding_section(examples[match.group(1)]["java"]), raw)
		if page["path"].startswith("languages/") and not page["path"].endswith("index.html"):
			raw += language_results(Path(page["path"]).stem, page["title"], rules, examples)
		if "{{RESULT" in raw or "{{FINDING" in raw:
			errors.append(f"{page['content']}: malformed RESULT or FINDING placeholder")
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
			elif missing_anchor(built, target, href):
				errors.append(f"{page_path}: no such section: {href}")

	if errors:
		for error in errors:
			print(error, file=sys.stderr)
		return 1

	print(f"built {len(built)} pages into {DIST}")
	return 0


if __name__ == "__main__":
	sys.exit(main())
