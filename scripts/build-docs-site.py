#!/usr/bin/env python3
"""Build the archMonitor documentation site from HTML fragments."""

from __future__ import annotations

import html
import json
import math
import re
import shutil
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "docs-site"
DIST = SITE / "dist"
TEMPLATE = SITE / "template.html"
CSS_PARTS = (
	"tokens.css", "base.css", "layout.css", "prose.css",
	"header.css", "navigation.css", "code.css", "examples.css", "cost.css",
)

HEADING_RE = re.compile(r"<h([23])([^>]*)>(.*?)</h\1>", re.IGNORECASE | re.DOTALL)
ID_RE = re.compile(r'\bid=["\']([^"\']+)["\']')
HREF_RE = re.compile(r'''(?:href|src)=["']([^"']+)["']''', re.IGNORECASE)
TAG_RE = re.compile(r"<[^>]+>")
# These rules compare two versions, so no single tree can pass or fail them, and a check
# without `--base` spends no time on them.
COMPARING = {"weakened_tests", "missed_edits"}
RESULT_RE = re.compile(r"\{\{RESULT ([a-z_]+) ([a-z]+) (pass|fail)\}\}")
FINDING_RE = re.compile(r"\{\{FINDING ([a-z_]+)\}\}")
COST_RE = re.compile(r"\{\{COST ([a-z_]+)\}\}")

# What scripts/measure-check-cost.py sets for the rules that need names of packages.
COST_SETUP = {
	"package_dependency_direction": "The measurement names the six directory names with the most files as its layers.",
	"forbidden_dependencies": (
		"The measurement forbids each of the six directory names with the most files from reaching the next one, "
		"with <code>indirect: true</code>."
	),
}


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


def document_title(page: dict) -> str:
	title = page.get("page_title", page["title"])
	if page["path"] == "index.html" and "page_title" in page:
		return f"archMonitor – {title}"
	return f"{title} · archMonitor"


def load_nav(path: Path) -> list[dict]:
	data = json.loads(path.read_text(encoding="utf-8"))
	pages = []
	for group in data["groups"]:
		for page in group["pages"]:
			pages.append({**page, "group": group["title"]})
	return pages


def is_language_page(path: str) -> bool:
	return path.startswith("languages/") and path != "languages/index.html"


def render_languages(pages: list[dict]) -> str:
	return "\n".join(
		f'<option value="{html.escape(Path(page["path"]).stem)}">{html.escape(page["title"])}</option>'
		for page in pages if is_language_page(page["path"])
	)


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


def load_examples(directory: Path) -> dict[str, dict]:
	examples = {}
	for path in sorted(directory.glob("*.json")):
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


def two_digits(value: float) -> float:
	"""An estimate is good for two digits."""
	if value <= 0:
		return 0.0
	unit = 10 ** (math.floor(math.log10(value)) - 1)
	return round(value / unit) * unit


def seconds(value: float) -> str:
	value = two_digits(value)
	return f"{value:.1f} s" if value < 10 else f"{value:.0f} s"


def megabytes(value: float) -> str:
	value = two_digits(value)
	return f"{value:.0f} MB" if value < 1000 else f"{value / 1000:.1f} GB"


def percent(share: float, digits: int = 1) -> str:
	return f"{abs(share) * 100:.{digits}f}%"


def table(head: list[str], rows: list[list[str]], words: tuple[int, ...] = (0,)) -> str:
	"""Cells are HTML. The columns that `words` does not name hold numbers."""
	lines = ["<table>", "<tr>" + "".join(f"<th>{cell}</th>" for cell in head) + "</tr>"]
	for row in rows:
		cells = [
			f"<td>{cell}</td>" if index in words else f'<td class="cost-number">{cell}</td>'
			for index, cell in enumerate(row)
		]
		lines.append("<tr>" + "".join(cells) + "</tr>")
	return "\n".join(lines + ["</table>"])


