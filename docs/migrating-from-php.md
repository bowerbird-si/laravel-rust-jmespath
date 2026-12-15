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
3. **Distinct empty arrays and empty objects (`utils.empty_container_distinction`):** PHP associative decoding (`json_decode($s, true)`) collapses `[]` and `{}` into the same empty PHP array, so `jmespath.php` treats `[]` as both an array and an object (`isObject([]) === true`, `[] == {}`, and `values()`/`merge()` accept arrays). Rust preserves JSON's distinction (`serde_json::Value::Array` vs `Value::Object`), matching the official `jmespath/jmespath.test` suite:
   - `is_object(&json!([]))` is `false`.
   - `[] == {}` evaluates to `false`.
   - Object projection `*` on `[]` returns `null`.
   - `values()` and `merge()` require JSON objects and return `JmesPathError::InvalidType` for arrays.
4. **Resource limits enabled by default:** PHP does not bound expression size, recursion depth, evaluation steps, or output growth. Rust applies `Limits::default()` on every call. Raise specific limits with `search_with_limits` or `JmesPathConfig` if you intentionally process very large trusted documents.

## Common migration traps

- **Slicing strings in expressions:** Just like PHP's `JmesPath\search`, JMESPath expressions return `null` when slicing a string (`text[1:4]`) because a slice expression wraps in an array projection. Call `utils::slice_str` directly when you want PHP's `Utils::slice($string, ...)` helper.
- **Unicode escaping in `to_string`:** `serde_json` emits compact UTF-8 JSON without escaping `/` as `\/` or non-ASCII characters as `\uXXXX`, matching standard JSON and `jmespath/jmespath.test`.
- **Function argument trailing commas:** Follow standard JMESPath syntax (`length(@)` rather than `length(@,)`).
- **One-shot `search()` does not share a global cache:** If your PHP code relied on `JmesPath\search()` caching parsed ASTs across calls, use a shared `Runtime` or Laravel's `JmesPath` singleton instead.
