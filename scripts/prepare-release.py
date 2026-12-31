#!/usr/bin/env python3
"""Prepare a full release on a branch of its own.

Usage:
    python3 scripts/prepare-release.py 0.9.0
    python3 scripts/prepare-release.py 0.9.0 --commit
    python3 scripts/prepare-release.py 0.9.0 --pr

The first form makes the branch dev/release-0.9.0 from origin/main, sets the
version, names the top section of the changelog, runs the checks, and leaves the
changes uncommitted. It also lists what a person has to look at: merged changes
without a changelog entry, other places that name the old version, and crates
that crates.io does not have yet.

Run it again on that branch after an edit. `--commit` makes a local commit for
the release workflow to test. `--pr` also pushes and opens a pull request.
Nothing here publishes a release. See docs/ci.md for that.
"""

import argparse
import json
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import NoReturn

ROOT = Path(__file__).resolve().parent.parent
SECTIONS = ["Behavior changes", "Added", "Changed", "Fixed"]
UNRELEASED = "## Unreleased\n"
# A change that touches nothing else needs no changelog entry.
NOT_SHIPPED = (".github/", ".claude/", ".cursor/", "docs/", "docs-site/", "scripts/", "xtask/")
# Measurements keep the version that they were made with.
KEEPS_OLD_VERSION = [":!CHANGELOG.md", ":!Cargo.lock", ":!docs-site/assets"]

# What comes before the version of archMonitor in the docs and manifests. Any
# other mention of the version is listed instead of changed, because a sentence
# such as "needs 0.7.0 or later" stays true.
BEFORE_VERSION = [
    r"archMonitor@v",
    r"ARCHMONITOR_VERSION=",
    r"a version such as (?:`|<code>)",
    r"Release to install: (?:`|<code>)",
    r"<artifactId>archmonitor-maven-plugin</artifactId>\s*<version>",
    r"&lt;artifactId&gt;archmonitor-maven-plugin&lt;/artifactId&gt;\s*&lt;version&gt;",
]
BEFORE_VERSION_IN = {
    "Cargo.toml": [r'^version = "', r'^.*path = "crates/.*version = "'],
    "integrations/gradle/build.gradle": [r'^version = "'],
    "integrations/npm/package.json": [r'^  "version": "'],
}


def fail(message) -> NoReturn:
    sys.exit(f"error: {message}")


def output(*command):
    done = subprocess.run(command, cwd=ROOT, text=True, stdout=subprocess.PIPE)
    if done.returncode != 0:
        fail(f"{' '.join(command)} failed")
    return done.stdout


def run(*command):
    print(f"\n$ {' '.join(command)}", flush=True)
    if subprocess.run(command, cwd=ROOT).returncode != 0:
        fail(f"{' '.join(command)} failed. Fix it and run this script again.")