def check_cost(cost: dict) -> str:
	"""What a check costs before any rule, for each language."""
	threads = cost["threads"]
	rows = []
	for language in cost["languages"]:
		check = language["check"]
		largest = max(point["lines"] for project in language["projects"] for point in project["parts"].values())
		titles = ", ".join(html.escape(project["title"]) for project in language["projects"])
		rows.append([
			html.escape(language["title"]),
			seconds(check["serial"] + check["parallel"] / threads),
			seconds(check["serial"] + check["parallel"]),
			megabytes(check["memory_start"] + check["memory"]),
			f"{titles} (up to {largest:,} lines)",
		])
	head = ["Language", f"Time on {threads} cores", "CPU time", "Peak memory", "Measured on"]
	return table(head, rows, words=(0, 4))


def measured_with(rule: str, cost: dict) -> dict:
	"""The measurement that has this rule: the one of all rules, or a later one of the rule alone."""
	each = cost["each_rule"]
	return each.get("later", {}).get(rule, each)


def rule_runs(rule: str, cost: dict) -> list[dict]:
	"""For each measured project: what this rule alone added to a check with no rule."""
	runs = []
	for project in measured_with(rule, cost)["projects"]:
		none, limit, added = project["none"], project["limit"], project["rules"][rule]
		runs.append({
			"project": project,
			"added": added,
			"time": added["elapsed"] / none["elapsed"],
			# The measurement cannot tell less than the limit from no difference.
			"has_time": added["elapsed"] > limit["elapsed"],
			"has_memory": added["memory"] > limit["memory"],
		})
	return runs


def costs_something(run: dict) -> bool:
	return run["has_time"] or run["has_memory"]


def rule_costs_something(runs: list[dict]) -> bool:
	return any(costs_something(run) for run in runs)


def limit_range(each: dict, key: str) -> str:
	"""The smallest difference that the measurement can tell from none, from project to project."""
	shares = [project["limit"][key] / project["none"][key] for project in each["projects"]]
	low, high = percent(min(shares), 0), percent(max(shares), 0)
	return low if low == high else f"{low.rstrip('%')} to {high}"


def rule_cost(rule: str, cost: dict) -> str:
	"""The measured cost of a rule that reads only what the check has read already."""
	each = measured_with(rule, cost)
	runs = rule_runs(rule, cost)
	sizes = [run["project"]["lines"] for run in runs]
	setup = f" {COST_SETUP[rule]}" if rule in COST_SETUP else ""
	measured = '<a href="index.html#cost-measured">How the cost was measured</a>.'
	share, limit = each["rules"][rule], each["limit"]
	if not rule_costs_something(runs):
		projects = f"{len(runs)} open-source projects of {min(sizes):,} to {max(sizes):,} lines"
		if share["elapsed"] > limit["elapsed"]:
			return (
				f"<p>This rule adds about {percent(share['elapsed'])} to the time of a check, and no measurable memory. "
				f"That is what the checks of {projects} took longer in all with only this rule on than with no rule. "
				f"In no single project is the difference large enough to tell it from none.{setup} {measured}</p>"
			)
		way = "longer" if share["elapsed"] >= 0 else "shorter"
		return (
			"<p>This rule adds no measurable time or memory to a check. "
			f"With only this rule on, the checks of {projects} "
			f"took {percent(share['elapsed'])} {way} in all than with no rule, and the measurement cannot tell "
			f"a difference of less than {percent(limit['elapsed'])} from none.{setup} {measured}</p>"
		)
	rows = []
	for run in sorted(runs, key=lambda run: -run["time"]):
		project, none, added = run["project"], run["project"]["none"], run["added"]
		parts = []
		if run["has_time"]:
			parts.append(
				f"{seconds(added['elapsed'])} ({percent(run['time'], 0)}), "
				f"{seconds(max(added['cpu'], added['elapsed']))} of CPU time"
			)
		if run["has_memory"]:
			parts.append(megabytes(added["memory"]))
		rows.append([
			f"{html.escape(project['title'])} ({html.escape(project['language'])})",
			f"{project['lines']:,}",
			f"{max(added['reported'] - none['reported'], 0):,}",
			f"{seconds(none['elapsed'])}, {megabytes(none['memory'])}",
			", ".join(parts) or "Nothing measurable",
		])
	head = ["Project", "Lines of code", "Findings of the rule", "Check with no rule", "This rule adds"]
	return (
		f"<p>With only this rule on, the checks of {len(runs)} open-source projects took this much longer "
		f"than with no rule, on {each.get('threads', cost['threads'])} cores.{setup}</p>\n{table(head, rows)}\n"
		f"<p>\"Nothing measurable\" is a difference that the measurement cannot tell from none: "
		f"less than {limit_range(each, 'elapsed')} of the time of the check, by project. {measured}</p>"
	)


