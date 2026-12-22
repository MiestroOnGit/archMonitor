# Rules

Rules read the merged architecture graph, the resolved policy for the subject, and source locations. They evaluate the same way in every language.

Each rule has `severity: error|warn|off` and optional path excludes. If a rule omits severity, it inherits the top-level severity. The default top-level severity is `warn`.

`archmonitor rules` lists the built-in rule ids.

## Requested rules

### `min_interface_implementations`

Each interface or abstract contract must have at least N concrete implementations.

Counted contracts:

- Java interfaces and abstract classes
- C# interfaces and abstract classes
- Go interfaces with methods
- Kotlin interfaces, abstract classes, and sealed classes, but not `fun interface`, which lambdas implement
- TypeScript interfaces and abstract classes
- Python `ABC` / `Protocol`
- C++ abstract classes
- Rust traits

Plain JavaScript and C skip this rule with an explicit “not applicable” note.

`init` default: `min: 1`.

### `max_package_width`

A package or directory may have at most N immediate children. Children are subpackages plus source modules.

`init` default: `20`.

### `max_package_depth`

Package nesting from each source root may be at most N.

`init` default: `8`.

### `max_injected_dependencies`

Constructor or initializer injection sites may take at most N collaborators.

Counted sites:

- Java constructors and `@Inject` / `@Autowired` fields
- C# constructors, primary constructors, and `[Inject]` fields and properties
- Go `New…` functions
- Kotlin constructors and `@Inject` or `@Autowired` properties. Value-like classes such as `data class` are not counted.
- TypeScript and JavaScript constructor parameters
- Python `__init__` parameters
- C++ constructors
- Rust `new` / `from_*` constructor parameters

Ordinary Rust struct fields are outside this count. Field injection counts toward the same budget as constructor parameters.

`init` default: `8`.

### `package_dependency_direction`

Named layers or packages may depend only in the configured direction. The rule accepts ordered `layers` and explicit `may_depend_on` lists.

`init` leaves this rule commented until layers are named.

```yaml
package_dependency_direction:
  severity: error
  layers: [api, domain, infrastructure]
```

```yaml
package_dependency_direction:
  may_depend_on:
    api: [domain]
    domain: []
    infrastructure: [domain]
```

## Additional v1 rules

### `no_package_cycles`

Package dependency cycles fail the rule. `init` enables this rule.

The finding follows real dependencies from one package back to itself and lists the import behind each step. When more packages are tangled together, it reports the shortest cycle and says how many packages are involved.

Unresolved and external targets are skipped and reported as unresolved.

### `max_package_fan_out`

A package may depend on at most N other project packages.

### `no_internal_imports`

Other packages may depend only on a package’s public entry points. Internal modules stay inside the package.

This is architectural encapsulation. Language visibility already enforced by compilers stays out of scope.

### `no_nested_types`

Types may not be declared inside another type or function. Nested modules in Rust are packages.

What counts as nested:

- Java: member, inner, local, and anonymous classes; nested interfaces and enums
- C#: nested classes, interfaces, structs, records, and enums
- Go: types inside a function
- Kotlin: nested, inner, local, and anonymous types. A companion object is not a type of its own.
- TypeScript/JavaScript: classes or interfaces declared inside another class, namespace, or function
- Python: classes declared inside another class or function
- C: nested structs and unions
- C++: nested classes, structs, and unions
- Rust: types declared inside another type, function, or impl block

```yaml
no_nested_types:
  severity: error
  allow_static_nested: false
  exclude: ["**/*Test.java", "**/*Builder*"]
```

`allow_static_nested` can permit Java, C#, and C++ static nested types used as namespaced helpers. Nested C# types count as static nested unless they appear inside a function. `init` leaves this rule off.

### `no_production_depends_on_test`

Production packages may not depend on test packages.

A path is a test path when a directory is `test`, `tests`, `__tests__`, or `__mocks__`, when a .NET project directory ends with `.Tests`, or when the file name follows the habit of its language: `*.test.ts` and `*.spec.ts`, `test_*.py`, `*Test.java`, `*Tests.cs`, or `*_test`.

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

A plain name such as `domain` covers every package with that name and the packages inside it: `com.example.domain`, `com.example.domain.order`, `src/domain`, and `app::domain`. A glob covers exactly what it matches, so write `**/domain{,/**}` to include the packages inside.

`external` covers the library and everything inside it. Either spelling works for Rust crates (`async-trait` or `async_trait`) and Node built-ins (`fs` or `node:fs`). Globs work too, such as `@angular/*`. In Java, C#, and Kotlin, only `import` and `using` lines count as library use.

### `max_types_per_package`

A package may declare at most N types.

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

A function or method may have at most N lines.

`init` default: `80`. The rule starts commented out. The stub language skips this rule.

### `max_nesting_depth`

Control-flow nesting inside a function or method may be at most N. The count uses `if`, loops, `match`/`switch`, and `try` bodies. An `else if` or `elif` stays at the depth of its `if`, so a flat chain is one level however long it is. An `if` inside `else { }` is one level deeper. Module and `impl` wrappers are not counted.

`init` default: `4`. The rule starts commented out. The stub language skips this rule.

### `max_cyclomatic_complexity`

A function or method may have at most N McCabe cyclomatic complexity. The count starts at 1 and adds one for each `if`, `else if`, loop, extra `match`/`switch` arm, `catch`, `&&`, `||`, and language ternary or `?` conditional.

`init` default: `15`. The rule starts commented out. The stub language skips this rule.

## Unresolved dependencies

If a frontend cannot resolve an import, include, or `use` to a project unit, it records an unresolved dependency with file and line. Direction, cycle, and encapsulation rules skip that target and report it as unresolved. External libraries stay external.

## Reports

Findings include rule id, message, file/line, and the offending package or type. Use `--format text`, `--format json`, or `--format sarif`.

The text report counts imports that did not resolve. `--verbose` lists them together with external imports. The JSON report always contains both. The SARIF report carries unresolved imports as run notifications, so code scanning does not open an alert for them, and leaves external imports out.
