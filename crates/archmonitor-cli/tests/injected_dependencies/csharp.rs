use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "class Service { Service(string a, int? b, bool c, IReadOnlyList<string> d, Dictionary<string, int> e, TimeSpan f, System.Int32 g, byte[] h) {} }",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "class Service { Service(IRepo a, IEnumerable<IHandler> b, IOptions<Settings> c, Func<string> d, string e) {} }",
        collaborators: 4,
    },
    Case {
        name: "primary constructor",
        source: "class Service(IRepo a, IClock b, string c) {}",
        collaborators: 2,
    },
    Case {
        name: "fields, properties, and methods add to the constructor",
        source: "class Service { [Inject] IRepo a; [Inject] IClock B { get; set; } [Inject] string url; [Inject] void Construct(IBus c, ILog d, int retries) {} void Run(IMail e) {} Service(IDb f) {} }",
        collaborators: 5,
    },
    Case {
        name: "record parameters",
        source: "record Service(Repo A, Clock B, int C) { public Service(Repo a) : this(a, null, 0) {} }",
        collaborators: 0,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
record Order(Repo Repo);
record struct Point(int X);
enum Status { Open }
class Service {
    Service(Order a, List<Status> b, Status? c, Point d, Dictionary<Status, IHandler> e, Func<Order> f, IRepo g) {}
}
"#,
        collaborators: 3,
    },
];
