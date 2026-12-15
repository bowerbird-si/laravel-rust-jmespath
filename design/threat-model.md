# Threat model

`laravel-rust-jmespath` parses and evaluates JMESPath query expressions against JSON documents (`serde_json::Value`). Both query expressions and JSON input documents may come from untrusted callers (for example API query parameters, webhook mapping rules, or user-defined filters).

## Trust boundaries

| Trusted | Untrusted |
| --- | --- |
| Application configuration (`Limits`, `JmesPathConfig`, registered custom functions in `FunctionRegistry`) | JMESPath query strings submitted by external callers |
| Host Rust runtime and `laravel-rust` framework | JSON input documents evaluated by queries, including deeply nested arrays/objects and large strings |

Adversaries:

- A remote caller supplying crafted JMESPath expressions designed to trigger stack overflow (deep parentheses, chained unary `!`, nested `let` bindings, nested JSON literals), CPU exhaustion (nested projections, Cartesian multiplications, repeated `sort_by` key evaluations, huge string scans), or memory exhaustion (`let` billion-laughs amplification via `join`, multiselect duplication, `flatten`, `merge`, `to_string`, or `reverse`).
- A remote caller flooding a shared `Runtime` with distinct query expressions to exhaust memory through unbounded AST caching.
- A remote caller supplying deeply nested or oversized JSON input documents to cause recursive stack overflow during evaluation, `is_equal` comparisons, or value materialization.

## Assets

- Process availability and memory stability: untrusted queries and documents must never panic, overflow the native stack, spin indefinitely, or allocate unbounded memory.
- Isolation from host filesystem and code execution: unlike PHP's `CompilerRuntime`, no source code is emitted, written to disk, or dynamically loaded.
- Error confidentiality: validation errors and runtime failures report structured error kinds without leaking unrelated application state.

## Threats and mitigations

| Threat | Mitigation | Where |
| --- | --- | --- |
| Oversized query input causing excessive lexer work | `Limits::max_expression_bytes` (default 16 KiB) checked before lexing; `Limits::max_tokens` (default 4,096 including EOF) enforced while tokenizing. | `crates/laravel-rust-jmespath-core/src/lexer.rs`, `crates/laravel-rust-jmespath-core/src/limits.rs` |
| Native stack overflow from deeply nested expressions, JSON literals, captured `let` scopes, or deeply nested input JSON | `Limits::max_ast_depth` (default 64) and `Limits::max_eval_depth` (default 64) both enforce an internal hard ceiling of `STACK_DEPTH = 96` so misconfigured higher limits cannot exhaust the native stack. Depth is checked in the parser, JSON literal validation, AST evaluation, dynamic expression references, retained `let` scope chains, `is_equal_bounded`, and value accounting. | `crates/laravel-rust-jmespath-core/src/limits.rs`, `crates/laravel-rust-jmespath-core/src/parser.rs`, `crates/laravel-rust-jmespath-core/src/interpreter.rs`, `crates/laravel-rust-jmespath-core/src/value.rs` |
| AST allocation explosion | `Limits::max_ast_nodes` (default 2,048) bounds total AST nodes plus embedded JSON literal value nodes created during compilation. | `crates/laravel-rust-jmespath-core/src/parser.rs` |
| CPU exhaustion via nested projections, filters, slices, `sort_by` comparisons, or large string scans | `Budget` enforces `Limits::max_eval_steps` (default 100,000) across AST node visits, projection/filter/flatten/slice iterations, sort comparisons, equality traversal, and bytewise string/JSON scans (`bytes.div_ceil(256)`). | `crates/laravel-rust-jmespath-core/src/budget.rs`, `crates/laravel-rust-jmespath-core/src/interpreter.rs`, `crates/laravel-rust-jmespath-core/src/functions.rs` |
| Memory exhaustion and JEP-18 `let` billion-laughs amplification (`join`, array/object duplication, `merge`, `to_string`, `reverse`) | `Budget::allocate` enforces cumulative `Limits::max_output_values` (default 65,536 JSON nodes) and `Limits::max_output_bytes` (default 4 MiB compact JSON byte budget, including string escaping and object keys) with checked addition before materializing or cloning outputs. | `crates/laravel-rust-jmespath-core/src/budget.rs`, `crates/laravel-rust-jmespath-core/src/value.rs`, `crates/laravel-rust-jmespath-core/src/functions.rs` |
| AST cache flooding OOM in shared `Runtime` | `Runtime` caps cached compiled expressions at `Limits::max_cache_entries` (default 1,024, matching PHP `AstRuntime`) and clears/evicts when full; setting `0` disables caching completely. | `crates/laravel-rust-jmespath-core/src/runtime.rs` |
| Integer overflow, zero-step slicing, or non-finite float panics | Slice index math uses `i128` checked arithmetic and rejects `step == 0` with `JmesPathError::InvalidValue`. `abs(i64::MIN)` promotes safely via `unsigned_abs()`. Arithmetic functions (`sum`, `avg`, `ceil`, `floor`) reject non-finite results instead of panicking. Library code forbids `unsafe` and denies `unwrap`/`expect`. | `crates/laravel-rust-jmespath-core/src/utils.rs`, `crates/laravel-rust-jmespath-core/src/functions.rs`, `crates/laravel-rust-jmespath-core/src/lib.rs` |
| Code injection via disk-cached compiled PHP files | Eliminated by design: no `CompilerRuntime` or filesystem code generation exists. All evaluation runs in-memory over typed Rust ASTs. | `crates/laravel-rust-jmespath-core/src/runtime.rs` |
| Parser or evaluator panics on arbitrary malformed byte streams | Two `cargo-fuzz` targets (`parse_expression` and `eval_untrusted`) with committed seed corpora exercise lexing, compilation, and evaluation with tight limits and assert panic-free completion. | `fuzz/fuzz_targets/` |

## Assumptions

- Applications that accept untrusted JSON payloads bound HTTP request body sizes before deserializing into `serde_json::Value`.
- Applications that register custom functions in `FunctionRegistry` are responsible for ensuring those custom callbacks are bounded in CPU and memory and safe for untrusted inputs.
- Applications exposing query execution to unauthenticated users still apply rate limiting and request timeouts at the HTTP layer.

## Pre-release verification

Before releasing, run the independent `review-port` audit (`gpt-6.2-sol` at `high`), the independent security review (`gpt-6.2-astra` at `xhigh`), all PHP conformance fixtures (223 cases), official `jmespath/jmespath.test` compliance tests (892 cases), `mtdowling/jmespath.php` JEP-18 `letexpr.json` tests (117 cases), all security limit regression tests, and both fuzz targets over their seed corpora.