def succeeds(*command):
    done = subprocess.run(
        command, cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    return done.returncode == 0


def parse(version):
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?", version)
    if not match:
        fail(f"{version} is no version such as 0.9.0 or 0.9.0-rc.1")
    return tuple(int(part) for part in match.groups()[:3]), match[4] or ""


def is_newer(new, old):
    (new_numbers, _), (old_numbers, old_suffix) = parse(new), parse(old)
    if new_numbers != old_numbers:
        return new_numbers > old_numbers
    return bool(old_suffix) and new != old


def cargo_version(text):
    match = re.search(r'^version = "(.*)"$', text, re.MULTILINE)
    if not match:
        fail("Cargo.toml names no version")
    return match[1]


def start_branch(branch, version):
    """Switch to the branch of the release, and make it when it is missing."""
    run("git", "fetch", "--quiet", "origin", "main")
    if output("git", "ls-remote", "--tags", "origin", f"refs/tags/v{version}"):
        fail(f"v{version} is released already")
    if output("git", "branch", "--show-current").strip() == branch:
        print(f"Going on with {branch}")
        return
    if output("git", "status", "--porcelain", "--untracked-files=no"):
        fail("there are uncommitted changes. Commit or stash them first.")
    if succeeds("git", "rev-parse", "--verify", f"refs/heads/{branch}"):
        fail(f"{branch} exists already. Switch to it to go on, or delete it.")
    current = cargo_version(output("git", "show", "origin/main:Cargo.toml"))
    if current != version and not is_newer(version, current):
        fail(f"{version} is not newer than {current}")
    run("git", "switch", "--create", branch, "--no-track", "origin/main")


def set_version(old, new):
    """Replace the old version where a known pattern says that it is ours."""
    ends = r"(?![\w-]|\.\w)"
    for name in output("git", "ls-files").splitlines():
        general = name == "README.md" or name.startswith(("docs/", "docs-site/content/", "integrations/"))
        before = BEFORE_VERSION_IN.get(name, []) + (BEFORE_VERSION if general else [])
        path = ROOT / name
        if not before or path.is_symlink() or not path.is_file():
            continue
        try:
            text = path.read_text()
        except UnicodeDecodeError:
            continue  # The Gradle wrapper is a jar.
        changed = text
        for pattern in before:
            changed = re.sub(
                f"({pattern}){re.escape(old)}{ends}",
                lambda match: match[1] + new,
                changed,
                flags=re.MULTILINE,
            )
        if changed != text:
            path.write_text(changed)


def name_changelog_section(version):
    """Name the top section, and join and order the parts that merges left in it."""
    path = ROOT / "CHANGELOG.md"
    text = path.read_text()
    if f"## {version}\n" in text:
        return
    if UNRELEASED not in text:
        fail(f"CHANGELOG.md has neither {UNRELEASED.strip()!r} nor '## {version}'")
    before, rest = text.split(UNRELEASED, 1)
    end = re.search(r"^## ", rest, re.MULTILINE)
    section, older = (rest[: end.start()], rest[end.start() :]) if end else (rest, "")
    intro, *pieces = re.split(r"^### (.*)\n", section, flags=re.MULTILINE)
    parts = {}
    for title, body in zip(pieces[::2], pieces[1::2]):
        if body.strip():
            parts.setdefault(title.strip(), []).append(body.strip("\n"))
    if not parts and not intro.strip():
        fail("the top section of CHANGELOG.md is empty")
    titles = [title for title in SECTIONS if title in parts]
    titles += [title for title in parts if title not in SECTIONS]
    blocks = [f"## {version}"]
    if intro.strip():
        blocks.append(intro.strip("\n"))
    for title in titles:
        blocks += [f"### {title}", "\n".join(parts[title])]
    path.write_text(before + "\n\n".join(blocks) + "\n" + (f"\n{older}" if older else ""))


def changes_without_entry(tag):
    """Merged changes to what ships that did not touch the changelog."""
    found = []
    for line in output("git", "log", "--reverse", "--first-parent", "--format=%H %s", f"{tag}..origin/main").splitlines():
        commit, subject = line.split(" ", 1)
        files = output("git", "diff", "--name-only", f"{commit}^", commit).splitlines()
        if "CHANGELOG.md" not in files and any(not name.startswith(NOT_SHIPPED) for name in files):
            found.append(f"{commit[:7]} {subject}")
    return found


def other_mentions(old):
    """Lines that still name the old version."""
    done = subprocess.run(
        ["git", "grep", "-nIwF", old, "--", ".", *KEEPS_OLD_VERSION],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
    )
    if done.returncode > 1:
        fail("git grep failed")
    found = []
    for line in done.stdout.splitlines():
        name, number, text = line.split(":", 2)
        start = max(text.find(old) - 50, 0)
        found.append(f"{name}:{number}: {text[start : start + 120].strip()}")
    return found


def crates_that_are_new():
    """Crates that crates.io has never seen, so the token must be allowed to make them."""
    metadata = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"))
    found = []
    for package in metadata["packages"]:
        if package["publish"] == []:
            continue
        name = package["name"]
        url = f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}"
        try:
            urllib.request.urlopen(url, timeout=30).close()
        except urllib.error.HTTPError as error:
            if error.code != 404:
                return [f"could not tell: crates.io answered {error.code} for {name}"]
            found.append(name)
        except OSError as error:
            return [f"could not tell: {error}"]
    return found


def check(version):
    run("bash", ".github/scripts/check-version.sh", version)
    run("cargo", "xtask")
    run("cargo", "test", "--workspace", "--locked", "--quiet")
    # Only the release workflow does this otherwise, when the change is merged.
    run("cargo", "publish", "--workspace", "--locked", "--dry-run", "--allow-dirty", "--quiet")


def commit_version(branch, version, open_pr):
    title = f"Prepare release {version}"
    if output("git", "status", "--porcelain", "--untracked-files=no"):
        run("git", "commit", "--all", "--message", title)
    if not open_pr:
        return
    run("git", "push", "--set-upstream", "origin", branch)
    body = (
        f"Sets the version to {version} and names the section of the changelog.\n\n"
        f"After the merge, open **Actions → Release → Run workflow** and enter `{version}`."
    )
    run("gh", "pr", "create", "--base", "main", "--head", branch, "--title", title, "--body", body)


def report(title, lines):
    if lines:
        print(f"\n{title}")
        for line in lines:
            print(f"  {line}")


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("version", help="version to release, such as 0.9.0")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--commit", action="store_true", help="commit the changes locally")
    action.add_argument("--pr", action="store_true", help="commit, push, and open the pull request")
    parser.add_argument("--skip-checks", action="store_true", help="leave the checks to CI")
    args = parser.parse_args()

    version = args.version.removeprefix("v")
    parse(version)
    branch = f"dev/release-{version}"
    start_branch(branch, version)

    current = cargo_version((ROOT / "Cargo.toml").read_text())
    if current != version:
        set_version(current, version)
        run("cargo", "update", "--workspace", "--quiet")
    name_changelog_section(version)

    tag = output("git", "describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", "origin/main").strip()
    if not args.skip_checks:
        check(version)

    report(f"Merged since {tag} without a changelog entry:", changes_without_entry(tag))
    report(f"Still name {tag[1:]}, change them if they should not:", other_mentions(tag[1:]))
    report("New on crates.io, so CARGO_REGISTRY_TOKEN must be allowed to publish new crates:", crates_that_are_new())

    if args.commit or args.pr:
        commit_version(branch, version, args.pr)
    else:
        print(f"\n{branch} is ready. Look at `git diff`, then run this again with --pr.")


if __name__ == "__main__":
    main()
