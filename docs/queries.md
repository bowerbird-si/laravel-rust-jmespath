# Queries and functions

Explore JMESPath syntax, JEP-18 `let` variable bindings, all 26 built-in functions, custom function registration, and programmatic debugging reports.

## Expressions and projections

`laravel-rust-jmespath` implements the full JMESPath grammar plus JEP-18 lexical scopes from `mtdowling/jmespath.php` 2.11.0:

- **Identifiers and subexpressions:** `foo.bar`, quoted identifiers `"a.b"`, Unicode escapes `"caf\u00e9"`, and current node `@`.
- **Literals:** raw strings `'raw\'text'` and backtick JSON literals `` `{"key": [1, true]}` `` (including legacy elided-quotes JSON literals like `` `legacy` ``).
- **Indexing and slicing:** `[0]`, `[-1]`, and Python-style array slices `[start:stop:step]`. Zero step (`[::0]`) returns `JmesPathError::InvalidValue`.
- **Projections and flatten:** list wildcard `[*]`, object wildcard `*`, and one-level flatten `[]`. Null results are omitted from projections.
- **Filters and comparators:** `[?score >= `10` && active]` with `==`, `!=`, `<`, `<=`, `>`, `>=`, and JSON-semantic numeric equality (`1 == 1.0`).
- **Boolean operators and pipes:** `||`, `&&`, `!` (with JMESPath truthiness: `0`, `0.0`, and `"0"` are truthy; `null`, `false`, `""`, `[]`, and `{}` are falsy), and `|` to stop projections.
- **Multiselect:** `[a, b]` and `{name: a, tag: tags[0]}`, returning `null` when evaluated against `null`.
- **Expression references:** `&expr` passed to `map`, `sort_by`, `max_by`, and `min_by`.

## Lexical `let` bindings (JEP-18)

Bind intermediate values into lexical scope with `let $var = expr, ... in body`:

```rust
use laravel_rust_jmespath::{JmesPathError, search, serde_json::json};

fn filter_by_target() -> Result<(), JmesPathError> {
    let data = json!({
        "want": "active",
        "items": [
            {"name": "api", "state": "active"},
            {"name": "worker", "state": "paused"}
        ]
    });
    let result = search("let $s = want in items[?state == $s].name", &data)?;
    assert_eq!(result, json!(["api"]));
    Ok(())
}
```

Bindings inside one `let` evaluate in the enclosing scope before extending it. Expression references capture their enclosing `let` variables. Referencing an unbound variable returns `JmesPathError::UndefinedVariable`.

## Built-in functions

All 26 standard JMESPath functions are registered by default:

| Category | Functions |
| --- | --- |
| Math and aggregates | `abs`, `avg`, `ceil`, `floor`, `sum`, `max`, `min` |
| Higher-order (`&expr`) | `map`, `max_by`, `min_by`, `sort_by` |
| Strings | `contains`, `ends_with`, `join`, `length`, `reverse`, `starts_with` |
| Collections and objects | `keys`, `merge`, `reverse`, `sort`, `values` |
| Conversions and types | `not_null`, `to_array`, `to_number`, `to_string`, `type` |

Strings sort and compare by Unicode code point, `sort_by` preserves input order on ties, `length` and `reverse` operate on Unicode scalar values, and `to_number` accepts strict RFC 8259 JSON number strings.

## Registering custom functions

Register pure JSON functions on `FunctionRegistry` (core crate) or through `JmesPathServiceProvider::function` (Laravel adapter):

```rust
use laravel_rust_jmespath::{FunctionRegistry, JmesPathError, Runtime, serde_json::json};

fn run_custom_function() -> Result<(), JmesPathError> {
    let mut registry = FunctionRegistry::new();
    registry.register("double", |args| {
        if args.len() != 1 {
            return Err(JmesPathError::InvalidArity {
                function: "double".into(),
                expected: "1".into(),
                actual: args.len(),
            });
        }
        let n = args[0].as_i64().ok_or_else(|| JmesPathError::InvalidType {
            message: "double expects an integer".into(),
        })?;
        n.checked_mul(2)
            .map(|value| json!(value))
            .ok_or_else(|| JmesPathError::InvalidValue {
                message: "integer overflow".into(),
            })
    })?;

    let runtime = Runtime::with_registry(registry);
    assert_eq!(runtime.search("double(count)", &json!({"count": 21}))?, json!(42));
    Ok(())
}
```

Function names must be valid JMESPath identifiers (`[A-Za-z_][A-Za-z0-9_]*`). Invalid names return `JmesPathError::InvalidValue` (and stop application boot when registered on `JmesPathServiceProvider`).

## Inspecting queries with `DebugRuntime`

Use `DebugRuntime` or `JmesPath::debug` to inspect tokens, AST, input data, output value, and elapsed evaluation time:

```rust
use laravel_rust_jmespath::{DebugRuntime, JmesPathError, serde_json::json};

fn inspect_query() -> Result<(), JmesPathError> {
    let debug = DebugRuntime::new();
    let report = debug.inspect("users[0].name", &json!({"users": [{"name": "Ada"}]}))?;
    assert_eq!(report.result(), &json!("Ada"));
    assert!(!report.tokens().is_empty());
    let text = report.format_text();
    assert!(text.contains("Tokens") && text.contains("AST"));
    Ok(())
}
```