def duplicate_cost(cost: dict) -> str:
	"""What no_duplicate_code adds, in words. cost.js draws the chart beside it."""
	threads = cost["threads"]
	fit = cost["no_duplicate_code"]

	def adds(group: str) -> str:
		one = fit[group]
		return (
			f"<strong>{seconds(one['serial'] + one['parallel'] / threads)}</strong> on {threads} cores "
			f"({seconds(one['serial'] + one['parallel'])} of CPU time) and <strong>{megabytes(one['memory'])}</strong> of memory"
		)

	largest = max(cost["generated"]["sizes"], key=lambda one: one["lines"])
	files = cost["generated"]["files"]
	few, many = files[0], files[-1]

	# How far the projects of some size lie from the estimate.
	plain = fit["plain"]
	time_ratios, memory_ratios, shares = [], [], []
	for language in cost["languages"]:
		for project in language["projects"]:
			for name, part in project["parts"].items():
				if name == "copied" or part["lines"] < 100_000:
					continue
				size = part["lines"] / 1e6
				time_ratios.append((part["rule"]["elapsed"] - part["check"]["elapsed"]) / ((plain["serial"] + plain["parallel"] / threads) * size))
				memory_ratios.append((part["rule"]["memory"] - part["check"]["memory"]) / (plain["memory"] * size))
				shares.append((part["rule"]["elapsed"] - part["check"]["elapsed"]) / part["check"]["elapsed"])

	def spread(ratios: list[float]) -> str:
		return f"between {max(min(ratios), 0):.1f} and {max(ratios):.1f} times"

	dense = (largest["rule"]["memory"] - largest["check"]["memory"]) / (largest["lines"] / 1e6)
	return (
		f"<p>For each million lines of code, the rule added about {adds('plain')} in the measurements, "
		f"and about {adds('copied')} where every file had a copy.</p>\n"
		f"<p>Take that as a guide. Among the {len(time_ratios)} measured projects and parts of projects of 100,000 lines and more, "
		f"the time that the rule added was {spread(time_ratios)} the estimate, and the memory {spread(memory_ratios)}. "
		f"Beside the rules that <code>init</code> turns on, that was {percent(max(min(shares), 0), 0)} to {percent(max(shares), 0)} "
		f"of the time of the check without it, and less than {percent(statistics.median(shares), 0)} in half of the cases.</p>\n"
		f"<p>The growth is a straight line. A generated Python project of {largest['lines']:,} lines took "
		f"{seconds(largest['rule']['elapsed'])} and {megabytes(largest['rule']['memory'])} with the rule, "
		f"and {seconds(largest['check']['elapsed'])} and {megabytes(largest['check']['memory'])} without it. "
		f"It has code on every line and no comments, so the rule added {megabytes(dense)} for each million lines there. "
		f"The number of files makes no difference: {few['lines']:,} lines took {seconds(few['rule']['elapsed'])} "
		f"in {few['files']:,} files and {seconds(many['rule']['elapsed'])} in {many['files']:,} files.</p>"
	)


