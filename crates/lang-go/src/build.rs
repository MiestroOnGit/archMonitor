use archmonitor_plugin_api::{BuildRegion, Condition, SourceFile};
use extract_common::conditions::expression;

const GOOS: &[&str] = &[
    "aix",
    "android",
    "darwin",
    "dragonfly",
    "freebsd",
    "hurd",
    "illumos",
    "ios",
    "js",
    "linux",
    "netbsd",
    "openbsd",
    "plan9",
    "solaris",
    "wasip1",
    "windows",
];
const ARCH: &[&str] = &[
    "386", "amd64", "arm", "arm64", "loong64", "mips", "mipsle", "mips64", "mips64le", "ppc64",
    "ppc64le", "riscv64", "s390x", "wasm",
];

fn tag(name: &str) -> Condition {
    let os = |value| Condition::equals("goos", value);
    let alias = match name {
        "linux" => Some("android"),
        "darwin" => Some("ios"),
        "solaris" => Some("illumos"),
        _ => None,
    };
    if let Some(alias) = alias {
        Condition::Any(vec![os(name), os(alias)])
    } else if name == "unix" {
        let other = ["js", "plan9", "wasip1", "windows"].map(os);
        Condition::Any(other.into()).inverted()
    } else if GOOS.contains(&name) {
        os(name)
    } else if ARCH.contains(&name) {
        Condition::equals("goarch", name)
    } else {
        Condition::Flag(format!("tag:{name}"))
    }
}

fn suffixes(file: &SourceFile) -> Vec<Condition> {
    let stem = file
        .relative_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let name = stem.strip_suffix("_test").unwrap_or(&stem);
    let Some((prefix, last)) = name.rsplit_once('_') else {
        return vec![];
    };
    if ARCH.contains(&last) {
        let mut tests = vec![tag(last)];
        if let Some((_, os)) = prefix.rsplit_once('_').filter(|(_, os)| GOOS.contains(os)) {
            tests.push(tag(os));
        }
        return tests;
    }
    GOOS.contains(&last)
        .then(|| tag(last))
        .into_iter()
        .collect()
}

// Legacy Go constraints join separate lines with AND, space-separated
// alternatives with OR, and the comma-separated terms within one alternative with AND.
fn legacy_constraint(text: &str) -> Condition {
    let term = |value: &str| {
        let name = value.strip_prefix('!').unwrap_or(value);
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        {
            return Condition::Unknown(text.into());
        }
        if value.starts_with('!') {
            tag(name).inverted()
        } else {
            tag(name)
        }
    };
    let alternative = |value: &str| Condition::All(value.split(',').map(term).collect());
    Condition::Any(text.split_whitespace().map(alternative).collect())
}

pub(super) fn regions(file: &SourceFile) -> Vec<BuildRegion> {
    let mut tests = suffixes(file);
    let mut modern = Vec::new();
    let mut legacy = Vec::new();
    for line in file.contents.lines().map(str::trim) {
        if line.starts_with("package ") {
            break;
        }
        if let Some(text) = line
            .strip_prefix("//go:build")
            .filter(|s| s.starts_with(char::is_whitespace))
        {
            modern.push(expression(text, &|name| Some(tag(name))));
        } else if let Some(text) = line
            .strip_prefix("//")
            .and_then(|body| body.trim_start().strip_prefix("+build"))
            .filter(|s| s.starts_with(char::is_whitespace))
        {
            legacy.push(legacy_constraint(text));
        }
    }
    tests.extend(if modern.is_empty() { legacy } else { modern });
    if tests.is_empty() {
        return vec![];
    }
    vec![BuildRegion {
        range: 0..file.contents.len(),
        condition: Condition::All(tests),
    }]
}
