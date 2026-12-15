use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, RwLock};

use serde_json::Value;

use crate::{Expression, FunctionRegistry, JmesPathError, Limits, TreeInterpreter};

/// Evaluates a query with default limits, corresponding to PHP's `JmesPath\search`.
pub fn search(expression: &str, data: &Value) -> Result<Value, JmesPathError> {
    search_with_limits(expression, data, Limits::default())
}

/// Evaluates a query with explicit resource limits, corresponding to PHP's `JmesPath\search`.
pub fn search_with_limits(expression: &str, data: &Value, limits: Limits) -> Result<Value, JmesPathError> {
    Expression::compile_with_limits(expression, limits)?.search(data)
}

/// A thread-safe compiled-expression cache, corresponding to PHP's `JmesPath\AstRuntime`.
///
/// ```
/// use laravel_rust_jmespath_core::Runtime;
/// use serde_json::json;
/// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
/// let runtime = Runtime::new();
/// assert_eq!(runtime.search("name", &json!({"name": "sample"}))?, json!("sample"));
/// assert_eq!(runtime.cache_len(), 1);
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct Runtime {
    limits: Limits,
    interpreter: TreeInterpreter,
    cache: RwLock<HashMap<String, Arc<Expression>>>,
}

impl Runtime {
    /// Creates a runtime with default resource limits and functions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a runtime with explicit limits.
    pub fn with_limits(limits: Limits) -> Self {
        Self::with_limits_and_registry(limits, FunctionRegistry::new())
    }

    /// Creates a runtime with a custom function registry and default limits.
    pub fn with_registry(registry: FunctionRegistry) -> Self {
        Self::with_limits_and_registry(Limits::default(), registry)
    }

    /// Creates a runtime with explicit limits and a custom function registry.
    pub fn with_limits_and_registry(limits: Limits, registry: FunctionRegistry) -> Self {
        Self {
            limits,
            interpreter: TreeInterpreter::with_limits_and_registry(limits, registry),
            cache: RwLock::default(),
        }
    }

    /// Returns this runtime's limits.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// Returns the number of compiled expressions in the cache.
    pub fn cache_len(&self) -> usize {
        self.cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Drops this runtime’s cached expressions.
    pub fn clear_cache(&self) {
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// Returns a compiled query, caching it when caching is enabled.
    pub fn compile(&self, expression: &str) -> Result<Arc<Expression>, JmesPathError> {
        let max = self.limits.max_cache_entries();
        if max != 0 {
            // Validate length before hashing user input.
            crate::budget::check(
                expression.len(),
                self.limits.max_expression_bytes(),
                crate::LimitKind::ExpressionBytes,
            )?;
            let cache = self
                .cache
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(compiled) = cache.get(expression) {
                return Ok(compiled.clone());
            }
        }
        let compiled = Arc::new(Expression::compile_with_limits(expression, self.limits)?);
        if max == 0 {
            return Ok(compiled);
        }
        let mut cache = self
            .cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = cache.get(expression) {
            return Ok(existing.clone());
        }
        if cache.len() >= max {
            cache.clear();
        }
        cache.insert(expression.to_owned(), compiled.clone());
        Ok(compiled)
    }

    /// Evaluates a cached query, corresponding to PHP's `JmesPath\AstRuntime::__invoke`.
    pub fn search(&self, expression: &str, data: &Value) -> Result<Value, JmesPathError> {
        let compiled = self.compile(expression)?;
        self.evaluate(&compiled, data)
    }

    pub(crate) fn evaluate(&self, expression: &Expression, data: &Value) -> Result<Value, JmesPathError> {
        self.interpreter.visit(expression.ast(), data)
    }
}

impl fmt::Debug for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runtime")
            .field("limits", &self.limits)
            .field("cache_len", &self.cache_len())
            .finish_non_exhaustive()
    }
}
