use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain __init__ parameters",
        source: r#"
class Service:
    def __init__(self, a: str, b: int | None = None, c: t.Optional[bool] = None, d: "list[str]" = (),
                 e: dict[str, float] = {}, f: Literal["on", "off"] = "on", g: Annotated[str, Header(x, y)] = "",
                 h: datetime.timedelta = None, i=3, j="x", k=False, l=-1.5, *m: str, **n: int): ...
"#,
        collaborators: 0,
    },
    Case {
        name: "__init__ collaborators",
        source: r#"
class Service:
    def __init__(self, a, b=None, c: Repo = None, d: "Clock" = None, e: Optional["Bus"] = None,
                 f: list[Handler] = (), g: Callable[[str], int] = len, h: Any = None,
                 i: Annotated[Mail, Depends(mail)] = None, name: str = "x"): ...
"#,
        collaborators: 9,
    },
    Case {
        name: "@dataclass fields",
        source: r#"
from dataclasses import dataclass, field, KW_ONLY
@dataclass(frozen=True)
class Service:
    a: Repo
    b: "Clock"
    _: KW_ONLY
    c: list[Handler] = field(default_factory=list)
    d: InitVar[Bus] = None
    name: str = "x"
    tags: list[str] = field(default_factory=list)
    shared: ClassVar[Log] = Log()
    cache: Cache = field(init=False)
    plain = Repo()
    def run(self, job: Job): ...
"#,
        collaborators: 4,
    },
    Case {
        name: "@dataclass through a module alias",
        source: "import dataclasses as dc\n@dc.dataclass\nclass Service:\n    a: Repo\n",
        collaborators: 1,
    },
    Case {
        name: "data-only dataclass",
        source: "@dataclass\nclass Service:\n    a: int\n    b: str | None = None\n    c: datetime = None\n    d: Decimal = 0\n",
        collaborators: 0,
    },
    Case {
        name: "dataclass without a generated __init__",
        source: "@dataclass(init=False)\nclass Service:\n    a: Repo\n    b: Clock\n",
        collaborators: 0,
    },
    Case {
        name: "dataclass with its own __init__",
        source: "@dataclass\nclass Service:\n    a: Repo\n    b: Clock\n    def __init__(self, c: Bus): ...\n",
        collaborators: 1,
    },
    Case {
        name: "annotations of an ordinary class",
        source: "class Service:\n    a: Repo\n    b: Clock\n",
        collaborators: 0,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
class Mode(str, Enum):
    ON = "on"
@dataclass
class Point:
    x: int
    mode: Mode
    next: Optional["Point"] = None
    def __post_init__(self): ...
    @classmethod
    def parse(cls, text): ...
@dataclass
class Mailer:
    host: str
    def send(self): ...
@dataclass
class Bundle:
    deps: Deps
@dataclass
class Deps:
    repo: Repo
class Service:
    def __init__(self, a: Mode, b: Point, c: Optional["Point"], d: dict[Mode, Point], e: Mailer, f: Deps, g: Bundle, h: Repo, mode): ...
"#,
        collaborators: 5,
    },
    Case {
        name: "@dataclass fields that carry data",
        source: r#"
@dataclass
class Address:
    city: str
class Country(Enum):
    NL = 1
@dataclass
class Service:
    a: Address
    b: list[Country]
    c: Repo
"#,
        collaborators: 1,
    },
];
