/// Resource budgets for untrusted queries.
///
/// Depth limits above 96 use a ceiling of 96 to protect the native stack.
/// A zero cache limit disables caching.
///
/// ```
/// use laravel_rust_jmespath_core::Limits;
/// let limits = Limits::default().with_max_cache_entries(0);
/// assert_eq!(limits.max_cache_entries(), 0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    max_expression_bytes: usize,
    max_tokens: usize,
    max_ast_depth: usize,
    max_ast_nodes: usize,
    max_eval_depth: usize,
    max_eval_steps: usize,
    max_output_values: usize,
    max_output_bytes: usize,
    max_cache_entries: usize,
    max_cache_bytes: usize,
}

/// Implementation ceiling for recursive operations.
pub(crate) const STACK_DEPTH: usize = 96;

/// Default maximum UTF-8 bytes per expression.
pub const DEFAULT_MAX_EXPRESSION_BYTES: usize = 16 * 1024;

/// Default maximum tokens per expression, including EOF.
pub const DEFAULT_MAX_TOKENS: usize = 4_096;

/// Default maximum levels of parser, AST or literal nesting.
pub const DEFAULT_MAX_AST_DEPTH: usize = 64;

/// Default maximum AST and embedded JSON literal nodes.
pub const DEFAULT_MAX_AST_NODES: usize = 2_048;

/// Default maximum levels of evaluation or JSON traversal.
pub const DEFAULT_MAX_EVAL_DEPTH: usize = 64;

/// Default maximum operations per evaluation.
pub const DEFAULT_MAX_EVAL_STEPS: usize = 100_000;

/// Default maximum JSON nodes per materialized value and intermediate allocation budget.
pub const DEFAULT_MAX_OUTPUT_VALUES: usize = 65_536;

/// Default maximum compact JSON bytes per materialized value and intermediate allocation budget.
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Default maximum cached expressions, matching PHP’s `JmesPath\AstRuntime`.
pub const DEFAULT_MAX_CACHE_ENTRIES: usize = 1_024;

/// Default aggregate weight budget for PHP's `JmesPath\AstRuntime` cache equivalent, in bytes.
pub const DEFAULT_MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_expression_bytes: DEFAULT_MAX_EXPRESSION_BYTES,
            max_tokens: DEFAULT_MAX_TOKENS,
            max_ast_depth: DEFAULT_MAX_AST_DEPTH,
            max_ast_nodes: DEFAULT_MAX_AST_NODES,
            max_eval_depth: DEFAULT_MAX_EVAL_DEPTH,
            max_eval_steps: DEFAULT_MAX_EVAL_STEPS,
            max_output_values: DEFAULT_MAX_OUTPUT_VALUES,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_cache_entries: DEFAULT_MAX_CACHE_ENTRIES,
            max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
        }
    }
}

impl Limits {
    /// Returns the configured maximum UTF-8 bytes per expression.
    pub const fn max_expression_bytes(&self) -> usize {
        self.max_expression_bytes
    }

    /// Sets the maximum UTF-8 bytes per expression.
    pub const fn with_max_expression_bytes(mut self, max: usize) -> Self {
        self.max_expression_bytes = max;
        self
    }

    /// Returns the configured maximum tokens per expression, including EOF.
    pub const fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    /// Sets the maximum tokens per expression, including EOF.
    pub const fn with_max_tokens(mut self, max: usize) -> Self {
        self.max_tokens = max;
        self
    }

    /// Returns the configured maximum levels of parser, AST or literal nesting.
    pub const fn max_ast_depth(&self) -> usize {
        self.max_ast_depth
    }

    /// Sets the maximum levels of parser, AST or literal nesting.
    pub const fn with_max_ast_depth(mut self, max: usize) -> Self {
        self.max_ast_depth = max;
        self
    }

    /// Returns the configured maximum AST and embedded JSON literal nodes.
    pub const fn max_ast_nodes(&self) -> usize {
        self.max_ast_nodes
    }

    /// Sets the maximum AST and embedded JSON literal nodes.
    pub const fn with_max_ast_nodes(mut self, max: usize) -> Self {
        self.max_ast_nodes = max;
        self
    }

    /// Returns the configured maximum levels of evaluation or JSON traversal.
    pub const fn max_eval_depth(&self) -> usize {
        self.max_eval_depth
    }

    /// Sets the maximum levels of evaluation or JSON traversal.
    pub const fn with_max_eval_depth(mut self, max: usize) -> Self {
        self.max_eval_depth = max;
        self
    }

    /// Returns the configured maximum operations per evaluation.
    pub const fn max_eval_steps(&self) -> usize {
        self.max_eval_steps
    }

    /// Sets the maximum operations per evaluation.
    pub const fn with_max_eval_steps(mut self, max: usize) -> Self {
        self.max_eval_steps = max;
        self
    }

    /// Returns the configured maximum JSON nodes per materialized value and intermediate allocation budget.
    pub const fn max_output_values(&self) -> usize {
        self.max_output_values
    }

    /// Sets the maximum JSON nodes per materialized value and intermediate allocation budget.
    pub const fn with_max_output_values(mut self, max: usize) -> Self {
        self.max_output_values = max;
        self
    }

    /// Returns the configured maximum compact JSON bytes per materialized value and intermediate allocation budget.
    pub const fn max_output_bytes(&self) -> usize {
        self.max_output_bytes
    }

    /// Sets the maximum compact JSON bytes per materialized value and intermediate allocation budget.
    pub const fn with_max_output_bytes(mut self, max: usize) -> Self {
        self.max_output_bytes = max;
        self
    }

    /// Returns the configured maximum cached expressions, matching PHP’s `JmesPath\AstRuntime`.
    pub const fn max_cache_entries(&self) -> usize {
        self.max_cache_entries
    }

    /// Sets the maximum cached expressions, matching PHP’s `JmesPath\AstRuntime`.
    pub const fn with_max_cache_entries(mut self, max: usize) -> Self {
        self.max_cache_entries = max;
        self
    }

    /// Returns the aggregate weight budget for cached expressions. Zero disables caching.
    pub const fn max_cache_bytes(&self) -> usize {
        self.max_cache_bytes
    }

    /// Sets the aggregate weight budget in bytes for PHP's `JmesPath\AstRuntime` cache equivalent.
    ///
    /// ```
    /// use laravel_rust_jmespath_core::Limits;
    /// assert_eq!(Limits::default().with_max_cache_bytes(0).max_cache_bytes(), 0);
    /// ```
    pub const fn with_max_cache_bytes(mut self, max: usize) -> Self {
        self.max_cache_bytes = max;
        self
    }

    pub(crate) fn ast_depth(self) -> usize {
        self.max_ast_depth.min(STACK_DEPTH)
    }

    pub(crate) fn eval_depth(self) -> usize {
        self.max_eval_depth.min(STACK_DEPTH)
    }
}
