//! One assignment must explain an entire finding, including every edge of a path.
use crate::config::BuildConfiguration;
use archmonitor_plugin_api::Condition;
use std::collections::{BTreeMap, BTreeSet};

const MAX_BUILDS: usize = 64;

#[derive(Default)]
pub(crate) struct Options(BTreeMap<String, BTreeSet<String>>);

#[derive(Default, Clone)]
pub(crate) struct Assignment {
    values: BTreeMap<String, String>,
    flags: BTreeSet<String>,
    named: bool,
}

impl Options {
    pub(crate) fn collect(&mut self, condition: &Condition) {
        match condition {
            Condition::Equals(key, value) => {
                self.0.entry(key.clone()).or_default().insert(value.clone());
            }
            Condition::Flag(flag) => {
                self.0.entry(flag.clone()).or_default().insert("on".into());
            }
            Condition::All(items) | Condition::Any(items) => {
                for item in items {
                    self.collect(item)
                }
            }
            Condition::Not(inner) => self.collect(inner),
            Condition::Unknown(_) => (),
        }
    }

    // Sample complete assignments so one unrelated flag cannot hide all
    // conditional imports. Try each option both alone and with the other flags.
    fn samples(&self) -> Vec<Assignment> {
        let mut off = Assignment::default();
        let mut on = Assignment::default();
        for (name, values) in &self.0 {
            off.values.insert(name.clone(), "*".into());
            if let Some(first) = values.first() {
                on.values.insert(name.clone(), first.clone());
            }
        }
        let options = self
            .0
            .iter()
            .flat_map(|(name, values)| values.iter().map(move |value| (name, value)));
        let singles = options.map(|(name, value)| {
            let mut single = off.clone();
            single.values.insert(name.clone(), value.clone());
            single
        });
        let omissions = self.0.keys().map(|name| {
            let mut without = on.clone();
            without.values.insert(name.clone(), "*".into());
            without
        });
        let mut seen = BTreeSet::new();
        [off.clone(), on.clone()]
            .into_iter()
            .chain(singles)
            .chain(omissions)
            .map(|mut build| {
                self.align_family(&mut build);
                build
            })
            .filter(|build| seen.insert(build.values.clone()))
            .take(MAX_BUILDS)
            .collect()
    }

    fn align_family(&self, build: &mut Assignment) {
        let Some(family) = build.values.get("target_os").and_then(|os| family(os)) else {
            return;
        };
        if let Some(value) = build.values.get_mut("target_family") {
            *value = if self.0["target_family"].contains(family) {
                family.into()
            } else {
                "*".into()
            };
        }
    }

    pub(crate) fn builds(
        &self,
        named: &BTreeMap<String, BuildConfiguration>,
        notes: &mut Vec<String>,
    ) -> Vec<(String, Assignment)> {
        if !named.is_empty() {
            return named
                .iter()
                .map(|(name, config)| (name.clone(), Assignment::named(config)))
                .collect();
        }
        let mut builds = vec![Assignment::default()];
        for (name, values) in &self.0 {
            // Keep a case in which none of the values in the source applies.
            if builds.len().saturating_mul(values.len() + 1) > MAX_BUILDS {
                notes.push(format!("uncertain build conditions: more than {MAX_BUILDS} assignments; sampling individual options, set build_configurations to check other combinations"));
                builds = self.samples();
                break;
            }
            builds = combinations(&builds, name, values);
        }
        builds
            .into_iter()
            .filter(|build| build.compatible(&self.0))
            .map(|it| (it.label(&self.0), it))
            .collect()
    }
}

fn combinations(builds: &[Assignment], name: &str, values: &BTreeSet<String>) -> Vec<Assignment> {
    let mut next = Vec::new();
    for value in values.iter().map(String::as_str).chain(["*"]) {
        for mut build in builds.iter().cloned() {
            build.values.insert(name.to_string(), value.to_string());
            next.push(build);
        }
    }
    next
}

fn family(os: &str) -> Option<&'static str> {
    match os {
        "windows" => Some("windows"),
        "linux" | "macos" | "ios" | "android" | "freebsd" | "netbsd" | "openbsd" | "aix"
        | "dragonfly" | "solaris" | "illumos" | "haiku" => Some("unix"),
        _ => None,
    }
}

impl Assignment {
    pub(crate) fn named(config: &BuildConfiguration) -> Self {
        let fields = [
            ("goos", &config.goos),
            ("goarch", &config.goarch),
            ("target_arch", &config.target_arch),
            ("target_os", &config.target_os),
            ("target_env", &config.target_env),
            ("target_family", &config.target_family),
        ];
        let mut values: BTreeMap<_, _> = fields
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v.clone()?)))
            .collect();
        for (name, value) in [
            ("configuration", &config.configuration),
            ("platform", &config.platform),
            ("target_framework", &config.target_framework),
        ] {
            if let Some(value) = value {
                values.insert(name.to_string(), value.to_ascii_lowercase());
            }
        }
        if let Some(family) = config.target_os.as_deref().and_then(family) {
            values.insert("target_family".into(), family.into());
        }
        let names = [
            ("symbol", &config.symbols),
            ("feature", &config.features),
            ("tag", &config.tags),
        ];
        let flags = names
            .into_iter()
            .flat_map(|(prefix, items)| items.iter().map(move |item| format!("{prefix}:{item}")))
            .collect();
        Self {
            values,
            flags,
            named: true,
        }
    }

    fn compatible(&self, options: &BTreeMap<String, BTreeSet<String>>) -> bool {
        let Some(os) = self.values.get("target_os") else {
            return true;
        };
        let Some(active) = self.values.get("target_family") else {
            return true;
        };
        let Some(want) = family(os) else { return true };
        active == want || (active == "*" && !options["target_family"].contains(want))
    }

    fn label(&self, options: &BTreeMap<String, BTreeSet<String>>) -> String {
        self.values
            .iter()
            .map(|(key, value)| match (key.contains(':'), value.as_str()) {
                (true, "*") => format!("!{key}"),
                (true, _) => key.clone(),
                (false, "*") => format!(
                    "{key}!={}",
                    options[key].iter().cloned().collect::<Vec<_>>().join("|")
                ),
                _ => format!("{key}={value}"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(crate) fn matches(&self, expr: &Condition) -> Result<bool, String> {
        match expr {
            Condition::All(terms) => self.group(terms, true),
            Condition::Any(terms) => self.group(terms, false),
            Condition::Not(term) => Ok(!self.matches(term)?),
            Condition::Flag(flag) if self.named => Ok(self.flags.contains(flag)),
            Condition::Flag(flag) => self.equals(flag, "on"),
            Condition::Equals(key, value) => self.equals(key, value),
            Condition::Unknown(text) => Err(format!("unsupported expression {text}")),
        }
    }

    fn equals(&self, key: &str, value: &str) -> Result<bool, String> {
        self.values
            .get(key)
            .map(|v| v == value)
            .ok_or_else(|| format!("no value for {key}"))
    }

    fn group(&self, terms: &[Condition], all: bool) -> Result<bool, String> {
        let mut result = Ok(all);
        for term in terms {
            match self.matches(term) {
                Err(error) => result = Err(error),
                Ok(value) if value != all => return Ok(value),
                _ => (),
            }
        }
        result
    }
}
