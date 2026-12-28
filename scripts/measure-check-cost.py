#!/usr/bin/env python3
"""Measure what each rule adds to the time and memory of a check.

Runs `archmonitor check` on the source trees that `--sample` names and on generated
Python projects, and writes docs-site/assets/check-cost.json. The rule pages of the
site take their "Cost" section from that file.

A full run takes several hours and needs a machine that does nothing else. For a new rule,
`--add RULE` measures that rule alone and leaves the other numbers as they are.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import random
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from example_output import BIN

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs-site" / "assets" / "check-cost.json"

LANGUAGES = {
	"java": ("Java", [".java"]),
	"csharp": ("C#", [".cs"]),
	"typescript": ("TypeScript", [".ts", ".tsx", ".mts", ".cts"]),
	"javascript": ("JavaScript", [".js", ".jsx", ".mjs", ".cjs"]),
	"python": ("Python", [".py"]),
	"c": ("C", [".c", ".h"]),
	"cpp": ("C++", [".cc", ".cpp", ".cxx", ".hpp", ".hh", ".hxx", ".h"]),
	"rust": ("Rust", [".rs"]),
	"go": ("Go", [".go"]),
	"kotlin": ("Kotlin", [".kt"]),
}

HEAD = "version: 1\nroots: [src]\nseverity: warn\nrules:"
# What `archmonitor init` turns on.
BASE = (
	HEAD + "\n"
	"  min_interface_implementations:\n    min: 1\n"
	"  max_package_width: 20\n  max_package_depth: 8\n"
	"  max_injected_dependencies: 8\n  no_package_cycles: true\n"
)
MIN_TOKENS = 100
CONFIGS = {
	"check": BASE,
	"rule": BASE + f"  no_duplicate_code:\n    min_tokens: {MIN_TOKENS}\n",
	"names": BASE + f"  no_duplicate_code:\n    min_tokens: {MIN_TOKENS}\n    ignore_names: true\n",
}

# Each rule alone, with the value that `archmonitor init` writes for it. The two rules that
# need names of packages get them from the project: see `only`.
RULES = {
	"min_interface_implementations": "  min_interface_implementations:\n    min: 1\n",
	"max_package_width": "  max_package_width: 20\n",
	"max_package_depth": "  max_package_depth: 8\n",
	"max_injected_dependencies": "  max_injected_dependencies: 8\n",
	"package_dependency_direction": "",
	"no_package_cycles": "  no_package_cycles: true\n",
	"max_package_fan_out": "  max_package_fan_out: 12\n",
	"no_internal_imports": "  no_internal_imports: true\n",
	"no_nested_types": "  no_nested_types:\n    allow_static_nested: false\n",
	"no_production_depends_on_test": "  no_production_depends_on_test: true\n",
	"forbidden_dependencies": "",
	"no_duplicate_code": f"  no_duplicate_code:\n    min_tokens: {MIN_TOKENS}\n",
	"no_unused_code": "  no_unused_code: true\n",
	"max_types_per_package": "  max_types_per_package: 12\n",
	"max_types_per_file": "  max_types_per_file: 8\n",
	"max_lines_per_file": "  max_lines_per_file: 400\n",
	"max_function_lines": "  max_function_lines: 80\n",
	"max_nesting_depth": "  max_nesting_depth: 4\n",
	"max_cyclomatic_complexity": "  max_cyclomatic_complexity: 15\n",
}
NO_RULE = HEAD + " {}\n"
# The rules are measured on the samples of at least this many lines: in a smaller one,
# the difference that a rule makes is lost between two runs.
RULE_LINES = 400_000
LAYERS = 6
# Two runs of one check can differ by a tenth on a shared machine, which is more than most
# rules add. So each rule runs this often, in turns with a check that has no rule.
RULE_ROUNDS = 9
KEYS = ("elapsed", "cpu", "memory")
# A shared machine is faster in one hour than in the next. One check of a generated project
# of this many lines runs between the others, to show by how much.
PACE_LINES = 200_000

FILE_LINES = 400
SIZES = [100_000, 200_000, 400_000, 800_000, 1_600_000, 3_200_000]
FILE_COUNTS = [100, 1_000, 10_000, 40_000]
FILES_LINES = 800_000
# Parts of a sample: every fourth file, every second, all of them, and every second one twice.
PARTS = {"quarter": 4, "half": 2, "whole": 1, "copied": 2}

STATEMENTS = [
	"    {v} = a.{w}(b, {n})",
	"    if {v} > {n}:\n        c.append({w})",
	"    for {v} in b.{w}:\n        a += {v} * {n}",
	"    {v} = [{w} + {n} for {w} in c]",
	"    c.{v}[{n}] = b or {w}",
	"    {v} = {w}({n}, a) if b else None",
]
SUMMARY_RE = re.compile(r"(\d+) error\(s\), (\d+) warning\(s\) in (\d+) file\(s\)")


def function(name: str, rnd: random.Random, lines: int) -> str:
	"""A Python function of `lines` lines whose body no other call repeats."""
	body = [f"def {name}(a, b, c):"]
	while len(body) < lines - 1:
		text = rnd.choice(STATEMENTS).format(
			v=f"v{rnd.randrange(200)}", w=f"w{rnd.randrange(200)}", n=rnd.randrange(100_000)
		)
		body.extend(text.split("\n"))
	body = body[: lines - 1]
	if body[-1].rstrip().endswith(":"):
		body[-1] = "    a = b"
	body.append("    return a")
	return "\n".join(body) + "\n"


def module(tag: str, seed: int, lines: int) -> str:
	"""A file of `lines` lines of functions."""
	rnd = random.Random(seed)
	parts, left, index = [], lines, 0
	while left > 0:
		take = max(left if left < 46 else 40, 3)
		parts.append(function(f"{tag}_{index}", rnd, take))
		left -= take
		index += 1
	return "".join(parts)


class Projects:
	"""The projects of one run, and the measurements that an earlier run left."""

	def __init__(self, work: Path, threads: int, runs: int, pace_lines: int):
		self.work = work
		self.threads = threads
		self.runs = runs
		self.pace_lines = pace_lines
		self.paces: list[float] = []
		self.cache_path = work / "runs.json"
		self.cache = json.loads(self.cache_path.read_text()) if self.cache_path.is_file() else {}

	def generated(self, lines: int, files: int) -> Path:
		"""A Python project in which no code appears twice."""
		root = self.work / f"generated-{lines}-{files}-0"
		if root.is_dir():
			return root
		for index in range(files):
			path = root / "src" / f"p{index // 500:03}" / f"m{index:06}.py"
			path.parent.mkdir(parents=True, exist_ok=True)
			path.write_text(module(f"f{index}", 10_000_000 + index, lines // files), encoding="utf-8")
		return root

	def sample(self, name: str, source: Path, endings: list[str], limit: int, part: str) -> tuple[Path, int, int]:
		"""A part of a source tree, of no more than `limit` lines. "copied" has every file twice."""
		found = [path for path in sorted(source.rglob("*")) if path.suffix in endings and path.is_file()]
		sizes = {path: path.read_bytes().count(b"\n") for path in found}
		every = 1
		while sum(sizes[path] for path in found[::every]) > limit:
			every += 1
		chosen = found[::every][:: PARTS[part]]
		copies = ["first", "second"] if part == "copied" else [""]
		root = self.work / f"sample-{name}-{part}"
		if not root.is_dir():
			for path in chosen:
				for copy in copies:
					target = root / "src" / copy / path.relative_to(source)
					target.parent.mkdir(parents=True, exist_ok=True)
					shutil.copyfile(path, target)
		return root, len(chosen) * len(copies), sum(sizes[path] for path in chosen) * len(copies)

	def pace(self, before: str) -> None:
		"""Time one check of the same project again, before the measurements that `before` names."""
		key = f"pace|{before}"
		if key not in self.cache:
			project = self.generated(self.pace_lines, max(self.pace_lines // FILE_LINES, 1))
			self.cache[key] = run(project, CONFIGS["check"], self.threads)
			self.cache_path.write_text(json.dumps(self.cache, indent="\t"), encoding="utf-8")
		self.paces.append(self.cache[key]["elapsed"])

	def measure(self, project: Path, configs) -> dict[str, dict]:
		"""For each of the CONFIGS that `configs` names: the fastest of some runs, and the largest peak memory among them.

		The configs run in turns, so a slow minute of the machine slows them all.
		"""
		threads = self.threads
		keys = {name: f"{project.name}|{name}|{threads}" for name in configs}
		runs: dict[str, list[dict]] = {name: [] for name in configs if keys[name] not in self.cache}
		for _ in range(self.runs):
			for name in runs:
				runs[name].append(run(project, CONFIGS[name], threads))
		for name, ran in runs.items():
			best = min(ran, key=lambda one: one["elapsed"])
			best["memory"] = max(one["memory"] for one in ran)
			self.cache[keys[name]] = best
			print(f"{keys[name]:60} {best['elapsed']:7.2f} s  {best['cpu']:7.2f} cpu s  {best['memory']:6.0f} MB", flush=True)
		if runs:
			self.cache_path.write_text(json.dumps(self.cache, indent="\t"), encoding="utf-8")
		return {name: self.cache[keys[name]] for name in configs}

	def measure_rounds(self, project: Path, configs: dict[str, str], rounds: int) -> dict[str, list[dict]]:
		"""Every run of each config. A round runs each config once, and each round starts at another one."""
		names = list(configs)
		key = f"{project.name}|rounds|{self.threads}"
		# With `--add`, the runs of an earlier rule may be there.
		done: list[dict[str, dict]] = [one for one in self.cache.get(key, []) if set(names) <= set(one)]
		while len(done) < rounds:
			start = len(done) * 7 % len(names)
			order = names[start:] + names[:start]
			done.append({name: run(project, configs[name], self.threads) for name in order})
			self.cache[key] = done
			self.cache_path.write_text(json.dumps(self.cache, indent="\t"), encoding="utf-8")
			print(f"{key:60} round {len(done)} of {rounds}", flush=True)
		return {name: [one[name] for one in done[:rounds]] for name in names}


def run(project: Path, config: str, threads: int) -> dict:
	(project / "archmonitor.yaml").write_text(config, encoding="utf-8")
	env = {**os.environ, "RAYON_NUM_THREADS": str(threads)}
	with tempfile.TemporaryFile() as out:
		start = time.perf_counter()
		child = subprocess.Popen([str(BIN), "check"], cwd=project, stdout=out, stderr=subprocess.DEVNULL, env=env)
		_, status, usage = os.wait4(child.pid, 0)
		elapsed = time.perf_counter() - start
		child.returncode = os.waitstatus_to_exitcode(status)
		out.seek(0)
		printed = out.read().decode("utf-8", "replace")
	summary = SUMMARY_RE.search(printed)
	if child.returncode not in (0, 1) or not summary:
		raise SystemExit(f"{project}: archmonitor check failed with exit code {child.returncode}")
	return {
		"elapsed": round(elapsed, 3),
		"cpu": round(usage.ru_utime + usage.ru_stime, 3),
		"memory": round(usage.ru_maxrss / 1024),
		"files": int(summary.group(3)),
		"findings": printed.count(" no_duplicate_code "),
		"reported": int(summary.group(1)) + int(summary.group(2)),
	}


def layer_names(project: Path) -> list[str]:
	"""Stand-ins for the layers of a project: the directory names that hold the most files, but not most of them."""
	held: dict[str, int] = {}
	files = [path.relative_to(project / "src") for path in (project / "src").rglob("*") if path.is_file()]
	for path in files:
		for part in set(path.parts[:-1]):
			held[part] = held.get(part, 0) + 1
	names = [name for name in held if held[name] <= len(files) / 2 and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name)]
	return sorted(names, key=lambda name: (-held[name], name))[:LAYERS]


def only(rule: str, layers: list[str]) -> str:
	"""A config with this rule and no other."""
	names = [f'"{name}"' for name in layers]
	if rule == "package_dependency_direction":
		return f"{HEAD}\n  {rule}:\n    layers: [{', '.join(names)}]\n"
	if rule == "forbidden_dependencies":
		pairs = zip(names, names[1:] + names[:1])
		entries = "".join(f"      - from: {one}\n        to: {other}\n        indirect: true\n" for one, other in pairs)
		return f"{HEAD}\n  {rule}:\n    forbidden:\n{entries}"
	return f"{HEAD}\n{RULES[rule]}"


def slug(language: str, title: str) -> str:
	return re.sub(r"[^a-z0-9]+", "-", f"{language} {title}".lower()).strip("-")


def slope(points: list[tuple[float, float]]) -> float:
	"""The line through zero that fits the points best."""
	return sum(x * y for x, y in points) / sum(x * x for x, _ in points)


def measure_generated(projects: Projects, scale: float) -> dict:
	sizes, files = [], []
	for lines in SIZES:
		lines = int(lines * scale)
		project = projects.generated(lines, lines // FILE_LINES)
		one = {"lines": lines, "files": lines // FILE_LINES}
		one.update(projects.measure(project, ("check", "rule")))
		sizes.append(one)
	lines = int(FILES_LINES * scale)
	for count in FILE_COUNTS:
		count = max(int(count * scale), 10)
		project = projects.generated(lines, count)
		one = {"lines": lines, "files": count}
		one.update(projects.measure(project, ("check", "rule")))
		files.append(one)
	return {"file_lines": FILE_LINES, "sizes": sizes, "files": files}


def measure_samples(projects: Projects, samples: list[list[str]], limit: int) -> list[dict]:
	languages: dict[str, dict] = {}
	for language, title, source in samples or []:
		name, endings = LANGUAGES[language]
		entry = languages.setdefault(language, {"id": language, "title": name, "projects": []})
		projects.pace(f"sample {language} {title}")
		points = {}
		for part in PARTS:
			project, files, lines = projects.sample(slug(language, title), Path(source), endings, limit, part)
			configs = CONFIGS if part in ("whole", "copied") else ("check", "rule")
			point = {"lines": lines, "files": files}
			point.update(projects.measure(project, configs))
			points[part] = point
		entry["projects"].append({"title": title, "parts": points})
	return [languages[language] for language in LANGUAGES if language in languages]


def spread(values: list[float]) -> float:
	"""How far the values lie from their middle, as a standard deviation that single far ones do not move."""
	middle = statistics.median(values)
	return 1.4826 * statistics.median(abs(value - middle) for value in values)


def measure_rules(
	projects: Projects, samples: list[list[str]], limit: int, least: int, rounds: int, rules: list[str]
) -> list[dict]:
	"""What each rule alone adds to a check with no rule, on the samples of at least `least` lines.

	A round runs the check with no rule twice and with each rule once. What a rule adds is the
	middle of its differences to the two runs with no rule of the same round. `limit` is what
	the rounds cannot tell from no difference: four standard errors of that middle. Three are
	too few for 18 rules in several projects: a rule that does no work then shows a cost.
	"""
	measured = []
	for language, title, source in samples or []:
		name, endings = LANGUAGES[language]
		project, files, lines = projects.sample(slug(language, title), Path(source), endings, limit, "whole")
		if lines < least:
			continue
		projects.pace(f"rules {language} {title}")
		layers = layer_names(project)
		half = len(rules) // 2
		configs = {"none": NO_RULE}
		configs.update({f"only-{rule}": only(rule, layers) for rule in rules[:half]})
		configs["none-again"] = NO_RULE
		configs.update({f"only-{rule}": only(rule, layers) for rule in rules[half:]})
		runs = projects.measure_rounds(project, configs, rounds)
		base = [{key: (one[key] + other[key]) / 2 for key in KEYS} for one, other in zip(runs["none"], runs["none-again"])]
		added = {
			rule: {key: [one[key] - none[key] for one, none in zip(runs[f"only-{rule}"], base)] for key in KEYS}
			for rule in rules
		}
		none = {key: statistics.median(one[key] for one in base) for key in KEYS}
		limits = {}
		for key in KEYS:
			# How far a difference lies from the middle of its rule, for all rules together.
			apart = [value - statistics.median(added[rule][key]) for rule in rules for value in added[rule][key]]
			error = 1.2533 * spread(apart) / rounds**0.5
			limits[key] = round(max(4 * error, 0.02 * none[key]), 3)
		measured.append({
			"title": title,
			"language": name,
			"lines": lines,
			"files": files,
			"layers": layers,
			"rounds": rounds,
			"none": {**{key: round(none[key], 3) for key in KEYS}, "reported": runs["none"][0]["reported"]},
			"limit": limits,
			"rules": {
				rule: {
					**{key: round(statistics.median(added[rule][key]), 3) for key in KEYS},
					"reported": runs[f"only-{rule}"][0]["reported"],
				}
				for rule in rules
			},
		})
	return measured


def line(points: list[tuple[float, float]]) -> tuple[float, float]:
	"""The line that fits the points best: where it starts, and its slope. It never starts below zero."""
	count = len(points)
	mean_x = sum(x for x, _ in points) / count
	mean_y = sum(y for _, y in points) / count
	spread = sum((x - mean_x) ** 2 for x, _ in points)
	rise = sum((x - mean_x) * (y - mean_y) for x, y in points) / spread if spread else 0.0
	start = mean_y - rise * mean_x
	return (start, rise) if start >= 0 and rise >= 0 else (0.0, max(slope(points), 0.0))


def slopes(points: list[dict], value) -> dict:
	"""For a million lines: the seconds on the clock, the seconds of all threads together, and the megabytes."""
	sizes = [point["lines"] / 1e6 for point in points]
	return {
		key: max(slope([(size, value(point)[key]) for size, point in zip(sizes, points)]), 0.0)
		for key in ("elapsed", "cpu", "memory")
	}


def work(found: dict, threads: int) -> dict:
	"""Split the seconds into the part that more threads make faster and the rest."""
	parallel = min(max(found["cpu"] - found["elapsed"], 0.0) * threads / (threads - 1), found["cpu"]) if threads > 1 else 0.0
	return {"serial": round(found["cpu"] - parallel, 2), "parallel": round(parallel, 2)}


def added(point: dict, config: str) -> dict:
	"""What the rule adds to the check of a point."""
	return {key: point[config][key] - point["check"][key] for key in ("elapsed", "cpu", "memory")}


def check_cost(language: dict, threads: int) -> dict:
	"""What a check of this language costs before no_duplicate_code."""
	points = [point for project in language["projects"] for name, point in project["parts"].items() if name != "copied"]
	start, rise = line([(point["lines"] / 1e6, point["check"]["memory"]) for point in points])
	found = slopes(points, lambda point: point["check"])
	return {**work(found, threads), "memory_start": round(start), "memory": round(rise)}


def rule_cost(languages: list[dict], threads: int) -> dict:
	"""What no_duplicate_code adds for a million lines, in code as it is and where every file has a copy."""
	parts = [project["parts"] for language in languages for project in language["projects"]]
	whole = [one["whole"] for one in parts]
	copied = [one["copied"] for one in parts]
	plain = slopes([point for one in parts for name, point in one.items() if name != "copied"], lambda point: added(point, "rule"))
	twice = slopes(copied, lambda point: added(point, "rule"))

	def with_names(found: dict, points: list[dict]) -> dict:
		"""`found`, grown by what ignore_names adds on the points that ran with it."""
		rule = slopes(points, lambda point: added(point, "rule"))
		names = slopes(points, lambda point: added(point, "names"))
		return {key: found[key] * max(names[key] / rule[key], 1.0) if rule[key] else found[key] for key in found}

	groups = {"plain": plain, "copied": twice, "names": with_names(plain, whole), "names_copied": with_names(twice, copied)}
	return {group: {**work(found, threads), "memory": round(found["memory"])} for group, found in groups.items()}


def rule_shares(measured: list[dict], rules: list[str]) -> dict:
	"""For each rule, what it adds to the checks of all projects together, as a share of them with no rule."""
	total = {key: sum(project["none"][key] for project in measured) for key in KEYS}
	shares = {
		rule: {key: round(sum(project["rules"][rule][key] for project in measured) / total[key], 4) for key in KEYS}
		for rule in rules
	}
	limit = {key: round(sum(project["limit"][key] ** 2 for project in measured) ** 0.5 / total[key], 4) for key in KEYS}
	return {"rules": shares, "limit": limit}


def source_commit() -> str:
	"""The last commit that changed the code of the tool, if the measured binary is the build of this checkout."""
	if BIN.resolve() != (ROOT / "target" / "release" / "archmonitor").resolve():
		return ""
	paths = ["crates", "Cargo.toml", "Cargo.lock"]
	changed = subprocess.run(["git", "status", "--porcelain", "--", *paths], cwd=ROOT, capture_output=True, text=True)
	if changed.returncode != 0 or changed.stdout.strip():
		return ""
	found = subprocess.run(["git", "log", "-1", "--format=%h", "--", *paths], cwd=ROOT, capture_output=True, text=True)
	return found.stdout.strip() if found.returncode == 0 else ""


def machine() -> str:
	model = ""
	cpuinfo = Path("/proc/cpuinfo")
	if cpuinfo.is_file():
		found = re.search(r"model name\s*:\s*(.+)", cpuinfo.read_text())
		model = found.group(1).strip() if found else ""
	return ", ".join(part for part in (model or platform.processor(), platform.system()) if part)


def add_rule(projects: Projects, rule: str, tool: str, args: argparse.Namespace) -> None:
	"""Measure one rule, and write it beside what an earlier run found for the others.

	`later` holds it with the tool, the machine, and the checks with no rule that it was
	compared to.
	"""
	measured = measure_rules(projects, args.sample, args.max_lines, args.rule_lines, args.rule_rounds, [rule])
	if not measured:
		raise SystemExit("no sample is large enough to measure the rule on: see --rule-lines")
	cost = json.loads(args.out.read_text(encoding="utf-8"))
	cost["each_rule"].setdefault("later", {})[rule] = {
		"tool": tool,
		"commit": source_commit(),
		"machine": machine(),
		"threads": projects.threads,
		"projects": measured,
		**rule_shares(measured, [rule]),
	}
	args.out.write_text(json.dumps(cost, indent="\t") + "\n", encoding="utf-8")
	print(f"wrote {args.out}")


def main() -> int:
	parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
	parser.add_argument(
		"--sample", nargs=3, action="append", metavar=("LANGUAGE", "TITLE", "DIRECTORY"),
		help=f"a source tree to measure; LANGUAGE is one of {', '.join(LANGUAGES)}",
	)
	parser.add_argument("--work", type=Path, help="where to keep the projects and the runs, to go on after a stop")
	parser.add_argument("--max-lines", type=int, default=1_000_000, help="take no more lines of a sample than this")
	parser.add_argument("--runs", type=int, default=3, help="how often to run each check")
	parser.add_argument(
		"--rule-lines", type=int, default=RULE_LINES, help="measure each rule alone on the samples of at least this many lines"
	)
	parser.add_argument("--rule-rounds", type=int, default=RULE_ROUNDS, help="how often to run each rule alone")
	parser.add_argument("--scale", type=float, default=1.0, help="shrink the generated projects, for a trial run")
	parser.add_argument("--add", metavar="RULE", choices=list(RULES), help="measure only this rule, and add it to --out")
	parser.add_argument("--out", type=Path, default=OUT)
	args = parser.parse_args()
	for language, _, source in args.sample or []:
		if language not in LANGUAGES or not Path(source).is_dir():
			parser.error(f"--sample {language} ... {source}: no such language or directory")

	if BIN.resolve().parent.name == "debug":
		parser.error(f"{BIN} is a debug build: run `cargo build --release` first, or set ARCHMONITOR_BIN")
	work = args.work or Path(tempfile.mkdtemp(prefix="archmonitor-cost-"))
	work.mkdir(parents=True, exist_ok=True)
	threads = os.cpu_count() or 1
	projects = Projects(work, threads, args.runs, max(int(PACE_LINES * args.scale), FILE_LINES))
	version = subprocess.run([str(BIN), "--version"], capture_output=True, text=True, check=True).stdout.strip()
	listed = subprocess.run([str(BIN), "rules"], capture_output=True, text=True, check=True).stdout
	known = [line.split()[0] for line in listed.splitlines() if line.strip()]
	if sorted(known) != sorted(RULES):
		parser.error(f"RULES of this script and `archmonitor rules` differ: {sorted(set(known) ^ set(RULES))}")

	if args.add:
		add_rule(projects, args.add, version, args)
		if not args.work:
			shutil.rmtree(work)
		return 0

	empty = projects.generated(40, 1)
	fixed = projects.measure(empty, ("rule",))["rule"]["memory"]
	projects.pace("generated")
	generated = measure_generated(projects, args.scale)
	languages = measure_samples(projects, args.sample, args.max_lines)
	rules = measure_rules(projects, args.sample, args.max_lines, args.rule_lines, args.rule_rounds, list(RULES))
	if not rules:
		parser.error("no sample is large enough to measure each rule on: see --rule-lines")
	for language in languages:
		language["check"] = check_cost(language, threads)

	result = {
		"tool": version,
		"commit": source_commit(),
		"machine": machine(),
		"threads": threads,
		"min_tokens": MIN_TOKENS,
		"fixed_memory": fixed,
		"languages": languages,
		"no_duplicate_code": rule_cost(languages, threads),
		"generated": generated,
		"each_rule": {"projects": rules, **rule_shares(rules, list(RULES))},
		"pace": {"lines": projects.pace_lines, "elapsed": projects.paces},
	}
	args.out.write_text(json.dumps(result, indent="\t") + "\n", encoding="utf-8")
	print(f"wrote {args.out}")
	if not args.work:
		shutil.rmtree(work)
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
