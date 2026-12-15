//! Compile-checked tests backing the documentation snippets.

use laravel::{
    Application,
    validation::{Rule, Rules},
};
use laravel_rust_jmespath::{
    DebugRuntime, Expression, FunctionRegistry, JmesPath, JmesPathConfig, JmesPathError, JmesPathRule,
    JmesPathServiceProvider, LimitKind, Limits, Runtime, search, search_with_limits,
    serde_json::{Value, json},
};

#[test]
fn queries_guide_snippets_pass() -> Result<(), JmesPathError> {
    // let binding snippet
    let data = json!({
        "want": "active",
        "items": [
            {"name": "api", "state": "active"},
            {"name": "worker", "state": "paused"}
        ]
    });
    let result = search("let $s = want in items[?state == $s].name", &data)?;
    assert_eq!(result, json!(["api"]));

    // custom function snippet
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

    // debug runtime snippet
    let debug = DebugRuntime::new();
    let report = debug.inspect("users[0].name", &json!({"users": [{"name": "Ada"}]}))?;
    assert_eq!(report.result(), &json!("Ada"));
    assert!(!report.tokens().is_empty());
    let text = report.format_text();
    assert!(text.contains("Tokens") && text.contains("AST"));
    Ok(())
}

#[test]
fn home_and_configuration_snippets_pass() -> Result<(), JmesPathError> {
    let limits = Limits::default()
        .with_max_expression_bytes(1024)
        .with_max_eval_steps(5_000)
        .with_max_output_bytes(64 * 1024);
    let out = match search_with_limits("items[*].id", &json!({"items": [{"id": 1}]}), limits) {
        Err(JmesPathError::LimitExceeded {
            limit: LimitKind::EvalSteps,
            ..
        }) => json!(null),
        other => other?,
    };
    assert_eq!(out, json!([1]));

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
        providers
            .add(JmesPathServiceProvider::new().with_limits(Limits::default().with_max_eval_steps(10_000)));
    });

    let strict = Limits::default()
        .with_max_expression_bytes(512)
        .with_max_ast_depth(16);
    let _rules = Rules::new().field(
        "filter",
        [
            Rule::required(),
            JmesPathRule::new()
                .with_limits(strict)
                .message("Enter a valid JMESPath expression for :attribute."),
        ],
    );
    Ok(())
}

#[tokio::test]
async fn cookbook_recipe_1_api_validation_and_search() -> laravel::Result<()> {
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
            Err(JmesPathError::LimitExceeded {
                limit: LimitKind::EvalSteps,
                ..
            }) => Err("query exceeded evaluation budget".into()),
            Err(_) => Err("query evaluation failed".into()),
        }
    }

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

#[test]
fn cookbook_recipe_2_webhook_extractor() -> Result<(), JmesPathError> {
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

#[tokio::test]
async fn cookbook_recipe_3_custom_provider_function() -> laravel::Result<()> {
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

#[test]
fn cookbook_recipe_4_debug_report() -> Result<(), JmesPathError> {
    let service = JmesPath::new();
    let data = json!({"items": [{"sku": "A1"}, {"sku": "B2"}]});
    let report = service.debug("items[*].sku | [0]", &data)?;
    assert_eq!(report.result(), &json!("A1"));
    assert!(report.format_text().contains("Result"));
    Ok(())
}
