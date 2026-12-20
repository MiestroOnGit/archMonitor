use archmonitor_plugin_api::{
    slash_path, ExtractContext, InjectionSite, LanguageFrontend, LanguageId, SourceFile, TypeKind,
};
use lang_java::JavaFrontend;
use std::fs;
use std::path::{Path, PathBuf};

fn source(relative: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(relative),
        relative_path: PathBuf::from(relative),
        language: LanguageId::java(),
        contents: contents.to_string(),
    }
}

fn extract(files: Vec<SourceFile>) -> archmonitor_plugin_api::LanguageFacts {
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
    };
    JavaFrontend.extract(&cx, &files).expect("extract")
}

fn type_named<'a>(
    facts: &'a archmonitor_plugin_api::LanguageFacts,
    name: &str,
) -> &'a archmonitor_plugin_api::TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.name == name || ty.qualified_name == name)
        .unwrap_or_else(|| panic!("missing type {name} in {:?}", facts.types))
}

#[test]
fn extracts_function_metrics() {
    let facts = extract(vec![source(
        "src/App.java",
        "class App { int work(int n) { if (n > 0 && n < 3) { return n; } return 0; } }",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

#[test]
fn frontend_identity() {
    let frontend = JavaFrontend;
    assert_eq!(frontend.id(), LanguageId::java());
    assert_eq!(frontend.file_extensions(), &["java"]);
}

#[test]
fn extracts_packages_and_default_package() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter {}\n",
        ),
        source("Loose.java", "public class Loose {}\n"),
    ]);

    let api = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "com.example.api")
        .expect("api package");
    assert_eq!(api.id.as_str(), "java:com.example.api");
    assert_eq!(
        api.parent.as_ref().map(|id| id.as_str()),
        Some("java:com.example")
    );
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com.example"));
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com"));

    let default_pkg = facts
        .packages
        .iter()
        .find(|pkg| pkg.name.is_empty())
        .expect("default package");
    assert_eq!(default_pkg.id.as_str(), "java:");
    assert!(default_pkg
        .files
        .iter()
        .any(|path| slash_path(path) == "Loose.java"));

    let greeter = type_named(&facts, "Greeter");
    assert_eq!(greeter.kind, TypeKind::Interface);
    assert!(greeter.is_contract);
    assert!(!greeter.is_concrete);
    assert_eq!(greeter.qualified_name, "com.example.api.Greeter");
    assert_eq!(greeter.line, 2);
    assert_eq!(
        slash_path(&greeter.file),
        "src/com/example/api/Greeter.java"
    );
}

#[test]
fn resolves_project_imports_and_records_unresolved() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter { String greet(); }\n",
        ),
        source(
            "src/com/example/app/App.java",
            r#"
package com.example.app;

import com.example.api.Greeter;
import com.example.api.MissingType;
import java.util.List;
import org.slf4j.Logger;

public class App {
    private final Greeter greeter;
    public App(Greeter greeter) { this.greeter = greeter; }
}
"#,
        ),
    ]);

    let edge = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "com.example.api.Greeter")
        .expect("resolved project import");
    assert_eq!(edge.to_package.as_str(), "java:com.example.api");
    assert_eq!(
        edge.to_file.as_ref().map(|path| slash_path(path)),
        Some("src/com/example/api/Greeter.java".to_string())
    );
    assert_eq!(edge.from_package.as_str(), "java:com.example.app");

    assert!(
        facts
            .edges
            .iter()
            .all(|edge| edge.raw_target != "com.example.api.MissingType"),
        "unresolved imports must not become edges"
    );
    let missing = facts
        .unresolved
        .iter()
        .find(|item| item.target == "com.example.api.MissingType")
        .expect("project-looking unresolved import");
    assert!(!missing.external);

    let jdk = facts
        .unresolved
        .iter()
        .find(|item| item.target == "java.util.List")
        .expect("jdk import recorded as unresolved");
    assert!(jdk.external);
    assert!(facts
        .edges
        .iter()
        .all(|edge| !edge.raw_target.starts_with("java.")));

    let logger = facts
        .unresolved
        .iter()
        .find(|item| item.target == "org.slf4j.Logger")
        .expect("external library import");
    assert!(logger.external);
}

