# Security

Review the trust boundaries, default resource limits, stack ceilings, and application responsibilities when evaluating untrusted JMESPath queries.

## Trust boundaries

Both JMESPath expressions and JSON input documents may come from untrusted users. `laravel-rust-jmespath` treats query strings and input documents as untrusted by default and enforces compile-time and evaluation-time budgets on every call. The detailed threat model lives in [`design/threat-model.md`](../design/threat-model.md).

## What the package enforces

- **No unsafe code or filesystem code generation:** Every first-party library crate uses `#![forbid(unsafe_code)]`, denies `unwrap` and `expect`, and compiles expressions strictly in memory. PHP's `CompilerRuntime` (which wrote and required `.php` files on disk) is intentionally omitted.
- **Input and parser bounds:** `max_expression_bytes` (default 16 KiB) is checked before lexing or cache hashing, `max_tokens` (default 4,096) caps lexing, and `max_ast_nodes` (default 2,048) caps AST plus embedded JSON literal nodes. Backtick JSON literals decode through a budget-aware visitor that treats reserved-looking keys (including `$serde_json::private::RawValue`) as ordinary object keys.
- **Hard stack-depth ceiling:** `max_ast_depth` and `max_eval_depth` default to 64 and are clamped internally at 96 across parsing, JSON literal decoding, evaluation, expression references, captured `let` scope chains, `is_equal_bounded`, and value accounting.
- **CPU and amplification bounds:** `max_eval_steps` (default 100,000) bounds AST visits, projections, filters, slices, `sort_by` comparisons, and bytewise string/JSON scans (`bytes.div_ceil(256)`). `to_number` validates RFC 8259 syntax directly without allocating on invalid strings, and numeric operations reject out-of-range values even if another dependency enables `serde_json/arbitrary_precision`.
- **Memory and `let` billion-laughs defense:** `max_output_values` (default 65,536 nodes) and `max_output_bytes` (default 4 MiB) bound constructed intermediates with checked addition, enforce a separate check on final expanded output materialization, and budget debug input snapshots separately in `DebugRuntime`, blocking exponential string or container growth through chained `let` bindings, `join`, `merge`, `flatten`, or multiselects.
- **Bounded cache.** `Runtime` caps cached queries at `max_cache_entries` (default 1,024) and their aggregate estimated size at `max_cache_bytes` (default 2 MiB). A query too large for the cache leaves existing entries in place. Setting either limit to zero disables caching. One-shot `search()` and `search_with_limits()` never cache globally.
- **Safe validation responses:** `JmesPathRule` returns only the configured validation message template and never echoes raw parser errors or query snippets to HTTP clients.
- **Fuzzing:** Two `cargo-fuzz` targets (`parse_expression` and `eval_untrusted`) with committed corpora exercise lexing, compilation, and evaluation with tight limits.

## What your application must still do

- **Bound HTTP request body sizes** before decoding untrusted JSON payloads into `serde_json::Value`.
- **Tighten `Limits` for public endpoints:** For anonymous or multi-tenant query endpoints, reduce `max_expression_bytes`, `max_eval_steps`, and `max_output_bytes` further and set `max_cache_entries(0)` to avoid cache churn.
- **Apply rate limiting and request timeouts** at the HTTP or reverse-proxy layer.
- **Keep custom functions bounded:** Callbacks registered through `FunctionRegistry::register` or `JmesPathServiceProvider::function` are trusted code; avoid unbounded loops, allocations, or I/O inside them.
- **Avoid logging `DebugReport::format_text()` verbatim** when JSON documents contain personal data or secrets.

## Reporting a vulnerability

Report security vulnerabilities privately through GitHub private vulnerability reporting as described in [`SECURITY.md`](../SECURITY.md).
