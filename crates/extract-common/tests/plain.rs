use extract_common::PlainTypes;

static PLAIN: PlainTypes = PlainTypes {
    values: &["String", "string", "int", "null"],
    wrappers: &["List", "Map", "const", "vector"],
};

#[test]
fn holds_types_with_only_plain_names() {
    for ty in [
        "String",
        "java.lang.String",
        "std::string",
        "String?",
        "int[]",
        "[int; 4]",
        "const std::vector<std::string>",
        "Map<String, List<int>>",
        "'on' | 'off' | null",
        "{ host: string; port?: int }",
        "String...",
        "List<@Nullable String>",
        "List",
    ] {
        assert!(PLAIN.holds(ty), "{ty}");
    }
}

#[test]
fn does_not_hold_types_with_another_name() {
    for ty in [
        "",
        "()",
        "Repo",
        "List<Repo>",
        "Map<String, app.Repo>",
        "String.Builder",
        "() => string",
        "(int) -> String",
        "{ repo: Repo }",
        "{ load(): string }",
        "'on' | Repo",
        "@Nullable Repo",
    ] {
        assert!(!PLAIN.holds(ty), "{ty}");
    }
}
