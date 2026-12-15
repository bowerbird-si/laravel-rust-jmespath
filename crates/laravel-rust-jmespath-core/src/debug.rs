use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::budget::Budget;
use crate::value::Datum;
use crate::{Ast, Expression, FunctionRegistry, JmesPathError, Lexer, Limits, Runtime, Token};

/// Inspects queries, corresponding to PHP's `JmesPath\DebugRuntime`.
///
/// ```
/// use laravel_rust_jmespath_core::DebugRuntime;
/// use serde_json::json;
/// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
/// let report = DebugRuntime::new().inspect("name", &json!({"name": "sample"}))?;
/// assert_eq!(report.result(), &json!("sample"));
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct DebugRuntime {
    runtime: Runtime,
}

impl DebugRuntime {
    /// Creates a debug runtime with default limits and functions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a debug runtime using the supplied cached runtime.
    pub const fn with_runtime(runtime: Runtime) -> Self {
        Self { runtime }
    }

    /// Creates a debug runtime with a custom function registry.
    pub fn with_registry(registry: FunctionRegistry) -> Self {
        Self::with_runtime(Runtime::with_registry(registry))
    }

    /// Creates a debug runtime with explicit limits.
    pub fn with_limits(limits: Limits) -> Self {
        Self::with_runtime(Runtime::with_limits(limits))
    }

    /// Captures the query, tokens, AST, input, result and elapsed time.
    pub fn inspect(&self, expression: &str, data: &Value) -> Result<DebugReport, JmesPathError> {
        self.runtime.inspect(expression, data)
    }
}

impl Runtime {
    /// Inspects a query using this runtime's limits, cache and function registry.
    /// PHP equivalent: `JmesPath\DebugRuntime::__invoke`. See [`DebugRuntime`] for an example.
    pub fn inspect(&self, expression: &str, data: &Value) -> Result<DebugReport, JmesPathError> {
        let start = Instant::now();
        let compiled = self.compile(expression)?;
        let tokens = Lexer::with_limits(self.limits()).tokenize(expression)?;
        let input = Datum::Json(data).to_json(&Budget::new(self.limits()))?;
        let result = self.evaluate(&compiled, data)?;
        Ok(DebugReport {
            compiled,
            tokens,
            input,
            result,
            elapsed: start.elapsed(),
        })
    }
}

/// Diagnostic output corresponding to PHP's `JmesPath\DebugRuntime::__invoke`.
#[derive(Debug, Clone)]
pub struct DebugReport {
    compiled: Arc<Expression>,
    tokens: Vec<Token>,
    input: Value,
    result: Value,
    elapsed: Duration,
}

impl DebugReport {
    /// Returns the original query text.
    pub fn expression(&self) -> &str {
        self.compiled.as_str()
    }

    /// Returns the tokens reported by PHP's `JmesPath\Lexer::tokenize` equivalent.
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Returns the compiled tree.
    pub fn ast(&self) -> &Ast {
        self.compiled.ast()
    }

    /// Returns the original JSON document.
    pub const fn data(&self) -> &Value {
        &self.input
    }

    /// Returns the evaluation result.
    pub const fn result(&self) -> &Value {
        &self.result
    }

    /// Returns the time spent inspecting the query.
    pub const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Renders the Expression, Tokens, AST, Data, Result and Time sections.
    pub fn format_text(&self) -> String {
        format!(
            "Expression\n{}\n\nTokens\n{:?}\n\nAST\n{:?}\n\nData\n{}\n\nResult\n{}\n\nTime\n{:?}\n",
            self.expression(),
            self.tokens,
            self.ast(),
            self.input,
            self.result,
            self.elapsed
        )
    }
}
