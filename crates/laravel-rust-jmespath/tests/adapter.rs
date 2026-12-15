//! Laravel configuration, service registration and query validation.

use std::sync::Arc;

use laravel::{
    Application,
    config::Env,
    validation::{Rule, Rules, ValidationError},
};
use laravel_rust_jmespath::{
    DEFAULT_VALIDATION_MESSAGE, JmesPath, JmesPathConfig, JmesPathError, JmesPathRule,
    JmesPathServiceProvider, LimitKind, Limits, Runtime,
};
use serde_json::{Map, Value, json};

const POSITIVE_LIMITS: [&str; 8] = [
    "JMESPATH_MAX_EXPRESSION_BYTES",
    "JMESPATH_MAX_TOKENS",
    "JMESPATH_MAX_AST_DEPTH",
    "JMESPATH_MAX_AST_NODES",
    "JMESPATH_MAX_EVAL_DEPTH",
    "JMESPATH_MAX_EVAL_STEPS",
    "JMESPATH_MAX_OUTPUT_VALUES",
    "JMESPATH_MAX_OUTPUT_BYTES",
];
const CACHE_LIMIT: &str = "JMESPATH_MAX_CACHE_ENTRIES";
const CACHE_BYTES: &str = "JMESPATH_MAX_CACHE_BYTES";
const MESSAGE: &str = "JMESPATH_VALIDATION_MESSAGE";

fn application(env: Env, provider: Option<JmesPathServiceProvider>) -> Application {
    Application::configure()
        .replace_env(env)
        .with_providers(|providers| {
            if let Some(provider) = provider {
                providers.add(provider);
            }
        })
        .create()
}

fn input(value: Value) -> Map<String, Value> {
    Map::from_iter([("query".into(), value)])
}

fn rules(rule: JmesPathRule) -> Rules {
    Rules::new().field("query", [Rule::from(rule)])
}

fn query_errors(result: Result<(), ValidationError>) -> Vec<String> {
    let Err(ValidationError::Invalid(errors)) = result else {
        panic!("expected Laravel validation errors, got {result:?}");
    };
    errors.errors()["query"].clone()
}

#[test]
fn config_defaults_match_the_core_limits() {
    for config in [
        JmesPathConfig::default(),
        JmesPathConfig::from_env(&Env::default()),
    ] {
        assert_eq!(config.to_limits().unwrap(), Limits::default());
        assert_eq!(config.validation_message, DEFAULT_VALIDATION_MESSAGE);
    }
}

#[test]
fn env_overrides_every_limit_and_the_message() {
    let env = POSITIVE_LIMITS
        .into_iter()
        .zip(["512", "128", "10", "20", "12", "200", "64", "1024"])
        .chain([
            (CACHE_LIMIT, "0"),
            (CACHE_BYTES, "2048"),
            (MESSAGE, "Check :attribute."),
        ])
        .collect();
    let config = JmesPathConfig::from_env(&env);
    assert_eq!(
        config.to_limits().unwrap(),
        Limits::default()
            .with_max_expression_bytes(512)
            .with_max_tokens(128)
            .with_max_ast_depth(10)
            .with_max_ast_nodes(20)
            .with_max_eval_depth(12)
            .with_max_eval_steps(200)
            .with_max_output_values(64)
            .with_max_output_bytes(1024)
            .with_max_cache_entries(0)
            .with_max_cache_bytes(2048)
    );
    assert_eq!(config.validation_message, "Check :attribute.");
}

#[test]
fn malformed_env_limits_are_reported_by_config_validation() {
    for key in POSITIVE_LIMITS.into_iter().chain([CACHE_LIMIT, CACHE_BYTES]) {
        for value in ["abc", "-5", "99999999999999999999999999999999999"] {
            let config = JmesPathConfig::from_env(&[(key, value)].into_iter().collect());
            let error = config.validate().unwrap_err();
            assert!(error.to_string().contains(key), "{error}");
            assert_eq!(config.to_limits().unwrap_err(), error);
        }
    }
}

#[test]
fn zero_positive_limits_and_blank_messages_are_rejected() {
    for key in POSITIVE_LIMITS {
        let config = JmesPathConfig::from_env(&[(key, "0")].into_iter().collect());
        let error = config.to_limits().unwrap_err();
        assert!(error.to_string().contains(key), "{error}");
    }
    let mut config = JmesPathConfig::from_env(&[(MESSAGE, " ")].into_iter().collect());
    assert!(config.validate().is_err());
    config.validation_message.clear();
    assert!(config.validate().is_err());
}

