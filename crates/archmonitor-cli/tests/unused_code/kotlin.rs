use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a function of another class with the same name is no use",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
class Cart { fun total() = 1 }
class Order { fun total() = 2 }
fun main() { val order = Order(); println(order.total()) }
",
        )],
        reported: &["shop.Cart.total()"],
    },
    Case {
        name: "functions with and without a type, also with one of the type before them",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
class Cart { fun add(item: Int) = item }
fun Cart.addAll(count: Int) = add(count)
fun Cart.drop(count: Int) = count
fun total() = 1
fun main() { Cart().addAll(1) }
",
        )],
        reported: &["shop.Cart.drop(Int)", "shop.total()"],
    },
    Case {
        name: "a variable that may hold nothing keeps its type",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
class Cart {
    fun clear() {}
    fun close() {}
}
class Order {
    fun clear() {}
    fun close() {}
}
fun use(cart: Cart?, order: Order) { cart?.clear(); order.close() }
fun main() { use(null, Order()) }
",
        )],
        reported: &["shop.Cart.close()", "shop.Order.clear()"],
    },
    Case {
        name: "the receiver of a lambda is not known",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
class Cart {
    fun clear() {}
    fun close() {}
}
fun main() { with(Cart()) { clear() } }
",
        )],
        reported: &["shop.Cart.close()"],
    },
    Case {
        name: "overrides and operators",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
interface Price {
    fun amount(): Int
    fun unused(): Int
}
class Fixed : Price {
    override fun amount() = 1
    override fun unused() = 1
    override fun toString() = String()
    operator fun plus(other: Fixed) = other
}
fun main() { val price: Price = Fixed(); price.amount() }
",
        )],
        reported: &["shop.Price.unused()"],
    },
    Case {
        name: "code that the grammar cannot read may use every function that it names",
        files: &[
            (
                "src/shop/Shop.kt",
                r"package shop
fun named() = 1
fun unnamed() = 1
",
            ),
            (
                "src/shop/Main.kt",
                r"package shop
fun main() { val ( = @@ named() }
",
            ),
        ],
        reported: &["shop.unnamed()"],
    },
    Case {
        name: "a function may have the name of a variable",
        files: &[(
            "src/shop/Shop.kt",
            r"package shop
class Cart {
    fun total() = 1
    fun size() = 1
}
fun main() {
    val size = 1
    val total = Cart().total()
    println(total + size)
}
",
        )],
        reported: &["shop.Cart.size()"],
    },
    Case {
        name: "a function of another package with the same name is no use",
        files: &[
            (
                "src/cart/Cart.kt",
                r##"package cart

fun size() {}

fun name() {}

fun last() {}
"##,
            ),
            (
                "src/order/Order.kt",
                r##"package order

fun size() {}

fun name() {}
"##,
            ),
            (
                "src/page/Page.kt",
                r##"package page

import order.name as orderName
import order.size
import java.util.*

fun last() {}

fun main() {
    size()
    orderName()
    last()
}
"##,
            ),
        ],
        reported: &["cart.size()", "cart.name()", "cart.last()"],
    },
    Case {
        name: "the arguments may choose the function of another package",
        files: &[
            (
                "src/order/Order.kt",
                r##"package order

fun size(a: Int) {}

fun name(a: Int) {}
"##,
            ),
            (
                "src/more/More.kt",
                r##"package more

fun name(a: Int, b: Int) {}
"##,
            ),
            (
                "src/page/Page.kt",
                r##"package page

import more.*
import order.name
import order.size

fun size(a: Int, b: Int) {}

fun main() {
    size(1)
    size(1, 2)
    name(1)
    name(1, 2)
}
"##,
            ),
        ],
        reported: &[],
    },
];
