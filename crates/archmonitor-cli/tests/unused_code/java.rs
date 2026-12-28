use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a method of another class with the same name is no use",
        files: &[
            (
                "src/shop/Cart.java",
                r"package shop;
class Cart {
    int total() { return 1; }
    int total(int tax) { return tax; }
}
",
            ),
            (
                "src/shop/Order.java",
                r"package shop;
class Order {
    int total() { return 2; }
    public static void main(String[] args) {
        Order order = new Order();
        System.out.println(order.total());
    }
}
",
            ),
        ],
        reported: &["shop.Cart.total()", "shop.Cart.total(int)"],
    },
    Case {
        name: "overloads are told apart by their arguments",
        files: &[(
            "src/shop/Cart.java",
            r#"package shop;
class Cart {
    void add(String name) {}
    void add(int count) {}
    void add(String name, int count) {}
    public static void main(String[] args) {
        new Cart().add("tea");
    }
}
"#,
        )],
        reported: &["shop.Cart.add(int)", "shop.Cart.add(String, int)"],
    },
    Case {
        name: "types come from fields, results, and variables",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
class Cart { void clear() {} void close() {} Order order() { return new Order(); } }
class Order { void clear() {} void close() {} void send() {} }
class Shop {
    private final Cart cart = new Cart();
    public static void main(String[] args) {
        Shop shop = new Shop();
        shop.cart.clear();
        shop.cart.order().send();
        var order = shop.cart.order();
        order.close();
    }
}
",
        )],
        reported: &["shop.Cart.close()", "shop.Order.clear()"],
    },
    Case {
        name: "a call through an interface uses each implementation",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
interface Price { int amount(); int unused(); }
class Fixed implements Price {
    public int amount() { return 1; }
    public int unused() { return 1; }
}
class Shop {
    public static void main(String[] args) {
        Price price = new Fixed();
        price.amount();
    }
}
",
        )],
        reported: &["shop.Price.unused()"],
    },
    Case {
        name: "a library may call what overrides its methods",
        files: &[(
            "src/shop/Shop.java",
            r#"package shop;
class Shop implements Runnable, java.util.Comparator<Shop> {
    public void run() {}
    public int compare(Shop one, Shop other) { return 0; }
    public String toString() { return ""; }
    private void hidden() {}
}
"#,
        )],
        reported: &["shop.Shop.hidden()"],
    },
    Case {
        name: "a method that only calls itself has no use",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
class Shop {
    int count(int n) { return n == 0 ? 0 : count(n - 1); }
}
",
        )],
        reported: &["shop.Shop.count(int)"],
    },
    Case {
        name: "references, static imports, and annotations",
        files: &[
            (
                "src/shop/Tools.java",
                r"package shop;
public class Tools {
    public static int twice(int n) { return 2 * n; }
    public static int half(int n) { return n / 2; }
    public static int third(int n) { return n / 3; }
}
",
            ),
            (
                "src/shop/Main.java",
                r"package shop;
import static shop.Tools.half;
import java.util.stream.IntStream;
class Main {
    @Bean Object made() { return null; }
    public static void main(String[] args) {
        IntStream.range(0, half(4)).map(Tools::twice);
    }
}
",
            ),
        ],
        reported: &["shop.Tools.third(int)"],
    },
    Case {
        name: "code that the grammar cannot read may use every method that it names",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
class Shop {
    void named() {}
    void unnamed() {}
}
class Broken {
    public static void main(String[] args) { broken( ; @@ shop.named(); }
}
",
        )],
        reported: &["shop.Shop.unnamed()"],
    },
    Case {
        name: "records, enums, and types inside others",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
class Shop {
    record Item(int price) { int twice() { return 2 * price(); } int half() { return 1; } }
    enum Size { BIG { int width() { return 2; } }; int width() { return 1; } }
    interface Tax { static int none() { return 0; } default int rate() { return 1; } }
    public static void main(String[] args) {
        new Item(1).twice();
        Size.BIG.width();
        Tax.none();
    }
}
",
        )],
        reported: &["shop.Shop.Item.half()", "shop.Shop.Tax.rate()"],
    },
    Case {
        name: "a lambda, a chain of generic calls, and a cast",
        files: &[(
            "src/shop/Shop.java",
            r"package shop;
import java.util.List;
class Cart { int total() { return 1; } int size() { return 1; } int weight() { return 1; } }
class Order { int total() { return 1; } int size() { return 1; } int weight() { return 1; } }
class Shop {
    static int sum(List<Cart> carts, Object other) {
        for (Cart cart : carts) cart.weight();
        return carts.stream().mapToInt(cart -> cart.total()).sum() + ((Order) other).size();
    }
    public static void main(String[] args) { sum(null, null); }
}
",
        )],
        reported: &["shop.Cart.size()", "shop.Order.weight()"],
    },
];
