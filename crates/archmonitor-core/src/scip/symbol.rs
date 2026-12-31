//! Names of symbols, such as `scip-java maven shop 1.0 com/shop/Cart#total(+1).`

use super::{Symbol, METHOD_KINDS};

impl Symbol {
    pub(super) fn describe(&mut self, kind: u32, display: Option<String>) {
        if kind != 0 {
            self.kind = if self.kind == 0 || self.kind == kind {
                kind
            } else {
                u32::MAX
            };
        }
        // A package descriptor holds the import path. Its clause can use another name.
        if kind == 35 {
            if let Some(name) = display.filter(|s| !s.is_empty()) {
                self.last = Some(LastPart {
                    name,
                    is_method: false,
                });
            }
        }
        // The name of one in a Go interface looks like that of a variable.
        if METHOD_KINDS.contains(&kind) {
            if let Some(last) = &mut self.last {
                last.is_method = true;
            }
        }
    }
}

/// The last part of a symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LastPart {
    /// As code writes it.
    pub(crate) name: String,
    pub(crate) is_method: bool,
}

/// The name that a symbol ends with. `None` for a local variable, which has none.
pub(super) fn last_part(symbol: &str) -> Option<LastPart> {
    if symbol.starts_with("local ") {
        return None;
    }
    let mut is_method = false;
    let end = symbol.strip_suffix(['/', '#', '.', ':', '!', ']', ')'])?;
    let mut rest = end;
    if symbol.ends_with('.') && end.ends_with(')') {
        // `total(+1).` has a number where several methods share a name.
        rest = &end[..end.rfind('(')?];
        is_method = true;
    }
    let name = match rest.strip_suffix('`') {
        Some(quoted) => unquoted(quoted)?,
        None => {
            let is_simple = |ch: char| ch.is_alphanumeric() || "_+-$".contains(ch);
            let start = rest.rfind(|ch| !is_simple(ch));
            let first = |at: usize| at + rest[at..].chars().next().map_or(0, char::len_utf8);
            rest[start.map_or(0, first)..].to_string()
        }
    };
    // `<get>total` is what scip-typescript calls the getter of `total`.
    let marked = name.strip_prefix('<').and_then(|name| name.split_once('>'));
    let name = match marked {
        Some((_, plain)) if !plain.is_empty() => plain.to_string(),
        _ => name,
    };
    (!name.is_empty()).then_some(LastPart { name, is_method })
}

/// The name in front of the last backtick. Two of them stand for one in the name.
fn unquoted(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut start = text.len();
    loop {
        start = text[..start].rfind('`')?;
        if start == 0 || bytes[start - 1] != b'`' {
            return Some(text[start + 1..].replace("``", "`"));
        }
        start -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::last_part;

    fn part(symbol: &str) -> (String, bool) {
        let part = last_part(symbol).unwrap();
        (part.name, part.is_method)
    }

    #[test]
    fn methods_are_told_from_fields_and_types() {
        let java = "semanticdb maven shop 1.0 com/shop/Cart#";
        assert_eq!(part(java), ("Cart".into(), false));
        assert_eq!(part(&format!("{java}total().")), ("total".into(), true));
        assert_eq!(part(&format!("{java}total(+1).")), ("total".into(), true));
        assert_eq!(part(&format!("{java}total.")), ("total".into(), false));
        assert_eq!(part(&format!("{java}total().(tax)")), ("tax".into(), false));
    }

    #[test]
    fn quoted_names_are_unquoted() {
        let go = "scip-go gomod example.com/shop v1 `example.com/shop`/Cart#`a``b`().";
        assert_eq!(part(go), ("a`b".into(), true));
        assert_eq!(
            part("ts . . . `cart.ts`/Cart#`<get>total`()."),
            ("total".into(), true)
        );
        assert_eq!(part("j . . . Cart#`<init>`()."), ("<init>".into(), true));
    }

    #[test]
    fn local_symbols_have_no_name() {
        assert_eq!(last_part("local 12"), None);
    }
}