#[test]
fn records_implementations_when_contract_resolves() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter {}\n",
        ),
        source(
            "src/com/example/api/AbstractGreeter.java",
            "package com.example.api;\npublic abstract class AbstractGreeter implements Greeter {}\n",
        ),
        source(
            "src/com/example/app/HelloGreeter.java",
            r#"
package com.example.app;
import com.example.api.AbstractGreeter;
import com.example.api.Greeter;
import java.io.Serializable;
public class HelloGreeter extends AbstractGreeter implements Greeter, Serializable {}
"#,
        ),
        source(
            "src/com/example/api/ChildGreeter.java",
            "package com.example.api;\npublic interface ChildGreeter extends Greeter {}\n",
        ),
    ]);

    let hello = type_named(&facts, "HelloGreeter");
    let greeter = type_named(&facts, "Greeter");
    let abstract_greeter = type_named(&facts, "AbstractGreeter");
    let child = type_named(&facts, "ChildGreeter");

    assert!(abstract_greeter.is_contract);
    assert!(!abstract_greeter.is_concrete);
    assert!(hello.is_concrete);

    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == hello.id && item.contract == greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == hello.id && item.contract == abstract_greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == abstract_greeter.id && item.contract == greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == child.id && item.contract == greeter.id }));
    assert!(
        facts
            .implementations
            .iter()
            .all(|item| item.contract != hello.id || item.implementor != hello.id),
        "external Serializable must not invent a project contract type"
    );
    assert!(facts
        .types
        .iter()
        .all(|ty| ty.qualified_name != "java.io.Serializable"));
}

#[test]
fn counts_constructor_and_field_injection() {
    let facts = extract(vec![source(
        "src/com/example/app/Service.java",
        r#"
package com.example.app;

import javax.inject.Inject;
import org.springframework.beans.factory.annotation.Autowired;

public class Service {
    @Inject
    private Repo repo;

    @Autowired
    private Clock clock;

    private int ignored;

    public Service(Repo repo, Clock clock, int retries, String name) {}
}
"#,
    )]);

    let service = type_named(&facts, "Service");
    let constructor = facts
        .injections
        .iter()
        .find(|item| item.type_id == service.id && item.site == InjectionSite::Constructor)
        .expect("constructor injection");
    // Primitive and String parameters are excluded from the collaborator budget.
    assert_eq!(constructor.collaborator_count, 2);
    assert_eq!(constructor.collaborators, vec!["Repo", "Clock"]);

    let fields: Vec<_> = facts
        .injections
        .iter()
        .filter(|item| item.type_id == service.id && item.site == InjectionSite::Field)
        .collect();
    assert_eq!(fields.len(), 2);
    assert!(fields.iter().all(|item| item.collaborator_count == 1));
    assert!(fields.iter().any(|item| item.collaborators == ["Repo"]));
    assert!(fields.iter().any(|item| item.collaborators == ["Clock"]));
}

#[test]
fn extracts_nested_local_and_anonymous_types() {
    let facts = extract(vec![source(
        "src/com/example/app/Outer.java",
        r#"
package com.example.app;

public class Outer {
    public static class StaticMember {}
    public class Inner {}
    public interface NestedApi {}
    public enum NestedKind { A }

    public void run() {
        class LocalHelper {}
        Runnable task = new Runnable() {
            public void run() {}
        };
    }
}
"#,
    )]);

    let outer = type_named(&facts, "Outer");
    let static_member = type_named(&facts, "StaticMember");
    let inner = type_named(&facts, "Inner");
    let nested_api = type_named(&facts, "NestedApi");
    let nested_kind = type_named(&facts, "NestedKind");
    let local = type_named(&facts, "LocalHelper");
    let anonymous = facts
        .types
        .iter()
        .find(|ty| ty.name.starts_with("$anon"))
        .expect("anonymous type");

    assert_eq!(static_member.parent_type.as_ref(), Some(&outer.id));
    assert!(static_member.is_nested);
    assert!(static_member.is_static_nested);
    assert!(!static_member.nested_in_function);

    assert_eq!(inner.parent_type.as_ref(), Some(&outer.id));
    assert!(inner.is_nested);
    assert!(!inner.is_static_nested);

    assert_eq!(nested_api.kind, TypeKind::Interface);
    assert!(nested_api.is_nested);
    assert!(nested_api.is_static_nested);

    assert_eq!(nested_kind.kind, TypeKind::Enum);
    assert!(nested_kind.is_nested);
    assert!(nested_kind.is_static_nested);

    assert_eq!(local.parent_type.as_ref(), Some(&outer.id));
    assert!(local.is_nested);
    assert!(local.nested_in_function);
    assert!(!local.is_static_nested);

    assert_eq!(anonymous.parent_type.as_ref(), Some(&outer.id));
    assert!(anonymous.is_nested);
    assert!(anonymous.nested_in_function);
    assert!(!anonymous.is_static_nested);
    assert!(anonymous.is_concrete);
}

