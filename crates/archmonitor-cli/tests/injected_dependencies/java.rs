use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "class Service { Service(String a, int b, Boolean c, List<String> d, java.util.Map<String, Integer> e, Duration f, long... g) {} }",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "class Service { Service(Repo a, List<Handler> b, Supplier<String> c, @Nullable Clock d, String e) {} }",
        collaborators: 4,
    },
    Case {
        name: "fields add to the constructor",
        source: "class Service { @Inject Repo a; @Autowired Clock b; @Resource Mailer c; @Inject String url; Log d; Service(Bus e) {} }",
        collaborators: 4,
    },
    Case {
        name: "setters and other methods",
        source: "class Service { @Autowired void setRepo(Repo a) {} @Inject void connect(Clock b, Bus c, int retries) {} void run(Log d) {} }",
        collaborators: 3,
    },
    Case {
        name: "@RequiredArgsConstructor",
        source: "@RequiredArgsConstructor class Service { private final Repo a; private final Clock b, c; @NonNull Bus d; private final String url; private final Log e = new Log(); private static final Log F; private Mailer g; }",
        collaborators: 4,
    },
    Case {
        name: "@AllArgsConstructor",
        source: "@lombok.AllArgsConstructor(access = AccessLevel.PRIVATE) class Service { private final Repo a; private Clock b; private Bus c = null; private int retries; private final Log d = new Log(); static Log e; }",
        collaborators: 3,
    },
    Case {
        name: "@Data describes data",
        source: "@Data @AllArgsConstructor class Service { private final Repo a; private final Clock b; }",
        collaborators: 0,
    },
    Case {
        name: "record components",
        source: "record Service(Repo a, Clock b, int c) { Service { } Service(Repo a) { this(a, null, 0); } }",
        collaborators: 0,
    },
    Case {
        name: "enum constructor",
        source: r#"enum Service { ONE(new Repo()); Service(Repo a) {} }"#,
        collaborators: 0,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
record Order(Repo repo) {}
enum Status { OPEN }
@Value class Money { int amount; }
class Service {
    @Inject Status unused;
    Service(Order a, List<Status> b, Map<Status, app.Order> c, Money d, Map<Status, Handler> e, Supplier<Order> f, Repo g) {}
}
"#,
        collaborators: 3,
    },
    Case {
        name: "a record that shares its name with a class",
        source: r#"record Order() {} class Shop { class Order {} } class Service { Service(Order a) {} }"#,
        collaborators: 1,
    },
];