def all_rule_costs(rules: list[str], cost: dict) -> str:
	"""One line for each rule: what it adds."""
	threads = cost["threads"]
	rows = []
	for rule in rules:
		each = measured_with(rule, cost)
		link = f'<a href="{rule.replace("_", "-")}.html#cost"><code>{rule}</code></a>'
		runs = rule_runs(rule, cost)
		slow = [run for run in runs if run["has_time"]]
		large = [run for run in runs if run["has_memory"]]
		if rule == "no_duplicate_code":
			one = cost["no_duplicate_code"]["plain"]
			adds = (
				f"About {seconds(one['serial'] + one['parallel'] / threads)} and {megabytes(one['memory'])} "
				"for each million lines"
			)
		elif slow:
			worst = max(slow, key=lambda run: run["time"])
			adds = (
				f"Up to {seconds(worst['added']['elapsed'])} "
				f"({percent(worst['time'], 0)} of the check), in {html.escape(worst['project']['title'])}"
			)
		elif large:
			worst = max(large, key=lambda run: run["added"]["memory"])
			adds = f"Up to {megabytes(worst['added']['memory'])}, in {html.escape(worst['project']['title'])}"
		elif each["rules"][rule]["elapsed"] > each["limit"]["elapsed"]:
			adds = f"About {percent(each['rules'][rule]['elapsed'])} of the check"
		else:
			adds = "Nothing measurable"
		rows.append([link, adds])
	return table(["Rule", "What it adds to a check"], rows, words=(0, 1))


def pace(cost: dict) -> str:
	"""How much the speed of the machine changed while it measured."""
	found = cost.get("pace")
	if not found or len(found["elapsed"]) < 2:
		return ""
	times = found["elapsed"]
	return (
		"<p>The machine is a shared virtual machine, and it was not equally fast all the time. "
		f"One check of a generated project of {found['lines']:,} lines ran {len(times)} times between the others, "
		f"and took from {seconds(min(times))} to {seconds(max(times))}.</p>\n"
	)


def measured_later(cost: dict) -> str:
	"""The rules that were measured alone, after the others."""
	lines = []
	for rule, later in cost["each_rule"].get("later", {}).items():
		commit = f" at commit <code>{html.escape(later['commit'])}</code>" if later.get("commit") else ""
		titles = [html.escape(project["title"]) for project in later["projects"]]
		projects = ", ".join(titles[:-1]) + " and " + titles[-1] if len(titles) > 1 else titles[0]
		lines.append(
			f"<p><code>{rule}</code> is newer than the other rules and was measured alone in the same way, "
			f"with <code>{html.escape(later['tool'])}</code>{commit} on {later['threads']} cores ({html.escape(later['machine'])}): "
			f"{later['projects'][0]['rounds']} times on {projects}.</p>\n"
		)
	return "".join(lines)


def how_measured(cost: dict) -> str:
	each = cost["each_rule"]
	rounds = each["projects"][0]["rounds"]
	projects = ", ".join(
		f"{html.escape(project['title'])} ({html.escape(project['language'])}, {project['lines']:,} lines)"
		for project in each["projects"]
	)
	commit = f" at commit <code>{html.escape(cost['commit'])}</code>" if cost.get("commit") else ""
	return (
		f"<p>The numbers come from <code>{html.escape(cost['tool'])}</code>{commit} on {cost['threads']} cores "
		f"({html.escape(cost['machine'])}). The projects are the source files of open-source code as it was published. "
		"Another machine is faster or slower, and other code has longer or shorter lines, "
		"so take the numbers as a guide and not as a promise.</p>\n"
		f"{pace(cost)}"
		"<p>For the cost of a check and of <code>no_duplicate_code</code>, each check ran three times, and the fastest run counts.</p>\n"
		f"<p>For the other rules, each rule ran alone on {projects}. Two runs of one check can differ by more than most rules add, "
		f"so each rule ran {rounds} times, in turns with a check that has no rule. What a rule adds is the middle of the {rounds} differences. "
		f"A difference of less than {limit_range(each, 'elapsed')} of the time of a check, by project, "
		f"cannot be told from none that way, or less than {percent(each['limit']['elapsed'])} for all projects together.</p>\n"
		f"{measured_later(cost)}"
		"<p><code>scripts/measure-check-cost.py</code> in the repository repeats the measurements.</p>"
	)


