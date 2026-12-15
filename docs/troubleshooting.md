# Troubleshooting

Diagnose common syntax, type, resource limit, configuration, and validation errors when running JMESPath queries in Rust and Laravel for Rust.

## Common failures

| Symptom | Cause | Fix |
| --- | --- | --- |
| `JmesPathError::Syntax` with caret at a character position | Malformed JMESPath expression, unclosed quote/bracket, invalid escape, or `let` placed after `.` | Inspect the error `Display` output or run `DebugRuntime::inspect` on a valid prefix. Wrap field names containing spaces or dots in double quotes (`"a.b"`). |
| `JmesPathError::UndefinedVariable` | A `$var` reference is outside any enclosing `let $var = ... in ...` scope | Move the expression inside the `let ... in` body or bind the variable in an outer `let`. Note that sibling bindings in one `let` cannot reference each other. |
| `JmesPathError::UnknownFunction` | Called a function name that is neither one of the 26 built-ins nor registered in `FunctionRegistry` | Check the spelling (for example `not_null`, `to_number`, `ends_with`) or register the custom function on `JmesPathServiceProvider::function` / `FunctionRegistry::register`. |
| `JmesPathError::InvalidArity` or `JmesPathError::InvalidType` | Wrong argument count, mixed element types in `sort`/`max`/`min`/`sum`/`avg`/`join`, or array passed to `values()`/`merge()` | Verify argument types against the JMESPath spec. For `values()` and `merge()`, pass a JSON object (`{}`), not an array (`[]`). |
| `JmesPathError::InvalidValue` | Slice step is `0` (`[::0]`), arithmetic produced a non-finite float (`NaN`/`Inf`), or an invalid custom function name was registered | Use a non-zero slice step, keep numeric inputs finite, and use `[A-Za-z_][A-Za-z0-9_]*` names for custom functions. |
| `JmesPathError::LimitExceeded { limit, max }` | Query crossed one of the active `Limits` budgets (`ExpressionBytes`, `Tokens`, `AstDepth`, `AstNodes`, `EvalDepth`, `EvalSteps`, `OutputValues`, `OutputBytes`) | Simplify the query or raise the specific budget via `Limits::with_*` or `JMESPATH_*` for trusted workloads. Nesting depth has an internal ceiling of 96. |
| `app.boot()` fails with `ConfigError` | A `JMESPATH_*` environment variable is non-numeric, a positive limit was set to `0`, or `validation_message` was set to blank | Check `JMESPATH_*` env vars for typos or negative numbers. Only `JMESPATH_MAX_CACHE_ENTRIES` may be `0`. |
| `text[1:4]` evaluates to `null` | JMESPath slice syntax applies only to arrays, not strings (matching `mtdowling/jmespath.php`) | Call `utils::slice_str` directly if you need Python-style UTF-8 string slicing outside an expression. |
| `JmesPathRule` accepts an empty string or `null` | `JmesPathRule` skips empty/null inputs like other Laravel format rules | Pair `JmesPathRule::new()` with `Rule::required()` for mandatory query fields. |

## Frequently asked questions

### Why does `search()` return `null` instead of an error for missing keys?

JMESPath treats missing object keys, out-of-bounds array indices, and projections over non-matching JSON types as `null` rather than errors. Use `DebugRuntime` or `JmesPath::debug` to inspect the parsed AST and verify whether a field name, projection stop (`|`), or filter condition caused the `null`.

### Why does `max_ast_depth(200)` still stop at depth 96?

`Limits` enforces an internal hard ceiling of 96 for both `max_ast_depth` and `max_eval_depth` to protect the native call stack against stack overflow regardless of configuration.

### How do I disable expression caching for untrusted queries?

Set `JMESPATH_MAX_CACHE_ENTRIES=0` or `.with_max_cache_entries(0)` on `Limits`, or call one-shot `search_with_limits` which never populates a shared cache.
