use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "protocol matched structurally",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from typing import Protocol
class Reader(Protocol):
    def read(self) -> str: ...
class File:
    def read(self) -> str:
        return ''
",
        )],
        reported: &[],
    },
    Case {
        name: "callback protocol (__call__)",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from typing import Protocol
class Hook(Protocol):
    def __call__(self, x: int) -> int: ...
def h(x): return x
",
        )],
        reported: &[],
    },
    Case {
        name: "dataclass subclass without methods",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC
from dataclasses import dataclass
class Event(ABC):
    pass
@dataclass
class Created(Event):
    id: int
",
        )],
        reported: &[],
    },
    Case {
        name: "empty subclass inherits full implementation",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @abstractmethod
    def x(self): ...
class C(P):
    def x(self): return 1
class D(C):
    pass
",
        )],
        reported: &[],
    },
    Case {
        name: "protocol -> ABC -> concrete",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
from typing import Protocol
class P(Protocol):
    def x(self): ...
class B(P, ABC):
    @abstractmethod
    def y(self): ...
class C(B):
    def x(self): return 1
    def y(self): return 1
",
        )],
        reported: &[],
    },
    Case {
        name: "ABC.register virtual subclass",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @abstractmethod
    def x(self): ...
class C:
    def x(self): return 1
P.register(C)
@P.register
class D: pass
",
        )],
        reported: &[],
    },
    Case {
        name: "ordinary lonely ABC",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @abstractmethod
    def x(self): ...
",
        )],
        reported: &["P"],
    },
    Case {
        name: "TypedDict, NamedTuple, Enum, PEP 695",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
from enum import Enum
from typing import NamedTuple, TypedDict
class A(TypedDict):
    x: int
class B(NamedTuple):
    x: int
class E(Enum):
    X = 1
class R[T](ABC):
    @abstractmethod
    def x(self): ...
class S(R[int]):
    def x(self): return 1
",
        )],
        reported: &[],
    },
    Case {
        name: "data protocol, property protocol",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from typing import Protocol
class P(Protocol):
    name: str
class Q(Protocol):
    @property
    def name(self) -> str: ...
",
        )],
        reported: &[],
    },
    Case {
        name: "partial structural match",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from typing import Protocol
class P(Protocol):
    def a(self): ...
    def b(self): ...
class C:
    def a(self): pass
",
        )],
        reported: &["P"],
    },
    Case {
        name: "subclass misses an abstract method",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @abstractmethod
    def a(self): ...
    @abstractmethod
    def b(self): ...
class C(P):
    def a(self): pass
",
        )],
        reported: &["C", "P"],
    },
    Case {
        name: "abstract property met by attribute",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @property
    @abstractmethod
    def name(self): ...
class C(P):
    name = 'c'
",
        )],
        reported: &[],
    },
    Case {
        name: "classes that name each other",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC
class A(B): pass
class B(A): pass
class P(ABC): pass
class C(P): pass
",
        )],
        reported: &[],
    },
    Case {
        name: "one protocol per version",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"import sys
from typing import Protocol
if sys.version_info > (3, 12):
    class P(Protocol):
        def x(self): ...
else:
    class P(Protocol):
        def x(self): ...
class C(P):
    def x(self): return 1
",
        )],
        reported: &[],
    },
    Case {
        name: "network protocols and metaclasses",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"import asyncio
from abc import ABCMeta
from asyncio import Protocol
class A(asyncio.Protocol):
    def data_received(self, data): ...
class B(Protocol):
    def data_received(self, data): ...
class Meta(ABCMeta):
    def x(cls): ...
",
        )],
        reported: &[],
    },
    Case {
        name: "a class of the project called Protocol",
        min: 1,
        files: &[
            (
                "src/a/wire.py",
                r"class Protocol:
    def send(self): ...
",
            ),
            (
                "src/a/a.py",
                r"from wire import Protocol
class Http(Protocol):
    def send(self): return 1
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "aliased and re-exported Protocol",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"import typing as t
from .compat import Protocol
class A(t.Protocol):
    def x(self): ...
class B(Protocol):
    def y(self): ...
",
        )],
        reported: &["A", "B"],
    },
    Case {
        name: "names assigned in pairs and chains",
        min: 1,
        files: &[(
            "src/a/a.py",
            r"from abc import ABC, abstractmethod
class P(ABC):
    @abstractmethod
    def a(self): ...
    @abstractmethod
    def b(self): ...
class C(P):
    a, b = make()
class D(P):
    a = b = None
",
        )],
        reported: &[],
    },
];
