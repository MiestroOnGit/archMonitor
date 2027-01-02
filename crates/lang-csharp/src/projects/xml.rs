//! MSBuild XML is data. Never evaluate imports, functions or targets.
use archmonitor_plugin_api::Condition;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Project {
    pub sdk: bool,
    pub default_compile: Option<bool>,
    pub namespace: Option<String>,
    pub namespace_uncertain: bool,
    pub items: Vec<Item>,
}

pub(super) struct Item {
    pub kind: String,
    pub line: u32,
    pub properties: BTreeMap<String, String>,
    pub condition: Condition,
}

impl Item {
    fn new(
        source: &str,
        offset: usize,
        tag: &BytesStart<'_>,
        parents: &[Self],
    ) -> Result<Self, String> {
        let mut properties = BTreeMap::new();
        for attr in tag.attributes() {
            let attr = attr.map_err(|e| e.to_string())?;
            let name = String::from_utf8_lossy(attr.key.local_name().as_ref()).to_ascii_lowercase();
            let value = attr.unescape_value().map_err(|e| e.to_string())?;
            properties.insert(name, value.into_owned());
        }
        let kind = String::from_utf8_lossy(tag.local_name().as_ref()).to_ascii_lowercase();
        let mut guards: Vec<_> = parents
            .last()
            .map(|p| p.condition.clone())
            .into_iter()
            .collect();
        if let Some(test) = properties.get("condition") {
            guards.push(condition(test));
        }
        if matches!(kind.as_str(), "target" | "choose" | "when" | "otherwise") {
            guards.push(Condition::Unknown(kind.clone()));
        }
        let line = source[..offset].bytes().filter(|&b| b == b'\n').count() as u32 + 1;
        Ok(Self {
            kind,
            line,
            properties,
            condition: Condition::All(guards),
        })
    }
}

fn condition(expr: &str) -> Condition {
    let unknown = || Condition::Unknown(expr.into());
    let (a, b, invert) = if let Some((a, b)) = expr.split_once("==") {
        (a, b, false)
    } else if let Some((a, b)) = expr.split_once("!=") {
        (a, b, true)
    } else {
        return unknown();
    };
    let clean = |s: &str| s.trim().trim_matches(['\'', '"']).to_ascii_lowercase();
    let left = clean(a);
    let right = clean(b);
    let (property, value) = if right.starts_with("$(") {
        (right, left)
    } else {
        (left, right)
    };
    if value.contains(['$', '\'', '"', '(', ')']) {
        return unknown();
    }
    let key = match property.as_str() {
        "$(configuration)" => "configuration",
        "$(platform)" => "platform",
        "$(targetframework)" => "target_framework",
        _ => return unknown(),
    };
    let term = Condition::equals(key, &value);
    if invert {
        term.inverted()
    } else {
        term
    }
}

impl Project {
    pub(super) fn parse(source: &str) -> Result<Self, String> {
        let mut reader = Reader::from_str(source);
        let mut stack: Vec<Item> = Vec::new();
        let mut project = Self::default();
        loop {
            if stack.len() > 64 {
                return Err("project XML nested too deeply".into());
            }
            let offset = reader.buffer_position() as usize;
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(tag) => {
                    stack.push(Item::new(source, offset, &tag, &stack)?);
                }
                Event::Empty(tag) => project.close(Item::new(source, offset, &tag, &stack)?),
                Event::End(_) => {
                    project.close(stack.pop().ok_or("missing XML start tag")?);
                }
                Event::Text(text) => {
                    let value = text.unescape().map_err(|e| e.to_string())?;
                    project.property(&stack, value.trim());
                }
                Event::Eof => break,
                _ => (),
            }
        }
        if !stack.is_empty() {
            return Err("incomplete project XML".into());
        }
        Ok(project)
    }

    fn property(&mut self, stack: &[Item], value: &str) {
        let Some(item) = stack.last() else { return };
        let conditional = stack
            .iter()
            .any(|it| it.properties.contains_key("condition"));
        if item.kind == "rootnamespace" && (conditional || value.contains('$')) {
            self.namespace_uncertain = true;
        }
        if conditional {
            return;
        }
        match item.kind.as_str() {
            "enabledefaultitems" | "enabledefaultcompileitems" => {
                self.default_compile = value.to_ascii_lowercase().parse().ok()
            }
            "rootnamespace" if !value.contains('$') => self.namespace = Some(value.to_owned()),
            _ => (),
        }
    }

    fn close(&mut self, item: Item) {
        match item.kind.as_str() {
            "project" if item.properties.contains_key("sdk") => self.sdk = true,
            "sdk" => self.sdk = true,
            "compile" | "projectreference" => self.items.push(item),
            _ => (),
        }
    }
}