#[test]
fn recovers_facts_from_broken_file_without_inventing() {
    let facts = extract(vec![source(
        "src/com/broken/Broken.java",
        r#"
package com.broken;

public class Recovered {
    public Recovered() {}
}

public class Broken {
    public void oops( {
}
"#,
    )]);

    assert!(
        !facts.diagnostics.is_empty(),
        "broken files must attach parse diagnostics"
    );
    assert!(facts
        .diagnostics
        .iter()
        .any(|diag| slash_path(&diag.file) == "src/com/broken/Broken.java"));

    let recovered = facts
        .types
        .iter()
        .find(|ty| ty.name == "Recovered")
        .expect("recovered type from partial parse");
    assert_eq!(recovered.qualified_name, "com.broken.Recovered");
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com.broken"));

    assert!(
        facts.types.iter().all(|ty| !ty.name.is_empty()),
        "partial parses must not invent unnamed types"
    );
}

#[test]
fn extracts_records_and_enums() {
    let facts = extract(vec![
        source(
            "src/com/example/model/Point.java",
            "package com.example.model;\npublic record Point(int x, Repo repo) {}\n",
        ),
        source(
            "src/com/example/model/Repo.java",
            "package com.example.model;\npublic interface Repo {}\n",
        ),
        source(
            "src/com/example/model/Status.java",
            "package com.example.model;\npublic enum Status implements Named { OK; }\ninterface Named {}\n",
        ),
    ]);

    let point = type_named(&facts, "Point");
    assert_eq!(point.kind, TypeKind::Class);
    assert!(point.is_concrete);
    let ctor = facts
        .injections
        .iter()
        .find(|item| item.type_id == point.id && item.site == InjectionSite::Constructor)
        .expect("record constructor");
    assert_eq!(ctor.collaborator_count, 1);
    assert_eq!(ctor.collaborators, vec!["Repo"]);

    let status = type_named(&facts, "Status");
    assert_eq!(status.kind, TypeKind::Enum);
    let named = type_named(&facts, "Named");
    assert!(facts
        .implementations
        .iter()
        .any(|item| item.implementor == status.id && item.contract == named.id));
}

#[test]
fn pass_fixture_extracts() {
    let facts = extract_fixture("pass");
    assert!(facts.diagnostics.is_empty(), "{:?}", facts.diagnostics);
    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "com.example.api"));
    assert!(facts
        .types
        .iter()
        .any(|ty| ty.name == "Greeter" && ty.is_contract));
    assert!(facts.implementations.iter().any(|item| facts
        .types
        .iter()
        .any(|ty| ty.id == item.implementor && ty.name == "HelloGreeter")));
    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.raw_target.contains("Greeter")));
}

#[test]
fn fail_fixture_has_architecture_smells() {
    let facts = extract_fixture("fail");
    let wide = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "com.example.wide")
        .expect("wide package");
    let child_packages = facts
        .packages
        .iter()
        .filter(|pkg| pkg.parent.as_ref() == Some(&wide.id))
        .count();
    assert!(
        child_packages >= 3,
        "fail fixture should exceed a tight package width, got {child_packages}"
    );

    let lonely = facts
        .types
        .iter()
        .find(|ty| ty.name == "LonelyApi")
        .expect("unimplemented contract");
    assert!(lonely.is_contract);
    assert!(facts
        .implementations
        .iter()
        .all(|item| item.contract != lonely.id));

    let fat = facts
        .injections
        .iter()
        .find(|item| item.collaborator_count >= 6)
        .expect("constructor with many collaborators");
    assert!(fat.collaborator_count >= 6);
}

fn extract_fixture(kind: &str) -> archmonitor_plugin_api::LanguageFacts {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/java")
        .join(kind);
    let mut files = Vec::new();
    collect_java_files(&root, &root, &mut files);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
    };
    JavaFrontend.extract(&cx, &files).expect("fixture extract")
}

fn collect_java_files(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display())) {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_java_files(root, &path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("java") {
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            out.push(SourceFile {
                path: path.clone(),
                relative_path: relative,
                language: LanguageId::java(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}
