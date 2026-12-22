use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "class Service(a: String, b: Int?, c: Boolean = true, d: List<String>, e: Map<String, Int>?, f: Duration, g: ByteArray)",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "class Service(a: Repo, b: List<Handler>, c: Lazy<String>, d: Clock?, e: String)",
        collaborators: 4,
    },
    Case {
        name: "properties and functions add to the constructor",
        source: "class Service(a: Repo) {\n    @Inject lateinit var b: Clock\n    @set:Autowired var c: Bus? = null\n    var d: Log? = null\n        @Inject set\n    @Inject lateinit var url: String\n    @Inject fun connect(e: Mail, f: Db, retries: Int) {}\n    fun run(g: Job) {}\n}",
        collaborators: 6,
    },
    Case {
        name: "data class",
        source: "data class Service(val a: Repo, val b: Clock)",
        collaborators: 0,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
data class Order(val repo: Repo)
enum class Status { OPEN }
@JvmInline value class Id(val value: String)
class Service(a: Order, b: List<Status>, c: Id?, d: Map<Status, Handler>, e: Lazy<Order>, f: Repo)
"#,
        collaborators: 3,
    },
];