def cost_section(name: str, rules: list[str], cost: dict) -> str:
	if name == "check":
		return check_cost(cost)
	if name == "rules":
		return all_rule_costs(rules, cost)
	if name == "measured":
		return how_measured(cost)
	if name == "no_duplicate_code":
		return duplicate_cost(cost)
	return rule_cost(name, cost)


def example_search_text(page_path: str, examples: dict[str, dict]) -> str:
	if not page_path.startswith("rules/") or page_path.endswith("index.html"):
		return ""
	rule = Path(page_path).stem.replace("-", "_")
	if rule not in examples:
		return ""
	parts = [rule, "examples", "passing", "failing"]
	for lang, pair in examples[rule].items():
		parts.append(lang)
		parts.append(pair.get("pass", {}).get("markdown", ""))
		parts.append(pair.get("fail", {}).get("markdown", ""))
		if "output" in pair["fail"]:
			parts.append(pair["fail"]["output"])
	return " ".join(parts)


def pager_link(page: dict | None, prefix: str, label: str) -> str:
	if page is None:
		return "<span></span>"
	return f'<a href="{prefix}{page["path"]}">{label}: {html.escape(page["title"])}</a>'


def collect_links(markup: str) -> list[str]:
	links = []
	for href in HREF_RE.findall(markup):
		if href.startswith(("http://", "https://", "mailto:")):
			continue
		links.append(href)
	return links


def unlisted_fragments(pages: list[dict], directory: Path) -> list[str]:
	"""Content that no page of nav.json uses, so the site would leave it out."""
	listed = {page["content"] for page in pages}
	found = {path.relative_to(directory).as_posix() for path in directory.rglob("*.html")}
	return sorted(found - listed)


def missing_anchor(built: dict[Path, str], target: Path, href: str) -> bool:
	"""Whether the link names a section that its page does not have."""
	anchor = href.partition("#")[2]
	markup = built.get(target)
	if not anchor or markup is None:
		return False
	return anchor not in ID_RE.findall(markup)


def resolve_link(page: Path, href: str) -> Path:
	path = href.split("#", 1)[0]
	if not path:
		return page
	return (page.parent / path).resolve()


def site_css() -> str:
	styles = SITE / "styles"
	if sorted(CSS_PARTS) != sorted(path.name for path in styles.glob("*.css")):
		sys.exit("CSS_PARTS must list each stylesheet in docs-site/styles exactly once")
	return "\n".join((styles / name).read_text(encoding="utf-8") for name in CSS_PARTS)


def build_current() -> list[Path]:
	css = site_css()
	if DIST.exists():
		shutil.rmtree(DIST)
	shutil.copytree(SITE / "assets", DIST / "assets", ignore=shutil.ignore_patterns("*.json"))
	shutil.copyfile(SITE / "favicon.ico", DIST / "favicon.ico")
	(DIST / "assets" / "site.css").write_text(css, encoding="utf-8")
	return build_site(SITE, DIST)


