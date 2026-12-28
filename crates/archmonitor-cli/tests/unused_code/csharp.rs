use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a method of another class with the same name is no use",
        files: &[(
            "src/Shop.cs",
            r"namespace Shop;
class Cart { public int Total() => 1; }
class Order { public int Total() => 2; }
static class Program {
    static void Main() { var order = new Order(); order.Total(); }
}
",
        )],
        reported: &["Shop.Cart.Total()"],
    },
    Case {
        name: "extension methods, overrides, and event handlers",
        files: &[(
            "src/Shop.cs",
            r"namespace Shop {
    interface IPrice { int Amount(); int Unused(); }
    class Fixed : IPrice {
        public int Amount() { return 1; }
        public int Unused() { return 1; }
        public override string ToString() { return string.Empty; }
    }
    static class Tools {
        public static void Print(this IPrice price) {}
        public static void Drop(this IPrice price) {}
        static void OnClosed(object sender) {}
        static void Main(string[] args) {
            IPrice price = new Fixed();
            price.Amount();
            price.Print();
            Console.CancelKeyPress += OnClosed;
        }
    }
}
",
        )],
        reported: &["Shop.IPrice.Unused()", "Shop.Tools.Drop(IPrice)"],
    },
    Case {
        name: "a type of a library may call methods of the classes under it",
        files: &[(
            "src/Shop.cs",
            r"namespace Shop;
class Window : Form { public void Shown() {} }
class Cart { public void Shown() {} }
",
        )],
        reported: &["Shop.Cart.Shown()"],
    },
    Case {
        name: "parts of a class, names in text, and static imports",
        files: &[
            (
                "src/Cart.cs",
                r#"namespace Shop;
partial class Cart {
    [JsonConstructor] public void Made() {}
    void Named() {}
    void Unused() {}
}
"#,
            ),
            (
                "src/Program.cs",
                r#"using static Shop.Tools;
namespace Shop;
partial class Cart { public void Run() { nameof(Named); } }
static class Tools { public static int Twice(int n) => 2 * n; public static int Half(int n) => n; }
static class Program { static void Main() { new Cart().Run(); Twice(1); } }
"#,
            ),
        ],
        reported: &["Shop.Cart.Unused()", "Shop.Tools.Half(int)"],
    },
];
