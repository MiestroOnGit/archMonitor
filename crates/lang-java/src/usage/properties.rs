//! Accessors that Kotlin code uses as properties: `shop.size` calls `getSize()`.

use archmonitor_plugin_api::{FunctionDeclaration, LanguageId, NameUse, SourceFile, UseTarget};
use extract_common::usage::{read_files, words_in};
use std::collections::HashMap;

/// The words in Kotlin files that may be the property of an accessor.
pub(super) fn property_uses(
    declarations: &[FunctionDeclaration],
    files: &[SourceFile],
) -> Vec<(usize, Vec<NameUse>)> {
    let mut accessors: HashMap<String, Vec<u32>> = HashMap::new();
    for (number, declaration) in declarations.iter().enumerate() {
        if let Some(property) = property_of(&declaration.name) {
            accessors.entry(property).or_default().push(number as u32);
        }
    }
    read_files(files, &LanguageId::kotlin(), |index, file| {
        let words = words_in(&file.contents, 0);
        let uses = words.filter_map(|word| {
            let start = word.start as usize;
            let text = &file.contents[start..start + word.length as usize];
            Some(NameUse {
                target: UseTarget::Declarations(accessors.get(text)?.clone()),
                ..word
            })
        });
        Some((index, uses.collect()))
    })
}

/// `total` of `getTotal`, `url` of `getURL`, and `urlPath` of `getURLPath`.
fn property_of(name: &str) -> Option<String> {
    let is_accessor = |rest: &str| rest.starts_with(char::is_uppercase);
    if name.strip_prefix("is").is_some_and(is_accessor) {
        return Some(name.to_string());
    }
    let rest = name.strip_prefix("get").or(name.strip_prefix("set"))?;
    if !is_accessor(rest) {
        return None;
    }
    let capitals = rest.chars().take_while(|ch| ch.is_uppercase()).count();
    let lowered = match capitals {
        1 => 1,
        all if all == rest.chars().count() => all,
        // The last one starts the next word.
        several => several - 1,
    };
    let chars = rest.chars().enumerate();
    let chars = chars.flat_map(|(at, ch)| match at < lowered {
        true => ch.to_lowercase().collect::<Vec<_>>(),
        false => vec![ch],
    });
    Some(chars.collect())
}

#[cfg(test)]
mod tests {
    use super::property_of;

    #[test]
    fn kotlin_names_a_property_after_its_accessor() {
        let property = |name| property_of(name).unwrap_or_default();
        assert_eq!(property("getTotal"), "total");
        assert_eq!(property("setTotal"), "total");
        assert_eq!(property("isEmpty"), "isEmpty");
        assert_eq!(property("getURL"), "url");
        assert_eq!(property("getURLPath"), "urlPath");
        assert_eq!(property("getter"), "");
        assert_eq!(property("total"), "");
    }
}
