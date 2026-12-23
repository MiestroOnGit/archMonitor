use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "abstract record",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public abstract record Event(int Id);
",
        )],
        reported: &["Event"],
    },
    Case {
        name: "interface only on abstract record",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public interface IEvent { }
public abstract record Event : IEvent;
",
        )],
        reported: &["Event", "IEvent"],
    },
    Case {
        name: "generic arity: abstract Option / Option<T>",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public abstract class Option { }
public class Option<T> : Option { }
",
        )],
        reported: &[],
    },
    Case {
        name: "generic arity: IRepo / IRepo<T>",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public interface IRepo { }
public interface IRepo<T> : IRepo { }
public class Repo : IRepo<int> { }
",
        )],
        reported: &[],
    },
    Case {
        name: "abstract on one partial only",
        min: 1,
        files: &[
            (
                "src/a/A.cs",
                r"namespace A;
public partial class Base { }
public class Impl : Base { }
",
            ),
            (
                "src/a/B.cs",
                r"namespace A;
public abstract partial class Base { }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "abstract on later partial, lonely",
        min: 1,
        files: &[
            (
                "src/a/A.cs",
                r"namespace A;
public partial class Base { }
",
            ),
            (
                "src/a/B.cs",
                r"namespace A;
public abstract partial class Base { }
",
            ),
        ],
        reported: &["Base"],
    },
    Case {
        name: "[ComImport] interface",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r#"namespace A;
using System.Runtime.InteropServices;
[ComImport, Guid("0")]
public interface IShellLink { void X(); }
"#,
        )],
        reported: &[],
    },
    Case {
        name: "attribute class, delegate, static class",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public sealed class AuditedAttribute : System.Attribute { }
public delegate int Fn(int x);
public static class Util { }
",
        )],
        reported: &[],
    },
    Case {
        name: "struct, record struct implementors",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public interface P { }
public interface Q { }
public struct S : P { }
public record struct R(int X) : Q;
",
        )],
        reported: &[],
    },
    Case {
        name: "nested in a generic type",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public class Outer<T> { public interface IIn { } }
public class C : Outer<int>.IIn { }
public interface IG { }
public class D : global::A.IG { }
",
        )],
        reported: &[],
    },
    Case {
        name: "lonely generic beside implemented plain",
        min: 1,
        files: &[(
            "src/a/A.cs",
            r"namespace A;
public interface IH { }
public interface IH<T> { }
public interface IH<T, U> { }
public class C : IH { }
public class D<T> : IH<T, int> { }
",
        )],
        reported: &["IH"],
    },
    Case {
        name: "alias of a generic type",
        min: 1,
        files: &[
            (
                "src/a/A.cs",
                r"namespace A;
public interface IR<T> { }
",
            ),
            (
                "src/a/B.cs",
                r"using Ids = A.IR<int>;
namespace B;
public class C : Ids { }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "base types in an enclosing namespace",
        min: 1,
        files: &[
            (
                "src/Shop/IRepository.cs",
                r"namespace Shop;
public interface IRepository { void Save(); }
public interface IRepository<T> { void Save(T item); }
public abstract record Event(string Id);
",
            ),
            (
                "src/Shop/Orders/OrderRepository.cs",
                r"namespace Shop.Orders;
public class OrderRepository : IRepository { public void Save() { } }
public class TypedRepository : IRepository<string> { public void Save(string item) { } }
public record OrderPlaced(string Id) : Event(Id);
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "using and base type that start at an enclosing namespace",
        min: 1,
        files: &[
            (
                "src/Shop/Api/IPort.cs",
                r"namespace Shop.Api
{
    public interface IPort { }
    public class Outer { public abstract class Tool { } }
}
",
            ),
            (
                "src/Shop/Web/W.cs",
                r"namespace Shop
{
    namespace Web
    {
        using Api;
        public class W : Outer.Tool { }
        public class V : Api.IPort { }
    }
}
",
            ),
        ],
        reported: &[],
    },
];