def build_site(source: Path, dist: Path) -> list[Path]:
	"""Render one version's data with the current template and shared assets."""
	pages = load_nav(source / "nav.json")
	template = TEMPLATE.read_text(encoding="utf-8").replace("{{LANGUAGES}}", render_languages(pages))
	examples = load_examples(source / "examples")
	# Before v0.5.0 the examples contained only source files and Markdown.
	has_results = any("output" in pair["pass"] for rule in examples.values() for pair in rule.values())
	cost_path = source / "assets" / "check-cost.json"
	cost = json.loads(cost_path.read_text(encoding="utf-8")) if cost_path.exists() else None
	rules = [
		Path(page["path"]).stem.replace("-", "_")
		for page in pages
		if page["path"].startswith("rules/") and page.get("mono")
	]
	rules = [rule for rule in rules if rule not in COMPARING]
	(dist / "assets").mkdir(parents=True, exist_ok=True)
	for data in (source / "assets").glob("*.json"):
		shutil.copyfile(data, dist / "assets" / data.name)
	shutil.copytree(source / "examples", dist / "examples")

	fragments = (source / "content").resolve()
	errors = [f"content fragment is not in nav.json: {path}" for path in unlisted_fragments(pages, fragments)]
	search_index = []
	built: dict[Path, str] = {}

	for index, page in enumerate(pages):
		content_path = fragments / page["content"]
		out_path = dist / page["path"]
		if not content_path.resolve().is_relative_to(fragments) or not out_path.resolve().is_relative_to(dist):
			sys.exit(f"Page leaves its documentation version: {page['path']} ({page['content']})")
		if not content_path.is_file():
			errors.append(f"missing content fragment: {page['content']}")
			continue
		raw = content_path.read_text(encoding="utf-8")
		raw = RESULT_RE.sub(
			lambda match: result_panel(examples[match.group(1)][match.group(2)], match.group(3)), raw
		)
		raw = FINDING_RE.sub(lambda match: finding_section(examples[match.group(1)]["java"]), raw)
		if COST_RE.search(raw):
			if cost is None:
				sys.exit(f"{page['content']} needs {cost_path}")
			raw = COST_RE.sub(lambda match: cost_section(match.group(1), rules, cost), raw)
		if has_results and is_language_page(page["path"]):
			raw += language_results(Path(page["path"]).stem, page["title"], rules, examples)
		if "{{RESULT" in raw or "{{FINDING" in raw or "{{COST" in raw:
			errors.append(f"{page['content']}: malformed RESULT, FINDING or COST placeholder")
		content, toc = add_heading_ids(raw)
		prefix = root_prefix(page["path"])
		assets = root_prefix(out_path.relative_to(DIST).as_posix()) + "assets/"
		# Released fragments link the chart script relative to their own version.
		content = content.replace('src="../assets/cost.js"', 'src="{{ASSETS}}cost.js"')
		prev_page = pages[index - 1] if index else None
		next_page = pages[index + 1] if index + 1 < len(pages) else None
		markup = (
			template.replace("{{TITLE}}", html.escape(document_title(page)))
			.replace("{{HEADING}}", heading_html(page["title"]))
			.replace("{{DESCRIPTION}}", html.escape(page.get("description", page["title"])))
			.replace("{{ROOT}}", prefix)
			.replace("{{NAV}}", render_nav(pages, page["path"], prefix))
			.replace("{{TOC}}", render_toc(toc))
			.replace("{{CONTENT}}", content)
			.replace("{{ASSETS}}", assets)
			.replace("{{PREV}}", pager_link(prev_page, prefix, "Previous"))
			.replace("{{NEXT}}", pager_link(next_page, prefix, "Next"))
		)
		out_path.parent.mkdir(parents=True, exist_ok=True)
		out_path.write_text(markup, encoding="utf-8")
		built[out_path] = markup
		text = TAG_RE.sub(" ", content)
		text = html.unescape(text)
		example_text = example_search_text(page["path"], examples)
		search_index.append(
			{
				"title": page["title"],
				"path": page["path"],
				"text": f"{page['title']} {page['group']} {text} {example_text}".lower(),
			}
		)

	index_js = "window.ARCHMONITOR_SEARCH = " + json.dumps(search_index, indent=2) + ";\n"
	(dist / "assets" / "search-index.js").write_text(index_js, encoding="utf-8")

	shared_assets = {DIST / "assets" / name for name in ("site.css", "site.js", "cost.js")}
	for page, markup in built.items():
		page_path = page.relative_to(dist).as_posix()
		for href in collect_links(markup):
			target = resolve_link(page, href)
			if not target.is_relative_to(dist) and target not in shared_assets:
				errors.append(f"{page_path}: link leaves the site: {href}")
				continue
			if not target.exists():
				errors.append(f"{page_path}: broken link: {href}")
			elif missing_anchor(built, target, href):
				errors.append(f"{page_path}: no such section: {href}")

	if errors:
		for error in errors:
			print(error, file=sys.stderr)
		sys.exit(1)

	print(f"built {len(built)} pages into {dist}")
	return list(built)


if __name__ == "__main__":
	build_current()
