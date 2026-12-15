use std::sync::Arc;

use serde_json::Value;

use crate::{DebugReport, Expression, JmesPathError, Limits, Runtime};

/// Shared JMESPath service for Laravel, corresponding to PHP's `JmesPath\AstRuntime`.
///
/// Clones share a runtime and its compiled-expression cache.
///
/// ```
/// use laravel_rust_jmespath::{JmesPath, serde_json::json};
/// # fn main() -> Result<(), laravel_rust_jmespath::JmesPathError> {
/// let queries = JmesPath::new();
/// assert_eq!(queries.search("name", &json!({"name": "sample"}))?, json!("sample"));
/// assert_eq!(queries.clone().cache_len(), 1);
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct JmesPath {
    runtime: Arc<Runtime>,
}

impl JmesPath {
    /// Creates a service with default limits and built-in functions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wraps a runtime, such as a [`Runtime::with_registry`] with custom PHP-style functions.
    pub fn from_runtime(runtime: impl Into<Arc<Runtime>>) -> Self {
        Self {
            runtime: runtime.into(),
        }
    }

    /// Creates a service with explicit limits, for example to disable caching via
    /// [`Limits::with_max_cache_entries`].
    pub fn with_limits(limits: Limits) -> Self {
        Self::from_runtime(Runtime::with_limits(limits))
    }

    /// Evaluates a query such as `users[*].name`. PHP equivalent: `JmesPath\search`.
    pub fn search(&self, expression: &str, data: &Value) -> Result<Value, JmesPathError> {
        self.runtime.search(expression, data)
    }

    /// Compiles and caches a query such as `users[0]`. PHP equivalent: the compilation
    /// performed by `JmesPath\AstRuntime::__invoke`.
    pub fn compile(&self, expression: &str) -> Result<Arc<Expression>, JmesPathError> {
        self.runtime.compile(expression)
    }

    /// Inspects a query and its evaluation, for example to view its tokens with
    /// [`DebugReport::tokens`]. PHP equivalent: `JmesPath\DebugRuntime::__invoke`.
    pub fn debug(&self, expression: &str, data: &Value) -> Result<DebugReport, JmesPathError> {
        self.runtime.inspect(expression, data)
    }

    /// Returns active resource limits, for example the query byte budget.
    pub fn limits(&self) -> Limits {
        self.runtime.limits()
    }

    /// Counts cached queries, which is zero when caching is disabled.
    pub fn cache_len(&self) -> usize {
        self.runtime.cache_len()
    }

    /// Drops the compiled queries shared by this service and its clones.
    pub fn clear_cache(&self) {
        self.runtime.clear_cache();
    }

    /// Borrows the underlying runtime, for example to call [`Runtime::inspect`].
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }
}

impl Default for JmesPath {
    fn default() -> Self {
        Self::from_runtime(Runtime::new())
    }
}
