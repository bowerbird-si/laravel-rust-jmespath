# Getting started

Install `laravel-rust-jmespath` or its framework-free core crate, run your first JMESPath query, and wire the service provider into a Laravel for Rust application.

## Prerequisites

- Rust toolchain matching the workspace MSRV (see the crate manifest).
- For Laravel integration, an application using `laravel-rust` 0.3. If you only need the JMESPath engine without Laravel, depend on `laravel-rust-jmespath-core`.

## Installation

Add the Laravel adapter crate:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-jmespath laravel-rust-jmespath
```

Or add the framework-free core crate directly:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-jmespath laravel-rust-jmespath-core
```

## Minimal standalone example

Use `search` for one-shot evaluation, `Runtime` for cached repeated queries, or `Expression::compile` to hold a precompiled query. The same program is in [`examples/quickstart.rs`](../crates/laravel-rust-jmespath/examples/quickstart.rs):

```rust
use laravel_rust_jmespath::{Expression, JmesPathError, Limits, Runtime, search, serde_json::json};

fn main() -> Result<(), JmesPathError> {
    let data = json!({"people": [{"name": "first"}, {"name": "second"}]});
    let query = "people[*].name";
    let names = json!(["first", "second"]);

    assert_eq!(search(query, &data)?, names);

    let runtime = Runtime::with_limits(Limits::default().with_max_cache_entries(16));
    assert_eq!(runtime.search(query, &data)?, names);
    assert_eq!(runtime.cache_len(), 1);

    let compiled = Expression::compile("people[0].name")?;
    assert_eq!(compiled.search(&data)?, json!("first"));
    Ok(())
}
```

## Laravel setup

Register `JmesPathServiceProvider` when configuring your application. The provider reads `JmesPathConfig` from `JMESPATH_*` environment variables, validates all limits at boot, and registers a shared `JmesPath` service in the container. The same program is in [`examples/laravel_provider.rs`](../crates/laravel-rust-jmespath/examples/laravel_provider.rs):

```rust
use laravel::{
    Application,
    validation::{Rule, Rules},
};
use laravel_rust_jmespath::{JmesPath, JmesPathRule, JmesPathServiceProvider, serde_json::json};

#[tokio::main(flavor = "current_thread")]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(JmesPathServiceProvider::new());
        })
        .create();
    app.boot().await?;

    app.scope(async || {
        let query = "items[*].name";
        let input = [("query".into(), json!(query))].into_iter().collect();
        let rules = Rules::new().field("query", [Rule::required(), JmesPathRule::new().into()]);
        assert!(rules.validate(&input).await.is_ok());

        let queries = laravel::resolve::<JmesPath>().await?;
        let result = queries.search(query, &json!({"items": [{"name": "sample"}]}));
        assert!(result.is_ok_and(|value| value == json!(["sample"])));
        Ok(())
    })
    .await
}
```

## Next

- Learn supported expressions, `let` bindings, built-ins, and custom functions in [Queries and functions](queries.md).
- Configure resource limits and request validation in [Configuration and validation](configuration.md).
- Review end-to-end patterns in the [Cookbook](cookbook.md).