#[tokio::test]
async fn provider_boots_one_shared_service_with_custom_functions() {
    let prefix = String::from("id:");
    let provider = JmesPathServiceProvider::new()
        .function("with_prefix", move |values| {
            Ok(json!(format!("{prefix}{}", values[0])))
        })
        .function("answer", |_| Ok(json!(42)));
    let app = application([(CACHE_LIMIT, "4")].into_iter().collect(), Some(provider));
    app.boot().await.unwrap();

    let service = app.resolve::<JmesPath>().await;
    let same_service = app.resolve::<JmesPath>().await;
    assert!(std::ptr::eq(&*service, &*same_service));
    assert_eq!(service.limits().max_cache_entries(), 4);
    let query = "with_prefix(answer())";
    assert_eq!(service.search(query, &Value::Null).unwrap(), json!("id:42"));
    assert_eq!(
        service.debug(query, &Value::Null).unwrap().result(),
        &json!("id:42")
    );
    assert_eq!(service.cache_len(), 1);
}

#[tokio::test]
async fn provider_rejects_invalid_functions_at_boot() {
    for name in ["", "broken-name", "9name"] {
        let provider = JmesPathServiceProvider::new().function(name, |_| Ok(Value::Null));
        let error = application(Env::default(), Some(provider))
            .boot()
            .await
            .unwrap_err();
        assert_eq!(error.status().as_u16(), 500);
        assert!(
            format!("{error:#}").contains("Invalid function name"),
            "{error:#}"
        );
    }
}

#[tokio::test]
async fn provider_rejects_invalid_config_at_boot() {
    for (key, value) in [(CACHE_LIMIT, "-5"), ("JMESPATH_MAX_TOKENS", "0"), (MESSAGE, " ")] {
        let env = [(key, value)].into_iter().collect();
        let error = application(env, Some(JmesPathServiceProvider::new()))
            .boot()
            .await
            .unwrap_err();
        assert_eq!(error.status().as_u16(), 500);
        assert!(format!("{error:#}").contains(key), "{error:#}");
    }
}

#[tokio::test]
async fn provider_limits_override_environment_limits() {
    let limits = Limits::default()
        .with_max_expression_bytes(3)
        .with_max_cache_entries(0);
    let env = [("JMESPATH_MAX_EXPRESSION_BYTES", "1"), (CACHE_LIMIT, "abc")]
        .into_iter()
        .collect();
    let app = application(env, Some(JmesPathServiceProvider::new().with_limits(limits)));
    app.boot().await.unwrap();
    let service = app.resolve::<JmesPath>().await;
    assert_eq!(service.limits(), limits);
    assert!(service.compile("foo").is_ok());
    assert!(service.compile("long").is_err());
    assert_eq!(service.cache_len(), 0);
}

#[tokio::test]
async fn rule_validates_syntax_and_accepts_jep_18_let_expressions() {
    let rules = rules(JmesPathRule::new());
    for valid in ["items[*].name", "let $item = items[0] in $item.name"] {
        assert!(rules.validate(&input(json!(valid))).await.is_ok(), "{valid}");
    }
    for invalid in [
        json!("items["),
        json!(42),
        json!(false),
        json!(["items"]),
        json!({}),
    ] {
        assert_eq!(
            query_errors(rules.validate(&input(invalid)).await),
            [DEFAULT_VALIDATION_MESSAGE.replace(":attribute", "query")]
        );
    }
    let limited = JmesPathRule::new().with_limits(Limits::default().with_max_expression_bytes(4));
    let limited = Rules::new().field("query", [Rule::from(limited)]);
    assert!(limited.validate(&input(json!("name"))).await.is_ok());
    assert_eq!(
        query_errors(limited.validate(&input(json!("names"))).await),
        [DEFAULT_VALIDATION_MESSAGE.replace(":attribute", "query")]
    );
}

#[tokio::test]
async fn rule_leaves_missing_null_and_empty_values_to_required() {
    let optional = rules(JmesPathRule::new());
    let required = Rules::new().field("query", [Rule::required(), JmesPathRule::new().into()]);
    for value in [Map::new(), input(Value::Null), input(json!(""))] {
        assert!(optional.validate(&value).await.is_ok());
        assert_eq!(
            query_errors(required.validate(&value).await),
            ["The query field is required."]
        );
    }
}

#[tokio::test]
async fn rule_uses_container_limits_and_configured_message_with_local_overrides() {
    let env = [
        ("JMESPATH_MAX_EXPRESSION_BYTES", "4"),
        (MESSAGE, "Check :attribute."),
    ]
    .into_iter()
    .collect();
    let app = application(env, Some(JmesPathServiceProvider::new()));
    app.boot().await.unwrap();

    app.scope(async || {
        let shared = rules(JmesPathRule::new());
        assert!(shared.validate(&input(json!("name"))).await.is_ok());
        assert_eq!(
            query_errors(shared.validate(&input(json!("names"))).await),
            ["Check query."]
        );

        let local = rules(JmesPathRule::new().with_limits(Limits::default()));
        assert!(local.validate(&input(json!("names"))).await.is_ok());

        for custom in [
            JmesPathRule::new().with_message("Enter :attribute.").into(),
            JmesPathRule::new()
                .with_message("Previous.")
                .message("Enter :attribute."),
        ] {
            let rules = Rules::new().field("query", [custom]);
            assert_eq!(
                query_errors(rules.validate(&input(json!("["))).await),
                ["Enter query."]
            );
        }
    })
    .await;
}

