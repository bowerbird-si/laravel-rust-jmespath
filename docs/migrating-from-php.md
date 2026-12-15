# Migrating from PHP

Map calls, runtimes, and environment variables from `mtdowling/jmespath.php` 2.11.0 to `laravel-rust-jmespath`, and review every deliberate difference from PHP.

## Before and after

In PHP:

```php
<?php

use JmesPath\AstRuntime;
use JmesPath\Env;

$result = JmesPath\search('people[*].name', $data);
$also = Env::search('people[*].name', $data);

$runtime = new AstRuntime();
$cached = $runtime('people[?active].name', $data);
```

In Rust:

```rust
use laravel_rust_jmespath::{JmesPathError, Runtime, search, serde_json::Value};

fn run(data: &Value) -> Result<Value, JmesPathError> {
    let _result = search("people[*].name", data)?;

    let runtime = Runtime::new();
    runtime.search("people[?active].name", data)
}
```

## API mapping

| `mtdowling/jmespath.php` 2.11.0 | `laravel-rust-jmespath` | Notes |
| --- | --- | --- |
| `JmesPath\search($expr, $data)` | `search(expr, &data)` | One-shot evaluation with `Limits::default()`, no global mutable cache |
| `JmesPath\Env::search($expr, $data)` | `search(expr, &data)` or `JmesPath::search` | Use `JmesPath` in Laravel for a shared per-app cache |
| `JmesPath\AstRuntime` | `Runtime` / `JmesPath` | Thread-safe bounded cache (default 1,024 entries) |
| `JmesPath\CompilerRuntime`, `TreeCompiler`, `JP_PHP_COMPILE` | `Runtime`, `Expression::compile` | Diverged: no disk code generation or dynamic file loading |
| `JmesPath\DebugRuntime` | `DebugRuntime`, `JmesPath::debug` | Returns `DebugReport` with tokens, AST, result, duration, and text output |
| `JmesPath\Lexer::tokenize($input)` | `Lexer::tokenize(input)` | Returns `Result<Vec<Token>, JmesPathError>` |
| `JmesPath\Parser::parse($expr)` | `Parser::parse(expr)` / `Expression::compile` | Returns `Result<Ast, JmesPathError>` or `Result<Expression, JmesPathError>` |
| `JmesPath\TreeInterpreter` | `TreeInterpreter` | Evaluates an `Ast` against `&Value` |
| `JmesPath\FnDispatcher` | `FunctionRegistry` | Preloaded with all 26 built-ins; supports custom functions |
| `JmesPath\SyntaxErrorException` | `JmesPathError::Syntax { .. }` | Formats caret context in `Display` |
| `JmesPath\Utils::type / isTruthy / isArray / isObject / isEqual / slice` | `utils::jmespath_type`, `is_truthy`, `is_array`, `is_object`, `is_equal`, `slice_array`, `slice_str` | Strict JSON array vs object semantics |
| `bin/jp.php` | `DebugRuntime` | Diverged: library crates only, no CLI binary |

## Deliberate differences from PHP

Every `diverged` row in [`parity.toml`](../parity.toml) is listed below:

1. **No filesystem code compiler (`runtime.compiler`):** PHP's `CompilerRuntime` and `TreeCompiler` emit PHP files into a temporary or `JP_PHP_COMPILE` directory and `require` them. Rust compiles JMESPath expressions directly to a typed in-memory AST in native code and never writes or executes files on disk. Replace `CompilerRuntime` with `Runtime`, `JmesPath`, or precompiled `Expression::compile` values.
2. **No standalone `jp.php` CLI (`cli.jp`):** This package ships library crates (`laravel-rust-jmespath-core` and `laravel-rust-jmespath`) rather than an executable. Use `DebugRuntime` or `JmesPath::debug` to inspect tokens, ASTs, and timings in code or tests.
3. **JSON array/object semantics and key ordering (`utils.empty_container_distinction`):** PHP associative decoding (`json_decode($s, true)`) collapses `[]` and `{}` into one array type, accepts non-empty arrays in `values()` and `merge()`, accepts `[]` in `keys()`, coerces numeric string keys to integers, and preserves insertion order. Rust preserves JSON's distinction (`serde_json::Value::Array` vs `Value::Object`), matching the official compliance suite:
   - `is_object(&json!([]))` is `false` and `[] == {}` is `false`.
   - Object projection `*` on `[]` returns `null`.
   - `keys()`, `values()`, and `merge()` require JSON objects and return `JmesPathError::InvalidType` for arrays (empty or non-empty).
   - With default `serde_json` features (unless a downstream dependency enables `serde_json/preserve_order`), `serde_json::Map` iterates keys in sorted order rather than PHP insertion order (`keys`, `values`, `*`, `to_string`). Sort keys or values in queries (`sort(keys(obj))`) when order matters across runtimes.
4. **No PHP container helpers or object protocols (`utils.php_helpers`):** `Utils::toArray`, `Utils::add`, `Utils::stableSort`, and PHP-native `ArrayAccess`, `Traversable`, and `__toString` inputs are not ported; Rust operates directly on `serde_json::Value`.
5. **Lexical `let` scope and JSON-value custom callbacks (`interpreter.external_scope`):** `TreeInterpreter::withScope` for host-injected external variables and custom dispatchers receiving unevaluated expression references are not ported. Bind variables inside queries with JEP-18 `let` expressions and register custom JSON-value callbacks on `FunctionRegistry` or `JmesPathServiceProvider::function`.
6. **Strict JMESPath call grammar (`parser.permissive_calls`):** PHP's parser accepts trailing commas (`length(@,)`), omitted commas (`contains('abc' 'a')`), and parenthesized function names (`(length)(@)`). Rust rejects all three with `JmesPathError::Syntax`, matching the JMESPath specification.
7. **Finite numeric/JSON semantics and default limits (`runtime.number_and_json_semantics`):**
   - `to_string` emits compact UTF-8 JSON without escaping `/` as `\/` or non-ASCII characters as `\uXXXX`, and formats floating-point ``to_string(`1.0`)`` as `"1.0"` (PHP formats `1.0` as `"1"`).
   - `to_number` preserves unsigned 64-bit integers up to `u64::MAX` (`to_number('9223372036854775809')` stays an integer instead of rounding to float), and `sum` keeps exact integer precision when representable (``sum(`[9223372036854775807, 1, -9223372036854775807]`)`` evaluates to `1`).
   - Bound expression references are not JSON values, so `let $x = &@ in $x == $x` evaluates to `false` (PHP compares closure identity as `true`).
   - Compilation and evaluation enforce `Limits::default()` on every call, and one-shot `search()` does not populate a global cache. Use `Runtime` or Laravel's `JmesPath` singleton when you want cached compilation across calls.

## Common migration traps

- **Slicing strings in expressions:** Just like PHP's `JmesPath\search`, JMESPath expressions return `null` when slicing a string (`text[1:4]`) because a slice expression wraps in an array projection. Call `utils::slice_str` directly when you want PHP's `Utils::slice($string, ...)` helper.
- **Object key order in `values(@)` and `*`:** With default `serde_json` features (unless a downstream dependency enables `serde_json/preserve_order`), `serde_json::Map` stores keys in sorted order, so ``values(`{"z": 1, "a": 2}`)`` returns `[2, 1]` in Rust rather than `[1, 2]` in PHP. Apply `sort(...)` or `sort_by(...)` when deterministic cross-language ordering is required.
- **Cached vs one-shot calls:** Use a shared `Runtime` or Laravel's `JmesPath` service when reusing expressions across requests; `search()` intentionally avoids global mutable cache state.
