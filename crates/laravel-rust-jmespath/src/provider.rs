use std::sync::Arc;

use laravel::{
    config::{Config, Env},
    container::{Container, Registrar},
    foundation::ServiceProvider,
};
use serde_json::Value;

use crate::{FunctionRegistry, JmesPath, JmesPathConfig, JmesPathError, Limits, Runtime};

type Callback = Arc<dyn Fn(&[Value]) -> Result<Value, JmesPathError> + Send + Sync>;

/// Registers a shared [`JmesPath`] service per Laravel application.
///
/// The runtime wraps the equivalent of PHP's `JmesPath\AstRuntime`. Laravel
/// resolves it during startup to catch configuration and registration errors.
///
/// ```
/// use laravel::Application;
/// use laravel_rust_jmespath::JmesPathServiceProvider;
///
/// let _builder = Application::configure().with_providers(|providers| {
///     providers.add(JmesPathServiceProvider::new());
/// });
/// ```
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct JmesPathServiceProvider {
    limits: Option<Limits>,
    functions: Vec<(String, Callback)>,
}

impl JmesPathServiceProvider {
    /// Creates a provider that reads [`JmesPathConfig`] and installs built-in functions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Overrides the configured resource limits, for example to disable the query cache.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Registers a custom function during startup, for example
    /// `.function("answer", |_| Ok(serde_json::json!(42)))`.
    #[must_use]
    pub fn function(
        mut self,
        name: impl Into<String>,
        callback: impl Fn(&[Value]) -> Result<Value, JmesPathError> + Send + Sync + 'static,
    ) -> Self {
        self.functions.push((name.into(), Arc::new(callback)));
        self
    }
}

impl ServiceProvider for JmesPathServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let limits = self.limits;
        let functions: Arc<[(String, Callback)]> = self.functions.clone().into();
        app.singleton(move |app: Container| {
            let functions = Arc::clone(&functions);
            async move {
                let config = app.config().section::<JmesPathConfig>();
                let limits = match limits {
                    Some(limits) => config.validate_message().map(|()| limits),
                    None => config.to_limits(),
                }
                .map_err(|error| laravel::abort_with(500, error.to_string()))?;

                let mut registry = FunctionRegistry::new();
                for (name, callback) in functions.iter() {
                    let callback = Arc::clone(callback);
                    registry
                        .register(name, move |values| callback(values))
                        .map_err(|error| laravel::abort_with(500, error.to_string()))?;
                }
                Ok(JmesPath::from_runtime(Runtime::with_limits_and_registry(
                    limits, registry,
                )))
            }
        });
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.resolve::<JmesPath>().await?;
        Ok(())
    }
}
