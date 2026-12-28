use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "each language uses the functions of the other",
        files: &[
            (
                "src/shop/Cart.java",
                r"package shop;
public class Cart {
    public int getSize() { return 1; }
    public int getWeight() { return 1; }
    public void clear() {}
    public void close() {}
    static void start() { ShopKt.open(new Cart()); }
    public static void main(String[] args) { start(); }
}
",
            ),
            (
                "src/shop/Shop.kt",
                r"package shop
fun open(cart: Cart) { println(cart.size); cart.clear() }
fun shut(cart: Cart) {}
",
            ),
        ],
        reported: &[
            "shop.Cart.getWeight()",
            "shop.Cart.close()",
            "shop.shut(Cart)",
        ],
    },
    Case {
        name: "a class in one language implements an interface of the other",
        files: &[
            (
                "src/shop/Price.java",
                r"package shop;
public interface Price { int amount(); }
",
            ),
            (
                "src/shop/Fixed.kt",
                r"package shop
class Fixed : Price { override fun amount() = 1 }
",
            ),
            (
                "src/shop/Main.java",
                r"package shop;
class Main { public static void main(String[] args) { Price price = null; price.amount(); } }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "Kotlin imports a function of a Java class",
        files: &[
            (
                "src/shop/Sizes.java",
                r##"package shop;

public class Sizes {
    public static int size() { return 1; }

    public static int name() { return 1; }
}
"##,
            ),
            (
                "src/page/Page.kt",
                r##"package page

import shop.Sizes.size
import shop.Sizes

fun main() {
    size()
    Sizes.name()
}
"##,
            ),
        ],
        reported: &[],
    },
];
