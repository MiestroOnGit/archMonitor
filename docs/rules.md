# Rules

Rules read the merged architecture graph, the resolved policy for the subject, and source locations. They evaluate the same way in every language.

Each rule has `severity: error|warn|off` and optional path excludes. If a rule omits severity, it inherits the top-level severity. The default top-level severity is `warn`.

`archmonitor rules` lists the built-in rule ids.

## SCIP and the architecture graph

With [SCIP indexes](configuration.md#scip-indexes), eight rules can use the declaration behind a name even when `no_unused_code` is off.

- `no_package_cycles`, `forbidden_dependencies`, `max_package_fan_out`, `package_dependency_direction`, `no_internal_imports` and `no_production_depends_on_test` use the file an import names. If `orders` imports `common` and `common` re-exports a type from `api`, a ban on `orders` importing `api` needs `indirect: true`.
- `min_interface_implementations` can count a class that implements a contract under another name. An override of a method adds no class.
- `max_injected_dependencies` can recognize a data type behind an alias. Two parameters of the same service type still count twice.

| Language | What an index can resolve |
| --- | --- |
| TypeScript | Module files, package self-references, workspace imports, aliases of contracts and nested data types |
| JavaScript | Module files, package self-references and workspace imports. Untyped parameters and JSDoc without type occurrences still count. |
| Java, Kotlin | Import owners, supertypes and injected types, including peers in a joint JVM index |
| C# | Type aliases, static imports, partial types, supertypes and injected types. Namespace imports still name packages. |
| Python | Individual module names, ABC registrations, base classes and quoted data annotations |
| Go | Package imports across multiple files, implementations and constructor parameters. A package import names no single file. |
| Rust | Direct module paths and simple type aliases in explicit implementations and constructors |
| C | Included project headers |
| C++ | Included project headers, aliased bases and out-of-line constructors |

The index must point from the original token to a declaration in the checked files. A missing or conflicting link leaves the source result in place. Vue and Svelte scripts can use links where the original byte ranges survive extraction. Generated tokens use the source result.

## Rules

### `min_interface_implementations`

Each interface or abstract contract must have at least N concrete implementations.

Counted contracts:

- Java: interfaces and abstract classes, but not `@interface` annotation types, which the compiler supplies, or a `@FunctionalInterface`, which lambdas implement
- C#: interfaces, abstract classes, and abstract records, but not a `[ComImport]` interface, which COM implements
- Go: interfaces with methods, but not type constraints
- Kotlin: interfaces, abstract classes, and sealed classes, but not a `fun interface`, which lambdas implement, or an `external` type, which describes JavaScript. An `expect` type and its `actual` types count as one.
- TypeScript: abstract classes and interfaces with a method, but not in a `.d.ts` file or behind `declare`. An interface with only properties describes data.
- Python: `ABC` and `Protocol`, but not a `Protocol` without methods or with only `__call__`
- C++: abstract classes
- Rust: traits, but not one with a blanket `impl<T> Port for T` or one that a macro implements, because the number of implementers is open

What counts as an implementation:

- A Rust `impl` or Python `register` for a library type counts, and so does a TypeScript object literal with a declared type, such as `const store: Store = { … }`.
- A Python class implements a `Protocol` when it has all its methods by name, with or without the base.
- A Rust `impl` that only forwards, such as `impl<T: Port> Port for Box<T>`, does not count.
- An implementer that the source does not show is not counted: a proxy or generated class (Spring Data, Retrofit, MapStruct), or code that uses a library from outside. Put `archmonitor:ignore min_interface_implementations -- reason` above such an interface, or exclude its path.

Plain JavaScript and C have no contracts, so this rule never reports anything for them.

`init` default: `min: 1`.

### `max_package_width`

A package or directory may have at most N immediate children. Children are subpackages plus source modules. When a Java or Kotlin package or a C# namespace lies in several directories, the one with the most files counts.

`init` default: `20`.

### `max_package_depth`

A package may be nested at most N levels deep. Depth is the number of packages above the package. The topmost package has depth 0. That is the first part of the name in Java, C#, and Kotlin, the crate in Rust, and the project directory in the other languages, so there `src` has depth 1.

`init` default: `8`.

### `max_injected_dependencies`

Constructor or initializer injection sites may take at most N collaborators.

Counted sites:

- Java constructors, and `@Inject`, `@Autowired`, or `@Resource` fields, setters, and other methods. The constructors of Lombok's `@RequiredArgsConstructor` and `@AllArgsConstructor` count, too.
- C# constructors, primary constructors, and `[Inject]` fields, properties, and methods
- Go `New…` functions. Slices, maps, functions, and variadic options are not counted.
- Kotlin constructors, and `@Inject`, `@Autowired`, or `@Resource` properties and functions. Parameters that are functions are not counted.
- TypeScript constructors, `@Inject()` properties, and fields such as `store = inject(Store)`
- JavaScript constructors
- Python `__init__`, also when `@dataclass` generates it
- C++ constructors
- Rust `new` / `from_*` constructors

Only a dependency on something that can act as a service counts. In every language, these are not counted:

- strings, numbers, booleans, and times such as `Duration`
- types of the project that carry data: enums, records, data classes, and the like
- arrays, collections, and optionals of these. `List<String>` and `List<Order>` with a record `Order` are not counted, and `List<Handler>` counts as one, except in Go, where slices and maps are never counted.

A record, a Kotlin data class, or a Java enum is no service itself, so its constructor is not counted. A Python `@dataclass` is counted, because services use it, too.

What carries data depends on the language:

- Java: records, enums, and classes with Lombok's `@Data` or `@Value`
- C#: records and enums
- Kotlin: `data`, `value`, `enum`, and `annotation` classes
- TypeScript: enums, and interfaces and type aliases that hold nothing but data
- Python: subclasses of `Enum`, `NamedTuple`, and `TypedDict`, and a `@dataclass` that holds nothing but data and has no methods of its own
- C++: enums
- Rust: enums whose variants hold nothing but data
- Go: types such as `type Level int`

Other classes and structs count, because their declaration does not tell. So does a type that shares its simple name with one that is not data. A Java record in Kotlin code or a Kotlin data class in Java code counts unless a joint index identifies the data declaration.

A JavaScript, TypeScript, or Python parameter without a type may be anything, so it counts. It does not when its default value is a string, a number, or a boolean, as in `retries=3`. A destructured object counts as one. Python's `*args` and `**kwargs` count as one each.

Ordinary Rust struct fields are outside this count. Injected fields and methods count toward the same budget as constructor parameters.

`init` default: `8`.

### `package_dependency_direction`

Named layers or packages may depend only in the configured direction. The rule accepts ordered `layers` and explicit `may_depend_on` lists. Rust `mod` declarations do not count, and libraries are not checked.

`init` leaves this rule commented until layers are named. If both lists are empty, the rule does nothing.

```yaml
package_dependency_direction:
  severity: error
  layers: [api, domain, infrastructure]
```

`layers` are ordered from highest to lowest. A package may depend on its own layer or on a later one: here `api` may use `domain` and `infrastructure`, and `domain` may not use `api`. A package that matches no layer is allowed.

```yaml
package_dependency_direction:
  may_depend_on:
    api: [domain]
    domain: []
    infrastructure: [domain]
```

With `may_depend_on`, a package that matches a key may depend only on the listed targets. Any other project package is rejected, even one that no key names. Packages that match the same key may use each other. If a package matches a key, `layers` does not apply to it.

A layer, a key, or a target is a name or a path:

- A one-word name such as `domain` matches a package when any part of its name or path is `domain`, so it covers `com.example.domain.order`.
- A path such as `src/domain` matches the package in that directory and every package below it. The path may start at any directory, so `domain/order` covers `src/domain/order` and what is below it.
- A longer name with dots or `::`, such as `com.example.domain`, matches only that package, not the packages inside it.
- Globs do not work here. A layer or a key that matches no package gets a note.

When several match a package, the longest one wins. With the layers `src/api` and `src/api/web`, the packages below `src/api/web` are in the second one.

Imports in [test code](#no_production_depends_on_test) are skipped. Set `skip_tests: false` to check them, too.

### `no_package_cycles`

Package dependency cycles fail the rule. `init` enables this rule.

The finding follows real dependencies from one package back to itself and lists the import behind each step. When more packages are tangled together, it reports the shortest cycle and says how many packages are involved.

Unresolved and external targets are skipped. Unresolved ones are counted in the report. Imports in [test code](#no_production_depends_on_test) do not count.

Imports that only serve type checks can be part of a cycle, although they are gone at run time. Set `skip_type_imports` to ignore them:

```yaml
no_package_cycles:
  skip_type_imports: true
```

These are `import type`, `import { type X }`, and `export type` in TypeScript, and imports under `if TYPE_CHECKING:` in Python. An import inside a Python function still runs, so it always counts.

### `max_package_fan_out`

A package may depend on at most N other project packages. Imports in [test code](#no_production_depends_on_test) do not count, and neither do imports in files that the `exclude` of the rule names. In Rust, `mod child;` counts as a dependency on the child module.

`init` default: `12`. The rule starts commented out.

### `no_internal_imports`

Other packages may depend only on a package’s public entry points. Internal modules stay inside the package.

The parent of an internal package may import it: `api` may import `api/internal`, but `app` and `api/web` may not. Packages inside one internal package may import each other, as `api/internal/a` and `api/internal/b`. Two settings close internal packages to both:

```yaml
no_internal_imports:
  allow_parent: false
  allow_within: false
```

Go also opens `x/internal` to everything below `x`, whatever these settings say.

This is architectural encapsulation. Language visibility already enforced by compilers stays out of scope.

### `no_nested_types`

Types may not be declared inside another type or function. Nested modules in Rust are packages.

What counts as nested:

- Java: member, inner, local, and anonymous classes; nested interfaces, enums, records, and annotation types
- C#: nested classes, interfaces, structs, records, and enums
- Go: types inside a function
- Kotlin: nested, inner, local, and anonymous types. A companion object is not a type of its own.
- TypeScript/JavaScript: classes, interfaces, or enums declared inside another class, namespace, or function
- Python: classes declared inside another class or function
- C: nested structs, unions, and enums, and types inside a function
- C++: nested classes, structs, unions, and enums, and types inside a function
- Rust: types declared inside another type, function, or impl block

```yaml
no_nested_types:
  severity: error
  allow_static_nested: false
  exclude: ["**/*Test.java", "**/*Builder*"]
```

`allow_static_nested` can permit Java, C#, Kotlin, C, and C++ static nested types used as namespaced helpers. Nested C# types count as static nested unless they appear inside a function. `init` leaves this rule off.

### `no_production_depends_on_test`

Production packages may not depend on test packages.

A path is a test path when a directory is `test`, `tests`, `__tests__`, or `__mocks__`, when a .NET project directory ends with `.Test`, `.Tests`, `.UnitTests`, or `.IntegrationTests`, or when the file name follows the habit of its language: `*.test.ts` and `*.spec.ts` in TypeScript and JavaScript; `test_*.py`, `*_test.py`, and `conftest.py` in Python; `*Test`, `*Tests`, `*TestCase`, and `Test*` in Java, Kotlin, and C#; and `*_test` in every language. Gradle source sets such as `src/integrationTest` count, too. `*IT.java`, `src/testFixtures`, and a Python `tests.py` are not recognized.

In Rust, code that only a test build compiles is test code as well: an item under `#[cfg(test)]`, `#[cfg(all(test, …))]`, or `#[test]`, and every file below a `mod` with such an attribute. `#[cfg(any(test, feature = "mocks"))]` is production code, because other builds compile it, too.

`test_paths` replaces the built-in names with your own globs. The other rules that skip test code use the same setting, even when this rule is off:

```yaml
no_production_depends_on_test:
  enabled: false
  test_paths: ["qa/**", "check_*.py"]
```

### `forbidden_dependencies`

Configured `{from, to}` package pairs and `{from, external}` library pairs are rejected.

```yaml
forbidden_dependencies:
  forbidden:
    - from: domain
      to: infrastructure
    - from: domain
      external: org.springframework
```

A plain name such as `domain` covers every package with that name and the packages inside it: `com.example.domain`, `com.example.domain.order`, `src/domain`, and `app::domain`. A glob must match the whole name, so `**/domain` leaves out the packages inside. Write `**/domain/**` to cover `domain` and everything in it. A `*` also matches across dots and slashes.

`external` covers the library and everything inside it. Either spelling works for Rust crates (`async-trait` or `async_trait`) and Node built-ins (`fs` or `node:fs`). Globs work too, such as `@angular/*`. In Java, C#, and Kotlin, only `import` and `using` lines count as library use.

`indirect: true` also reports a package that reaches the other one, or the library, through the rest of the project:

```yaml
forbidden_dependencies:
  forbidden:
    - from: domain
      to: infrastructure
      indirect: true
```

The report lists the import behind each step:

```text
warn forbidden_dependencies src/domain/order.py:3 package src/domain: package src/domain is forbidden from reaching package src/infrastructure through other packages (domain -> infrastructure)
  at src/domain/order.py:3 src/domain depends on src/shared (shared.store)
  at src/shared/store.py:1 src/shared depends on src/infrastructure (infrastructure.sql)
```

Each pair of packages gets one finding, with the shortest path. It stands at the first import. An ignore comment on any import of the path accepts the paths through that import, and another way is still reported. It does so for every pair and every package whose path goes through it, and for paths that come later. That includes a comment that was written for a direct dependency. So put it on the first import to accept the path of one package only. A path ends at the next package that `from` covers, because that one gets its own finding. It does not go through a file or directory that `exclude` names. A direct dependency is a finding of its own beside it. What a library itself depends on is not read.

A path goes from file to file. In Java, Kotlin, C#, and Go, the files of a package use each other without an import, so there a path goes from package to package and can include one that no code uses. In C and C++, a path that enters `store.h` goes on from `store.c` too, in the same directory or where a library keeps its sources, such as `src` beside `include`, `Src` beside `Inc`, or `Private` beside `Public`. A header that a file of another name implements ends the path. In Python, importing `shared.text` also runs `shared/__init__.py`. Try it on one pair first. In a project whose packages are closely connected, most of them reach most others.

Imports in [test code](#no_production_depends_on_test) are skipped. Set `skip_tests: false` to check them, too, for example to ban a test library:

```yaml
forbidden_dependencies:
  skip_tests: false
  forbidden:
    - from: "**"
      external: org.mockito
```

### `no_duplicate_code`

A block of at least `min_tokens` tokens may not appear more than once. A token is a name, a literal, a keyword, or a symbol. In most languages, 100 of them are 10 to 30 lines.

```yaml
no_duplicate_code:
  min_tokens: 100
  ignore_names: false
```

```text
warn no_duplicate_code src/orders/export.py:12 24 line(s) with 131 tokens are also in src/refunds/export.py
  at src/refunds/export.py:40 to line 66
```

Comments, blank lines, and line breaks do not count, and neither do imports. Only files of the same language are compared. A finding names a block and lists all copies of it, also those that hold only a part of it. The largest blocks come first. Code that shares nothing with a block is in another finding. Copies that differ by a small edit in the middle are one finding too, and the tokens of the edit do not count. The finding stands at the largest copy that is in no larger finding. An ignore comment at any of the copies accepts the whole finding, also when there are more copies later, and also the code of it that the file with the comment does not hold. With more than two copies, the message adds up the tokens of the others. It names ten files at most, and the lines below it list every copy.

`ignore_names: true` also finds copies with other names and values, because it takes all names for the same one and all literals too. It reports more code that only looks alike. Lists of similar statements do not count.

Where an override or a nested config sets another `min_tokens`, a block counts if it is long enough for one of its files. It is an error if one of those files asks for errors. `ignore_names` applies among the files that set it.

In a baseline, a block goes by the files of its copies and by fingerprints of its code in each of them. One copy less is not a new finding, and one more is, in the same file too. Code that was there before may also be in other findings once a copy is gone, or fall into two. A changed version beside the accepted code is a new finding, and so is other code beside it. The recorded value is the number of tokens in all copies but the one that the finding names.

[Test code](#no_production_depends_on_test) is skipped, and so are `#[cfg(test)]` modules in Rust, in the same file or in their own. Set `skip_tests: false` to check it, too. Long tables of numbers do not count as code. Use `exclude` for generated and copied library code.

`min_tokens` must be at least 20. An external plugin reports no tokens, so the check skips its files and says so in a note.

This rule takes more time and memory than the others: see [Cost](#cost).

`init` default: `min_tokens: 100`. The rule starts commented out.

### `no_unused_code`

A function or method may not be without a use in the project.

```yaml
no_unused_code:
  entry_points: ["shop.api.**", "shop.Plugin.start"]
```

```text
warn no_unused_code src/shop/Refunds.java:4 package shop: function shop.Refunds.total() is never used
```

The rule compares full declarations, such as `shop.Cart.total(int)`, and not only names. For each name in the code, it works out what the code around it says about its type or its module. With `Order order`, the call `order.total()` is no use of `Cart.total()`. With an import of the module `order`, the call `order.size()` is no use of the function `size` in the module `cart`. A call through an interface or a base class is a use of every method that implements or overrides that one.

Often the code does not say what type a value has, as with a parameter without a type in JavaScript or Python. Then the name counts as a use of every function with that name. So the rule misses some functions that nothing uses, but seldom reports one that is used. A string that holds only the name counts as a use, too, and so does a use in a test. These are no uses: an import, a comment, and a call from inside the function itself. A function that only an unused function calls is reported once the other one is gone.

The rule never reports what the system, the language, or a framework calls: `main`, constructors, operators, tests, methods with an annotation such as `@GetMapping`, and methods that override or implement one of a library. Types, fields, variables, and properties of C# and Kotlin are not checked.

`entry_points` names what code outside the project calls, such as the public functions of a library. Each entry is a glob for full names as the finding shows them, without the parameters. A glob that covers a method also covers the methods that it overrides or implements.

[Test code](#no_production_depends_on_test) is skipped. Set `skip_tests: false` to report helpers there that nothing uses, too. An external plugin reports no uses, so the check reports no function of its files and says so in a note.

#### Use a SCIP index

[SCIP](https://github.com/scip-code/scip) records what a compiler knows about each name in the code. An index can tell two overloads with the same number of arguments apart. The rule still counts uses that only the source shows, such as code for another platform.

In a trusted checkout, run `archmonitor index` to build indexes and enable automatic refresh. The command can install tools and run build scripts. It looks for the indexers on `PATH` first. For a missing tool it installs a pinned version where supported.

| Sources | Indexer | What the project needs |
| --- | --- | --- |
| Rust | `rust-analyzer scip` | Cargo and `Cargo.toml` |
| TypeScript, JavaScript | `scip-typescript` | Node.js and project dependencies |
| Python | `scip-python` | Node.js and a Python environment with pip |
| Go | `scip-go` | Go and `go.mod` |
| C# | `scip-dotnet` | .NET SDK and a solution or project |
| Java, Kotlin | `scip-java` | JDK and a Maven, Gradle or scip-java build |
| C, C++ | `scip-clang` | `compile_commands.json` beside the sources or in `build/` |

The installers use npm for TypeScript and Python, Go for Go and the .NET SDK for C#. For the other tools archMonitor uses curl and checks the release download against a pinned SHA-256 digest. Rust also needs gzip. Downloads cover Linux x86-64 and macOS Arm64, plus Linux Arm64 and macOS x86-64 for Rust and Java. On other platforms put the indexer on `PATH` or supply your own index.

In JavaScript and TypeScript, `import { pay as billing }` alone can leave `pay` unused when the index identifies the rename and its references. Passing `billing` as a callback counts as a use.

If you have an index already, use `archmonitor check --scip build/index.scip`. See [SCIP indexes](configuration.md#scip-indexes) for automatic discovery, source fallback, and how to require coverage in CI.

This rule takes more time and memory than most: see [Cost](#cost).

`init` default: `true`. The rule starts commented out.

### `weakened_tests`

A change may not make a test check less than before. The rule compares two versions, so it only works in [`archmonitor check --base`](configuration.md#check-a-change). Without `--base`, it checks nothing and a note says so.

```yaml
weakened_tests: true
```

```text
warn weakened_tests test_cart.py:10 test test_total_of_nothing ran before and is skipped now: @pytest.mark.skip(reason="flaky")
  fix: Check whether the behavior was meant to change. If it was, leave the test as it is and say so to the reviewer. If not, let the test check what it checked before, and fix the code.
warn weakened_tests test_cart.py:14 test test_count no longer compares a value; it had assert count([1,2])==2
  fix: Check whether the behavior was meant to change. If it was, leave the test as it is and say so to the reviewer. If not, let the test check what it checked before, and fix the code.
```

The findings are always warnings. They never change the exit code, not even with `--fail-on warn`, because the rule is wrong too often to block a change: on 4,637 merged changes of coding agents, 67% of its findings were about tests that nobody repaired later. A top-level `severity: error` does not apply to this rule, and `severity: error` on the rule itself is a config error.

A finding says that a test

- is skipped, or stops early under a condition that it did not have before
- is gone, while all functions of the project that it called are still there
- has no assertion left, or fewer that compare a value than before
- only checks whether there is a value, where it compared one before
- has nothing but assertions that cannot fail, such as `assert True`

With a verified index for each revision, the rule follows direct calls through helpers, even if the helper lost its last assertion. This includes calls between JavaScript and TypeScript, Java and Kotlin, or C and C++ when the index connects them. If two helpers are called `verify`, an assertion in one cannot cover the loss of an assertion in the other. When the comparison cannot identify a call on both sides, the rule uses the source names.

A test keeps its identity when it moves to another file. When it gets another name, the rule recognizes it by its assertions or by what it calls. Assertions in helpers of the test code count for every test that calls them, and an assertion that moved to another test is not lost. A change to a helper can bring an unchanged test that calls it into the comparison.

The rule reads code and does not run it. It cannot tell a test that is weaker from one that had to change because the behavior did, so many findings are about changes that are right. It does not see a condition that was there before and is true more often now, an assertion in a loop that no longer runs, test settings or a `conftest.py` that leave tests out or replace the code under test, or an expected value that was changed to fit wrong code or that the code under test now computes itself.

A baseline never accepts these findings. An ignore comment does, and `--base` reports a new comment. A comment that is already there keeps accepting what later changes do to the test, so remove it once the change is merged.

An external plugin that does not report the functions of test code gets no findings.

`init` default: `true`. The rule starts commented out.

### `missed_edits`

A change should not leave out a file that nearly always changes with another one. The rule compares the files of a change with the Git history, so it only works in [`archmonitor check --base`](configuration.md#check-a-change). Without `--base`, it checks nothing and a note says so.

```yaml
missed_edits: true
```

```text
warn missed_edits i18n/de.json file is not part of the change, but 24 of the 25 recent commits that edited i18n/en.json also edited it
  fix: Read this file and decide whether this change needs an edit there. If it does not, leave the file as it is.
```

The findings are always warnings. They never change the exit code, not even with `--fail-on warn`. In a replay of 3,879 merged pull requests of coding agents from 38 repositories, the rule warned about 69 files in 41 of them. For 14 of these files (20%), no related edit followed within two weeks. Files that change often get such an edit anyway, so more of the warnings can be wrong. A top-level `severity: error` does not apply to this rule, and `severity: error` on the rule itself is a config error.

A file gets a finding when the change edits another file, and

- at least 7 commits edited both files
- at least 90% of the commits that edited the file of the change edited this one too
- the change does not touch it in any way

The rule reads the newest 2,000 commits before the change. A merge counts as one commit. All files of the project count, also those that archMonitor has no language for, such as docs and translations. A file keeps its history when it moves, as long as Git detects the rename.

These do not count, because they say little about which files belong together:

- commits that edit more than 20 files, and a change of that size gets no finding either
- lock files, changelogs, snapshots, and generated or vendored files
- a change to a test, because tests are often added or repaired alone; a test can still be missed when the code changes

A file in the `exclude` of the rule gets no finding and causes none. A baseline never accepts these findings. An `archmonitor:ignore-file` comment in the file does.

The rule knows which files changed together, and not why. Any edit to the file ends the warning, also one that does not help. A project with a short history gets no findings. In CI, fetch the full history, because a shallow clone has only the newest commits.

`init` default: `true`. The rule starts commented out.

### `max_types_per_package`

A package may declare at most N types. Nested types count. Classes, interfaces, traits, enums, records, structs, unions, and Kotlin objects count as types. So do Go defined types such as `type Level int`. Type aliases and C# delegates do not count.

`init` default: `12`. The rule starts commented out.

### `max_types_per_file`

A source file may declare at most N top-level types. Nested types stay out of this count.

`init` default: `8`. The rule starts commented out.

### `max_lines_per_file`

A discovered source file may have at most N lines. Comment-only lines are omitted from the count. Blank lines still count. A line that mixes code and a comment still counts.

```yaml
max_lines_per_file:
  max: 400
  skip_comments: true
```

Set `skip_comments: false` to count every physical line, including comments. External plugins that do not report comment-aware metrics still count every physical line.

`init` default: `400`. The rule starts commented out.

### `max_function_lines`

A function or method may have at most N lines. The count runs from the first line of the declaration through its last line, including comments, blank lines, and nested functions. Java annotations are included. Python decorators and Rust attributes are not.

`init` default: `80`. The rule starts commented out. The stub language skips this rule.

### `max_nesting_depth`

Control-flow nesting inside a function or method may be at most N. The count uses `if`, loops, `match`/`switch`, and `try` statements, including their `catch` blocks. An `else if` or `elif` stays at the depth of its `if`, so a flat chain is one level however long it is. An `if` inside `else { }` is one level deeper. Module and `impl` wrappers are not counted. Nested functions, including lambdas and closures, are scored on their own. A Kotlin lambda inside a function counts toward that function.

`init` default: `4`. The rule starts commented out. The stub language skips this rule.

### `max_cyclomatic_complexity`

A function or method may have at most N McCabe cyclomatic complexity. The count starts at 1 and adds one for each `if`, `else if`, loop, extra `match`/`switch` arm, `catch`, `&&`, `||`, `and`, `or`, ternary, and Rust `?`. Nested functions, including lambdas and closures, are scored on their own. A Kotlin lambda inside a function counts toward that function.

`init` default: `15`. The rule starts commented out. The stub language skips this rule.

## Cost

A check reads every source file once. That is where its time and its memory go, and both grow in step with the lines of code. In the measurements, a million lines took 6 to 23 seconds on four cores and 260 to 860 MB, by language.

The rules then work on what was read. Most add no measurable time or memory. These can:

- `no_duplicate_code` reads every file a second time and then compares all of the code. For each million lines it added about 2.4 seconds on four cores and 140 MB in the measurements, and about 4.0 seconds and 360 MB where every file had a copy.
- `no_unused_code` reads every file a second time for its names. For each million lines it added 2.6 to 3.6 seconds on four cores in five of the measured projects, and 7.5 seconds in V8, which is C++. The memory it added was between 8 and 210 MB.
- `weakened_tests` reads the tests of both versions in `check --base`. In nine open-source projects, that added 7% to 26% to the time of the check.
- `missed_edits` reads the Git history in `check --base`. In twelve open-source projects of 3,495 to 65,544 commits, that added 0.1 to 1.1 seconds.
- `forbidden_dependencies` with `indirect: true` follows the imports from every package that `from` covers. Its time grows with the packages of the pair and with the paths that it reports, and not with the lines of code.

The [rule pages of the site](https://miestroongit.github.io/archMonitor/rules/) show the measurements for each rule, and the page of `no_duplicate_code` estimates the cost for a repository. `scripts/measure-check-cost.py` repeats the measurements.

## Unresolved dependencies

If a frontend cannot resolve an import, include, or `use` to a project unit, it records an unresolved dependency with file and line. Direction, cycle, and encapsulation rules skip that target and report it as unresolved. External libraries stay external.

## Reports

Findings include rule id, message, file/line, and the offending package or type. Use `--format text`, `--format json`, or `--format sarif`.

The text report counts imports that did not resolve. `--verbose` lists them together with external imports. The JSON report always contains both. The SARIF report carries unresolved imports as run notifications, so code scanning does not open an alert for them, and leaves external imports out.

In the JSON report, a finding of a rule with a limit also has the measured `value` and the `limit`. With `--base`, a finding that the change hides has `remediation`, which says how to undo that. The text report shows it after `fix:`. Findings of `weakened_tests` and `missed_edits` say what to do, too. Others name no fix, because a rule cannot tell which one suits the code.

The JSON report has the number of directories that `exclude` kept the check out of as `directories_excluded`, and the number of source files that it kept out one by one as `files_excluded`. `--verbose` lists both in the text report. See [Legacy exclusions](configuration.md#legacy-exclusions).
