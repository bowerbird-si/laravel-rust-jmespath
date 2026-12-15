# Cookbook

Complete, end-to-end recipes for validating API query parameters, mapping webhook payloads with precompiled expressions, adding domain functions, and inspecting queries.

## Recipe 1: Validate and evaluate an API query parameter

**Goal:** Accept a user-supplied JMESPath filter expression in a Laravel request, reject malformed or oversized queries during validation, and evaluate safe queries through the shared `JmesPath` container service.

**Setup:** Register `JmesPathServiceProvider` with tight limits suitable for public endpoints.

**Complete code:**

```rust
use laravel::{
    Application,
    validation::{Rule, Rules},
};
use laravel_rust_jmespath::{
    JmesPath, JmesPathError, JmesPathRule, JmesPathServiceProvider, LimitKind, Limits,
    serde_json::{Value, json},
};

async fn query_endpoint(raw_query: &str, payload: &Value) -> Result<Value, String> {
    let input = [("query".into(), json!(raw_query))].into_iter().collect();
    let rules = Rules::new().field("query", [Rule::required(), JmesPathRule::new().into()]);
    if rules.validate(&input).await.is_err() {
        return Err("invalid query".into());
    }

    let service = laravel::resolve::<JmesPath>()
        .await
        .map_err(|_| "service unavailable".to_owned())?;

    match service.search(raw_query, payload) {
        Ok(value) => Ok(value),
        Err(JmesPathError::LimitExceeded { limit: LimitKind::EvalSteps, .. }) => {
            Err("query exceeded evaluation budget".into())
        }
        Err(_) => Err("query evaluation failed".into()),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> laravel::Result<()> {
    let limits = Limits::default()
        .with_max_expression_bytes(1024)
        .with_max_eval_steps(10_000)
        .with_max_output_bytes(64 * 1024)
        .with_max_cache_entries(0);

    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(JmesPathServiceProvider::new().with_limits(limits));
        })
        .create();
    app.boot().await?;

    app.scope(async || {
        let doc = json!({"orders": [{"id": 1, "paid": true}, {"id": 2, "paid": false}]});
        let result = query_endpoint("orders[?paid].id", &doc).await;
        assert_eq!(result, Ok(json!([1])));
        assert!(query_endpoint("orders[?paid", &doc).await.is_err());
        Ok(())
    })
    .await
}
```

**How it works and pitfalls:** Setting `max_cache_entries(0)` prevents untrusted one-off queries from churning or evicting cached entries. `JmesPathRule` checks syntax and compile-time budgets (`max_expression_bytes`, `max_tokens`, `max_ast_depth`, `max_ast_nodes`), while `service.search` enforces evaluation budgets (`max_eval_steps`, `max_output_values`, `max_output_bytes`).

## Recipe 2: Precompile webhook field extractors

**Goal:** Compile trusted JMESPath mappings once at startup and reuse them across thousands of incoming webhook payloads without re-parsing or lock contention.

**Setup:** Works with either `laravel-rust-jmespath` or the framework-free `laravel-rust-jmespath-core` crate.

**Complete code:**

```rust
use laravel_rust_jmespath::{Expression, JmesPathError, serde_json::{Value, json}};

struct WebhookExtractor {
    event_id: Expression,
    customer_id: Expression,
    line_totals: Expression,
}

impl WebhookExtractor {
    fn new() -> Result<Self, JmesPathError> {
        Ok(Self {
            event_id: Expression::compile("id")?,
            customer_id: Expression::compile("data.customer.id")?,
            line_totals: Expression::compile("sum(data.lines[*].amount_cents)")?,
        })
    }

    fn extract(&self, payload: &Value) -> Result<Value, JmesPathError> {
        Ok(json!({
            "event_id": self.event_id.search(payload)?,
            "customer_id": self.customer_id.search(payload)?,
            "total_cents": self.line_totals.search(payload)?,
        }))
    }
}

fn main() -> Result<(), JmesPathError> {
    let extractor = WebhookExtractor::new()?;
    let payload = json!({
        "id": "evt_1001",
        "data": {
            "customer": {"id": "cust_42"},
            "lines": [{"amount_cents": 1200}, {"amount_cents": 800}]
        }
    });
    let summary = extractor.extract(&payload)?;
    assert_eq!(summary["customer_id"], json!("cust_42"));
    assert_eq!(summary["total_cents"], json!(2000));
    Ok(())
}
```

**How it works and pitfalls:** `Expression` is immutable, `Send + Sync`, and carries the limits it was compiled with. Call `Expression::search_with_limits` if a specific payload needs tighter per-call evaluation bounds.

## Recipe 3: Register domain functions in `JmesPathServiceProvider`

**Goal:** Expose a reusable custom function (such as lowercasing ASCII identifiers) across every query evaluated through the Laravel `JmesPath` service.

**Setup:** Pass `.function(name, callback)` to `JmesPathServiceProvider::new()`.

**Complete code:**

```rust
use laravel::Application;
use laravel_rust_jmespath::{
    JmesPath, JmesPathError, JmesPathServiceProvider, serde_json::json,
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(JmesPathServiceProvider::new().function("lower_ascii", |args| {
                if args.len() != 1 {
                    return Err(JmesPathError::InvalidArity {
                        function: "lower_ascii".into(),
                        expected: "1".into(),
                        actual: args.len(),
                    });
                }
                let text = args[0].as_str().ok_or_else(|| JmesPathError::InvalidType {
                    message: "lower_ascii expects a string".into(),
                })?;
                Ok(json!(text.to_ascii_lowercase()))
            }));
        })
        .create();
    app.boot().await?;

    app.scope(async || {
        let queries = laravel::resolve::<JmesPath>().await?;
        let out = queries.search("lower_ascii(code)", &json!({"code": "EU-WEST-1"}));
        assert!(out.is_ok_and(|value| value == json!("eu-west-1")));
        Ok(())
    })
    .await
}
```

**How it works and pitfalls:** Custom function callbacks run outside the built-in step counter while executing, so keep custom callbacks O(n) and bounded by input length. Duplicate or invalid function names fail `app.boot()` immediately.

## Recipe 4: Troubleshoot a query with `DebugRuntime`

**Goal:** Capture tokens, parsed AST, and evaluation output in a structured report when diagnosing unexpected `null` results.

**Setup:** Use `JmesPath::debug` on the application service or `DebugRuntime::new()` in standalone code.

**Complete code:**

```rust
use laravel_rust_jmespath::{JmesPath, JmesPathError, serde_json::json};

fn main() -> Result<(), JmesPathError> {
    let service = JmesPath::new();
    let data = json!({"items": [{"sku": "A1"}, {"sku": "B2"}]});
    let report = service.debug("items[*].sku | [0]", &data)?;

    assert_eq!(report.result(), &json!("A1"));
    assert!(report.format_text().contains("Result"));
    Ok(())
}
```

**How it works and pitfalls:** `DebugReport::format_text()` includes the input JSON document and query text, so do not log formatted reports verbatim in production when documents contain sensitive data.
