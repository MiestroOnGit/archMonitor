//! A JSON Schema validator for the keywords that the config schema uses.

use serde_json::Value;

/// Whether `value` is valid. Panics at a keyword that it does not know, so that a
/// new one cannot go unchecked.
pub fn is_valid(root: &Value, value: &Value) -> bool {
    check(root, root, value)
}

fn check(root: &Value, schema: &Value, value: &Value) -> bool {
    if let Some(allowed) = schema.as_bool() {
        return allowed;
    }
    let keywords = schema.as_object().expect("a schema is an object or a bool");
    keywords
        .iter()
        .all(|(keyword, argument)| holds(root, schema, keyword, argument, value))
}

fn holds(root: &Value, schema: &Value, keyword: &str, argument: &Value, value: &Value) -> bool {
    let list = || argument.as_array().unwrap();
    let matching = |options: &[Value]| {
        let options = options.iter();
        options.filter(|option| check(root, option, value)).count()
    };
    match keyword {
        "$schema" | "$id" | "title" | "description" | "default" | "definitions" => true,
        "$ref" => {
            let pointer = argument.as_str().unwrap().trim_start_matches('#');
            check(root, root.pointer(pointer).unwrap(), value)
        }
        "const" => value == argument,
        "enum" => list().contains(value),
        "anyOf" => matching(list()) > 0,
        "oneOf" => matching(list()) == 1,
        "type" => matches_type(argument, value),
        "minimum" => value
            .as_f64()
            .is_none_or(|number| number >= argument.as_f64().unwrap()),
        "minLength" => value
            .as_str()
            .is_none_or(|s| s.chars().count() as u64 >= argument.as_u64().unwrap()),
        "minItems" => value
            .as_array()
            .is_none_or(|items| items.len() as u64 >= argument.as_u64().unwrap()),
        "items" => value
            .as_array()
            .is_none_or(|items| items.iter().all(|item| check(root, argument, item))),
        "required" => value.as_object().is_none_or(|object| {
            let mut keys = list().iter().map(|key| key.as_str().unwrap());
            keys.all(|key| object.contains_key(key))
        }),
        "properties" => value.as_object().is_none_or(|object| {
            let mut entries = object.iter();
            entries.all(|(key, item)| argument.get(key).is_none_or(|it| check(root, it, item)))
        }),
        "additionalProperties" => value.as_object().is_none_or(|object| {
            let mut others = object
                .iter()
                .filter(|(key, _)| schema["properties"].get(key).is_none());
            others.all(|(_, item)| check(root, argument, item))
        }),
        _ => check_limits(root, keyword, argument, value),
    }
}

fn check_limits(root: &Value, keyword: &str, argument: &Value, value: &Value) -> bool {
    match keyword {
        "propertyNames" => value.as_object().is_none_or(|object| {
            object
                .keys()
                .all(|key| check(root, argument, &Value::String(key.clone())))
        }),
        "minLength" => value
            .as_str()
            .is_none_or(|s| s.chars().count() as u64 >= argument.as_u64().unwrap()),
        "minItems" => value
            .as_array()
            .is_none_or(|items| items.len() as u64 >= argument.as_u64().unwrap()),
        _ => panic!("the validator does not know the keyword {keyword}"),
    }
}

fn has_type(name: &Value, value: &Value) -> bool {
    match name.as_str().unwrap() {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        name => panic!("the validator does not know the type {name}"),
    }
}

fn matches_type(argument: &Value, value: &Value) -> bool {
    match argument.as_array() {
        Some(types) => types.iter().any(|name| has_type(name, value)),
        None => has_type(argument, value),
    }
}
