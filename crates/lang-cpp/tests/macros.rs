//! Macros of Qt and of test frameworks, which stand where C++ has a declaration or a
//! statement of its own.

use archmonitor_plugin_api::{
    ExtractContext, FunctionFact, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, TypeKind,
};
use lang_cpp::CppFrontend;

fn extract(contents: &str) -> LanguageFacts {
    let file = SourceFile {
        path: "/project/src/a.cpp".into(),
        relative_path: "src/a.cpp".into(),
        language: LanguageId::cpp(),
        contents: contents.to_string(),
    };
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files: vec![file.clone()],
        with_tests: false,
    };
    CppFrontend.extract(&cx, &[file]).expect("extract")
}

fn functions(facts: &LanguageFacts) -> Vec<(&str, u32)> {
    let functions = facts.functions.iter();
    functions.map(|it| (it.name.as_str(), it.line)).collect()
}

fn function<'a>(facts: &'a LanguageFacts, name: &str) -> &'a FunctionFact {
    let mut functions = facts.functions.iter();
    let found = functions.find(|it| it.name == name);
    found.unwrap_or_else(|| panic!("{name} in {:?}", facts.functions))
}

#[test]
fn the_first_member_of_a_qt_class_is_read() {
    let facts = extract(
        r#"class Repo;
class Port {
    Q_OBJECT
public:
    virtual void save() = 0;
};
class Service : public QObject {
    Q_OBJECT
    Q_PROPERTY(int count READ count
               NOTIFY countChanged)
    QML_ELEMENT
public:
    Service(Repo& repo) : repo_(repo) {}
    Q_INVOKABLE int count() const { return 1; }
    Q_SCRIPTABLE Q_NOREPLY void quit();
public Q_SLOTS:
    void reload() { Q_EMIT countChanged(); emit countChanged(); }
Q_SIGNALS:
    void countChanged();
private slots:
    void slotDone() {}
signals:
    void done();
private:
    Q_DISABLE_COPY(Service)
    Repo& repo_;
    Q_DECLARE_PRIVATE(Service)
};
class Gadget {
    Q_GADGET
    Gadget(Repo& repo) {}
};
"#,
    );
    let types = facts.types.iter();
    let types: Vec<_> = types.map(|it| (it.name.as_str(), it.kind)).collect();
    assert_eq!(
        types,
        [
            ("Port", TypeKind::AbstractClass),
            ("Service", TypeKind::Class),
            ("Gadget", TypeKind::Class)
        ]
    );
    assert_eq!(
        functions(&facts),
        [
            ("Service", 13),
            ("count", 14),
            ("reload", 17),
            ("slotDone", 21),
            ("Gadget", 31)
        ]
    );
    assert_eq!(facts.injections.len(), 2, "{:?}", facts.injections);
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn a_macro_beside_a_declaration_is_left_out() {
    let facts = extract(
        r#"QT_BEGIN_NAMESPACE
class QTimer;
QT_END_NAMESPACE
Q_LOGGING_CATEGORY(LOG_APP, "app")
namespace shop {
Q_NAMESPACE
MYLIB_EXPORT int add(int a) { return a; }
MYLIB_EXPORT Cart* find(const Cart& a) { return nullptr; }
GLOBAL(void)
jpeg_start(int a) {}
EXTERN(int) jpeg_stop(int a);
class MYLIB_EXPORT Cart { };
}
Q_DECLARE_METATYPE(shop::Cart)
"#,
    );
    let types: Vec<_> = facts.types.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(types, ["Cart"]);
    assert_eq!(
        functions(&facts),
        [("add", 7), ("find", 8), ("jpeg_start", 9)]
    );
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn types_and_constants_in_capitals_stay() {
    let facts = extract(
        r#"HANDLE handle;
BOOL ready();
BOOL
startAll(int a) { return 1; }
BOOL START_ALL(int a) { return 1; }
DWORD const LIMIT = 1;
enum Color { RED, GREEN
};
enum class Mode {
    FAST
};
struct POINT { LONG x; LONG y; POINT(LONG a) : x(a) {} };
void run() {
    HANDLE inner = OPEN(1);
    CHECK(inner == 1);
    MAX
        + 1;
    std::vector<int> all = { RED };
}
"#,
    );
    let types: Vec<_> = facts.types.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(types, ["Color", "Mode", "POINT"]);
    assert_eq!(
        functions(&facts),
        [
            ("startAll", 3),
            ("START_ALL", 5),
            ("POINT", 12),
            ("run", 13)
        ]
    );
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn a_test_is_a_function_with_a_name_of_its_own() {
    let facts = extract(
        r#"TEST_CASE("adds a price", "[cart]") {
    SECTION("empty (cart") {
        if (a) { CHECK(b); }
    }
    SECTION("full") run();
}
TEST_CASE_METHOD(CartFixture, "with a \"fixture\"") {
}
TEMPLATE_TEST_CASE("types", "[t]", int, (std::pair<int, int>)) {}
namespace {
TEST(CartTest, AddsItems) {
    auto check = [&] { return 1; };
}
TEST_F(CartTest,
       RemovesItems)
{
}
}
BOOST_AUTO_TEST_CASE(plain, * utf::timeout(1)) {}
Scenario("lower case") {}
"#,
    );
    assert_eq!(
        functions(&facts),
        [
            ("TEST_CASE(adds a price)", 1),
            ("TEST_CASE_METHOD(CartFixture, with a \\\"fixture\\)", 7),
            ("TEMPLATE_TEST_CASE(types)", 9),
            ("TEST(CartTest, AddsItems)", 11),
            ("check", 12),
            ("TEST_F(CartTest, RemovesItems)", 14),
            ("BOOST_AUTO_TEST_CASE(plain)", 19),
            ("Scenario(lower case)", 20),
        ]
    );
    let first = function(&facts, "TEST_CASE(adds a price)");
    assert_eq!(
        (
            first.line_count,
            first.nesting_depth,
            first.cyclomatic_complexity
        ),
        (6, 1, 2)
    );
    assert_eq!(first.scope, None);
    let inner = function(&facts, "check");
    assert!(
        inner
            .scope
            .as_deref()
            .unwrap()
            .ends_with("TEST(CartTest, AddsItems)"),
        "{inner:?}"
    );
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn a_loop_macro_is_a_loop() {
    let facts = extract(
        r#"void run(const QStringList& all) {
    foreach (const QString& item, all) {
        if (item.isEmpty()) continue;
    }
    QString item;
    Q_FOREACH (item, all.mid(1, 2)) use(item);
    forever {
        switch (next()) {
        case Qt::Key_Up:
            Q_EMIT q->up();
            break;
        }
        connect(a, SIGNAL(moved(QUrl *, int)), b, SLOT(clear()));
        Q_UNUSED(item)
        QFETCH(int, count);
    }
}
"#,
    );
    let run = function(&facts, "run");
    assert_eq!((run.nesting_depth, run.cyclomatic_complexity), (2, 5));
    assert_eq!(facts.diagnostics, []);
}

/// The complexity of a function that holds only this statement.
fn complexity_with(statement: &str) -> u32 {
    let facts = extract(&format!("void run() {{\n    {statement}\n}}\n"));
    assert_eq!(facts.diagnostics, [], "{statement}");
    function(&facts, "run").cyclomatic_complexity
}

#[test]
fn a_condition_in_a_macro_is_no_declaration() {
    let conditions = [
        "CHECK_ALL(ready && isDone(x));",
        "CHECK_ALL(!ready && isDone(x));",
        "EXPECT_TRUE(a && b);",
        "EXPECT_TRUE(a && b == c);",
        "EXPECT_TRUE(a && *b);",
        "EXPECT_TRUE(shop::a && shop::b(1));",
        "EXPECT_TRUE(a and b);",
        "EXPECT_TRUE(not a or b);",
        "PJ_ASSERT_RETURN(name && count, PJ_EINVAL);",
        "EXPECT_EQ(x, a && b);",
        "CHECK(a * b || c);",
        "CHECK(a & b || c);",
        "CHECK(a * b(c || d));",
        "CHECK(a & b(c || d));",
        "CHECK(a < b && c > d);",
        "CHECK(a < b and c > d);",
        "CHECK(a < b->c || d);",
        "CHECK((a < b) && (c < d->e));",
    ];
    for condition in conditions {
        assert_eq!(complexity_with(condition), 2, "{condition}");
    }
    // These look the same as `Q_D(Shop *shop)` and `Q_D(Shop &shop)`.
    for product in ["CHECK(a * b);", "CHECK(a & b);", "CHECK(a * b, c);"] {
        assert_eq!(complexity_with(product), 1, "{product}");
    }
    // Without the macro, nothing would stand behind the `(short)`.
    assert_eq!(complexity_with("a = (short)DESCALE(b * c[0], d);"), 1);
}

#[test]
fn a_type_inside_a_condition_is_no_declaration() {
    let conditions = [
        "CHECK((int)a == 1 && b);",
        "CHECK((const char *)a && b);",
        "CHECK(int(a) == 1 && b);",
        "CHECK(unsigned{a} == 1 && b);",
        "CHECK(sizeof(int) == 4 && b);",
        "CHECK(alignof(int) == 4 && b);",
        "CHECK(sizeof a == 4 && b);",
        "CHECK(is_same<Shop, int>::value && b);",
        "CHECK((is_same<Shop, const int &>::value && b));",
        "CHECK(any_of(all, [](const Shop &shop) { return shop.a; }) && b);",
    ];
    for condition in conditions {
        assert_eq!(complexity_with(condition), 2, "{condition}");
    }
}

#[test]
fn a_declaration_in_a_macro_is_left_out() {
    let declarations = [
        "Q_D(const Shop);",
        "Q_D(const Shop *shop, a && b);",
        "Q_D(Shop *shop);",
        "Q_D(Shop &shop);",
        "Q_D(Shop const &shop);",
        "Q_D(Shop *const shop);",
        "Q_D(uint8_t *bytes);",
        "Q_D(Shop shop);",
        "Q_D(Shop shop = a && b);",
        "Q_D(std::vector<int> all);",
        "Q_D(std::map<int, Shop *> all);",
        "QFETCH(int, count);",
        "QFETCH(const QString &, name);",
        "EXPECT_THROW(run(), int);",
        "EXPECT_FATAL_FAILURE(EXPECT_THROW(run(), int), text);",
    ];
    for declaration in declarations {
        assert_eq!(complexity_with(declaration), 1, "{declaration}");
    }
}

#[test]
fn branches_of_the_preprocessor_keep_the_braces_paired() {
    let facts = extract(
        r#"void run() {
#ifdef A
    if (a) {
#else
    if (b) {
#endif
    }
}
TEST_CASE("after") {}
"#,
    );
    assert!(
        functions(&facts).contains(&("TEST_CASE(after)", 9)),
        "{:?}",
        facts.functions
    );
}

#[test]
fn a_calling_convention_is_no_part_of_the_name() {
    let facts = extract(
        "const Vector* API_CALL\nShop::add(int a) { return nullptr; }\n\
         void WINAPI ns::run(int a) {}\n\
         static HANDLE Shop::open(int a) { return 0; }\n\
         LONG Shop::close(int a) { return 0; }\n",
    );
    let found = facts.functions.iter();
    let found: Vec<_> = found
        .map(|it| (it.scope.as_deref().unwrap_or(""), it.name.as_str()))
        .collect();
    let expected = [
        ("Shop", "add"),
        ("ns", "run"),
        ("Shop", "open"),
        ("Shop", "close"),
    ];
    assert_eq!(found, expected);
}