#[tokio::test]
async fn rule_falls_back_to_defaults_inside_app_without_provider() {
    application(Env::default(), None)
        .scope(async || {
            let rules = rules(JmesPathRule::new());
            assert!(rules.validate(&input(json!("name"))).await.is_ok());
            assert_eq!(
                query_errors(rules.validate(&input(json!("["))).await),
                [DEFAULT_VALIDATION_MESSAGE.replace(":attribute", "query")]
            );
        })
        .await;
}

#[test]
fn service_search_compile_debug_and_clones_share_the_runtime() {
    let runtime = Arc::new(Runtime::new());
    let service = JmesPath::from_runtime(Arc::clone(&runtime));
    assert!(std::ptr::eq(service.runtime(), runtime.as_ref()));
    let data = json!({"name": "sample"});
    let query = "name";

    let compiled = service.compile(query).unwrap();
    assert!(Arc::ptr_eq(&compiled, &service.clone().compile(query).unwrap()));
    assert_eq!(compiled.as_str(), query);
    assert_eq!(service.search(query, &data).unwrap(), json!("sample"));

    let report = service.debug(query, &data).unwrap();
    assert_eq!(report.expression(), query);
    assert_eq!(report.data(), &data);
    assert_eq!(report.result(), &json!("sample"));
    assert!(!report.tokens().is_empty());
    assert_eq!(service.cache_len(), 1);

    service.clone().clear_cache();
    assert_eq!(runtime.cache_len(), 0);
    assert_eq!(compiled.search(&data).unwrap(), json!("sample"));

    let uncached = JmesPath::with_limits(Limits::default().with_max_cache_entries(0));
    assert_eq!(uncached.search(query, &data).unwrap(), json!("sample"));
    assert_eq!(uncached.cache_len(), 0);
}

#[test]
fn serde_private_literal_keys_remain_plain_object_keys() {
    let limits = Limits::default().with_max_ast_depth(2).with_max_ast_nodes(2);
    for (key, text) in [
        ("$serde_json::private::RawValue", "[[[[[[[[[[1]]]]]]]]]]"),
        ("$serde_json::private::Number", "1e999"),
    ] {
        let query = format!(r#"`{{"{key}":"{text}"}}`"#);
        let service = JmesPath::with_limits(limits);
        let compiled = service.compile(&query).unwrap();
        let actual = compiled.search(&Value::Null).unwrap();
        let expected = Value::Object(Map::from_iter([(key.to_owned(), json!(text))]));
        assert_eq!(actual, expected);

        for (tightened, limit) in [
            (limits.with_max_ast_depth(1), LimitKind::AstDepth),
            (limits.with_max_ast_nodes(1), LimitKind::AstNodes),
        ] {
            assert_eq!(
                JmesPath::with_limits(tightened).compile(&query).unwrap_err(),
                JmesPathError::LimitExceeded { limit, max: 1 }
            );
        }
    }
}

#[tokio::test]
async fn provider_applies_cache_byte_budget() {
    let provider = JmesPathServiceProvider::new();
    let app = application([(CACHE_BYTES, "1600")].into_iter().collect(), Some(provider));
    app.boot().await.unwrap();
    let service = app.resolve::<JmesPath>().await;
    assert_eq!(service.limits().max_cache_bytes(), 1_600);

    let first = service.compile("foo").unwrap();
    service.compile("bar").unwrap();
    let oversized = format!("'{}'", "x".repeat(1_024));
    service.compile(&oversized).unwrap();
    assert_eq!(service.cache_len(), 2);
    assert!(Arc::ptr_eq(&first, &service.compile("foo").unwrap()));
    service.compile("baz").unwrap();
    assert_eq!(service.cache_len(), 1);

    let provider = JmesPathServiceProvider::new();
    let app = application([(CACHE_BYTES, "0")].into_iter().collect(), Some(provider));
    app.boot().await.unwrap();
    let uncached = app.resolve::<JmesPath>().await;
    assert!(!Arc::ptr_eq(
        &uncached.compile("foo").unwrap(),
        &uncached.compile("foo").unwrap()
    ));
    assert_eq!(uncached.cache_len(), 0);
}
