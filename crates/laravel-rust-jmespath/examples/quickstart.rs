//! Query JSON and reuse compiled JMESPath expressions.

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
