# Configuration and validation

Configure resource budgets through `Limits` or `JMESPATH_*` environment variables, and validate user-supplied query strings with `JmesPathRule`.

## Resource limits (`Limits` and `JmesPathConfig`)

Every compilation and evaluation runs under a `Limits` struct so untrusted expressions cannot exhaust stack space, CPU time, or heap memory. In Laravel applications, `JmesPathServiceProvider` loads `JmesPathConfig` from environment variables and validates every setting during `app.boot()`.

| Config field | Environment variable | Default | Purpose |
| --- | --- | --- | --- |
| `max_expression_bytes` | `JMESPATH_MAX_EXPRESSION_BYTES` | `16384` (16 KiB) | Maximum UTF-8 bytes per expression |
| `max_tokens` | `JMESPATH_MAX_TOKENS` | `4096` | Maximum lexed tokens including EOF |
| `max_ast_depth` | `JMESPATH_MAX_AST_DEPTH` | `64` | Maximum parser, AST, and JSON literal nesting (hard ceiling `96`) |
| `max_ast_nodes` | `JMESPATH_MAX_AST_NODES` | `2048` | Maximum AST and embedded JSON literal nodes |
| `max_eval_depth` | `JMESPATH_MAX_EVAL_DEPTH` | `64` | Maximum evaluation and JSON traversal nesting (hard ceiling `96`) |
| `max_eval_steps` | `JMESPATH_MAX_EVAL_STEPS` | `100000` | Maximum operations, loop iterations, and scan steps per query |
| `max_output_values` | `JMESPATH_MAX_OUTPUT_VALUES` | `65536` | Maximum JSON nodes materialized during one evaluation |
| `max_output_bytes` | `JMESPATH_MAX_OUTPUT_BYTES` | `4194304` (4 MiB) | Maximum compact JSON bytes materialized during one evaluation |
| `max_cache_entries` | `JMESPATH_MAX_CACHE_ENTRIES` | `1024` | Maximum compiled queries cached by `Runtime` (`0` disables caching) |
| `max_cache_bytes` | `JMESPATH_MAX_CACHE_BYTES` | `2097152` (2 MiB) | Aggregate estimated size of compiled queries cached by `Runtime` (`0` disables caching) |
| `validation_message` | `JMESPATH_VALIDATION_MESSAGE` | `"The :attribute must be a valid JMESPath expression."` | Default rejection template for `JmesPathRule` |

### Validation rules at boot

`JmesPathConfig::validate` returns `ConfigError` and halts application boot when:

- Any numeric `JMESPATH_*` environment variable is not a valid non-negative `usize` (for example `JMESPATH_MAX_TOKENS=abc`).
- A compilation or evaluation budget is set to `0`. Both cache limits accept zero.
- `validation_message` is set programmatically to a blank string (note that Laravel's environment reader treats an empty `JMESPATH_VALIDATION_MESSAGE=` variable as unset and falls back to the default).

### Programmatic configuration

Override config fields in `Application::configure().with_config(...)`, or pass an explicit `Limits` override directly to `JmesPathServiceProvider::with_limits`:

```rust
use laravel::Application;
use laravel_rust_jmespath::{JmesPathConfig, JmesPathServiceProvider, Limits};

fn configure_app() {
    let _via_config = Application::configure()
        .with_providers(|providers| {
            providers.add(JmesPathServiceProvider::new());
        })
        .with_config(|config, _| {
            let section = config.section_mut::<JmesPathConfig>();
            section.max_expression_bytes = 2048;
            section.max_cache_entries = 0;
        });

    let _via_provider = Application::configure().with_providers(|providers| {
        providers.add(
            JmesPathServiceProvider::new()
                .with_limits(Limits::default().with_max_eval_steps(10_000)),
        );
    });
}
```

## Validating input with `JmesPathRule`

`JmesPathRule` implements `laravel::validation::ValidationRule` and compiles non-empty string values against the active application's `JmesPath` limits (or explicit `.with_limits(...)`, or `Limits::default()` outside an application context).

- Null, missing, and empty string values pass; pair with `Rule::required()` for mandatory fields.
- Non-string values, syntax errors, and expressions exceeding configured limits fail with the configured template (`:attribute` is replaced by the field name).
- Raw parser error text is never returned to HTTP clients in validation messages.

```rust
use laravel::validation::{Rule, Rules};
use laravel_rust_jmespath::{JmesPathRule, Limits};

fn query_rules() -> Rules {
    let strict = Limits::default()
        .with_max_expression_bytes(512)
        .with_max_ast_depth(16);

    Rules::new().field(
        "filter",
        [
            Rule::required(),
            JmesPathRule::new()
                .with_limits(strict)
                .message("Enter a valid JMESPath expression for :attribute."),
        ],
    )
}
```
