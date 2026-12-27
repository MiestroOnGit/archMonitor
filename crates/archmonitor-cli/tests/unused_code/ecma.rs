use super::Case;

pub(crate) const TYPESCRIPT: &[Case] = &[
    Case {
        name: "a method of another class with the same name is no use",
        files: &[
            (
                "src/cart.ts",
                "export class Cart { total() { return 1; } }\nexport class Order { total() { return 2; } }\n",
            ),
            (
                "src/main.ts",
                "import { Cart, Order } from './cart';\nfunction print(order: Order) { return order.total(); }\nprint(new Order());\nnew Cart();\n",
            ),
        ],
        reported: &["Cart.total"],
    },
    Case {
        name: "an import is no use, and an unknown value may be of any type",
        files: &[
            (
                "src/tools.ts",
                "export function used() {}\nexport const unused = () => 1;\nexport class Cart { clear() {} close() {} }\n",
            ),
            (
                "src/main.ts",
                "import { used, unused } from './tools';\nused();\nexport function start(value: any) { value.clear(); }\nstart(1);\n",
            ),
        ],
        reported: &["unused", "Cart.close"],
    },
    Case {
        name: "a method may stand for one of an interface that its class does not name",
        files: &[(
            "src/main.ts",
            "interface Price { amount(): number }\nclass Fixed { amount() { return 1; } other() { return 1; } }\nfunction print(price: Price) { price.amount(); }\nprint(new Fixed());\n",
        )],
        reported: &["Fixed.other"],
    },
    Case {
        name: "a parameter in a type of a function is no variable",
        files: &[(
            "src/main.ts",
            "class Base { start() {} stop() {} }\nfunction extend(base: (_super: any) => Base) { return base; }\nfunction _super() {}\nextend(_super as any);\nnew Base().start();\n",
        )],
        reported: &["Base.stop"],
    },
    Case {
        name: "a template and a decorator may use what the code does not",
        files: &[(
            "src/main.ts",
            "@Component({ template: '<a (click)=\"open()\">' })\nexport class Shop { open() {} }\n@Injectable()\nexport class Cart { unused() {} }\nnew Shop(); new Cart();\n",
        )],
        reported: &["Cart.unused"],
    },
    Case {
        name: "a function of another module with the same name is no use",
        files: &[
            (
"src/cart.ts",
 r##"export function size() {}
export function name() {}
"##,
),
            (
"src/order.ts",
 r##"export function size() {}
export function name() {}
"##,
),
            (
"src/page.ts",
 r##"import * as order from './order';
import { name as orderName } from './order.js';
order.size();
orderName();
"##,
),
        ],
        reported: &["size", "name"],
    },
    Case {
        name: "a module may have the function of another one",
        files: &[
            (
"src/cart/parts.ts",
 r##"export function size() {}
export function name() {}
export function first() {}
export function last() {}
"##,
),
            (
"src/cart/index.ts",
 r##"import { first } from './parts';
export { size } from './parts';
export * from './more';
export { first };
export { rest as last };
function rest() {}
"##,
),
            (
"src/cart/more.ts",
 r##"export { name } from './parts';
"##,
),
            (
"src/order.ts",
 r##"export function size() {}
"##,
),
            (
"src/page.ts",
 r##"import { size, name, first, last } from './cart';
size(); name(); first(); last();
"##,
),
        ],
        reported: &[],
    },
];

pub(crate) const JAVASCRIPT: &[Case] = &[
    Case {
        name: "a constant keeps the type of its value",
        files: &[(
            "src/main.js",
            "class Cart { total() { return 1; } }\nclass Order { total() { return 2; } }\nconst order = new Order();\norder.total();\nnew Cart();\n",
        )],
        reported: &["Cart.total"],
    },
    Case {
        name: "a module may export a function in several ways",
        files: &[
            (
                "src/tools.js",
                "function used() {}\nfunction unused() {}\nmodule.exports = { used, unused };\n",
            ),
            (
                "src/main.js",
                "const tools = require('./tools');\ntools.used();\n",
            ),
        ],
        reported: &["unused"],
    },
];
