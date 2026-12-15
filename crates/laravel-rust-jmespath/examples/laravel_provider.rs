//! Configure the application service and validate a query field.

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
