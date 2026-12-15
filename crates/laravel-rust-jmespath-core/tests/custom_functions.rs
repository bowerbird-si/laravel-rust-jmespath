//! Custom function registration and dispatch.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel_rust_jmespath_core::{DebugRuntime, FunctionRegistry, JmesPathError, Runtime};
use serde_json::{Value, json};

#[test]
fn registered_function_is_available_in_runtime_and_debug_report() {
    let mut registry = FunctionRegistry::new();
    registry
        .register("label", |args| Ok(json!(format!("item-{}", args[0]))))
        .unwrap();
    assert!(registry.contains("label"));
    assert!(registry.contains("length"));
    assert!(!registry.contains("missing"));
    let data = json!({"items": [1, 2]});
    let expression = "map(&label(@), items)";
    let runtime = Runtime::with_registry(registry.clone());
    assert_eq!(
        runtime.search(expression, &data).unwrap(),
        json!(["item-1", "item-2"])
    );
    let debug = DebugRuntime::with_registry(registry);
    let report = debug.inspect(expression, &data).unwrap();
    assert_eq!(report.result(), &json!(["item-1", "item-2"]));
    assert_eq!(report.data(), &data);
    assert_eq!(report.expression(), expression);
    assert!(
        report
            .format_text()
            .contains("\nResult\n[\"item-1\",\"item-2\"]\n")
    );
}

#[test]
fn registry_rejects_illegal_identifiers_and_propagates_callback_errors() {
    let mut registry = FunctionRegistry::new();
    for name in ["", "1bad", "bad-name", "bad.name", "é", "bad name"] {
        assert!(matches!(
            registry.register(name, |_| Ok(Value::Null)),
            Err(JmesPathError::InvalidValue { .. })
        ));
    }
    registry
        .register("_handler2", |_| {
            Err(JmesPathError::Runtime {
                message: "callback failed".to_owned(),
            })
        })
        .unwrap();
    let runtime = Runtime::with_registry(registry);
    assert_eq!(
        runtime
            .search("_handler2()", &Value::Null)
            .unwrap_err()
            .to_string(),
        "callback failed"
    );
}

#[test]
fn custom_json_results_and_ordering_keys_follow_native_rules() {
    let mut registry = FunctionRegistry::new();
    registry
        .register("objects", |_| {
            Ok(json!([{"id":2,"k":1},{"id":1,"k":1},{"id":3,"k":3}]))
        })
        .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    registry
        .register("counted", move |args| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(args[0].clone())
        })
        .unwrap();
    let runtime = Runtime::with_registry(registry);
    let query = "sort_by(objects(), &counted(k))[*].id";
    assert_eq!(runtime.search(query, &Value::Null).unwrap(), json!([2, 1, 3]));
    assert_eq!(calls.swap(0, Ordering::Relaxed), 3);
    assert_eq!(
        runtime
            .search("min_by(objects(), &counted(k)).id", &Value::Null)
            .unwrap(),
        json!(2)
    );
    assert_eq!(calls.swap(0, Ordering::Relaxed), 3);
    assert_eq!(
        runtime
            .search("max_by(reverse(objects()), &counted(`0`)).id", &Value::Null)
            .unwrap(),
        json!(3)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 3);
}
