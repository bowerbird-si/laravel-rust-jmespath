use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::{JmesPathError, Limits, Parser, TreeInterpreter};

/// Comparison operators parsed by PHP's `JmesPath\Parser`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub enum Comparator {
    /// Equal.
    Equal,
    /// Unequal.
    NotEqual,
    /// Less than.
    Less,
    /// Less than or equal.
    LessEqual,
    /// Greater than.
    Greater,
    /// Greater than or equal.
    GreaterEqual,
}

/// An expression tree produced by PHP's `JmesPath\Parser::parse`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub enum Ast {
    /// Looks up a field in the current object.
    Field(String),
    /// The current value.
    Current,
    /// A JSON literal.
    Literal(Value),
    /// Looks up a lexical binding.
    Variable(String),
    /// An array index.
    Index(i64),
    /// An array slice with optional start, stop and step.
    Slice([Option<i64>; 3]),
    /// Evaluates the second expression against the first result.
    Subexpression(Box<Self>, Box<Self>),
    /// Passes a complete result to the next expression.
    Pipe(Box<Self>, Box<Self>),
    /// Projects over array elements.
    ArrayProjection(Box<Self>, Box<Self>),
    /// Projects over object values.
    ObjectProjection(Box<Self>, Box<Self>),
    /// Removes one level of array nesting.
    Flatten(Box<Self>),
    /// Applies a projection only if its predicate is truthy.
    Condition(Box<Self>, Box<Self>),
    /// Compares the two operands.
    Compare(Comparator, Box<Self>, Box<Self>),
    /// Returns the first truthy alternative, or the second operand.
    Or(Box<Self>, Box<Self>),
    /// Returns the first falsy operand, or the second operand.
    And(Box<Self>, Box<Self>),
    /// Negates an operand's truth value.
    Not(Box<Self>),
    /// Evaluates each child against the current value and collects a list.
    MultiSelectList(Vec<Self>),
    /// Names each child result in a new object.
    MultiSelectHash(Vec<(String, Self)>),
    /// Calls a built-in or registered function.
    Function(String, Vec<Self>),
    /// Captures an expression and its lexical scope.
    ExpressionReference(Box<Self>),
    /// Evaluates parallel bindings before evaluating its body in a child scope.
    Let(Vec<(String, Self)>, Box<Self>),
}

/// A compiled query, corresponding to an AST cached by PHP's `JmesPath\AstRuntime`.
///
/// ```
/// use laravel_rust_jmespath_core::Expression;
/// use serde_json::json;
/// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
/// let query = Expression::compile("items[*].id")?;
/// assert_eq!(query.search(&json!({"items": [{"id": 7}]}))?, json!([7]));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct Expression {
    source: Arc<str>,
    cache_weight_bytes: usize,
    tree: Ast,
    limits: Limits,
}

impl Expression {
    /// Compiles a query with default limits, using PHP's `JmesPath\Parser::parse` grammar.
    pub fn compile(expression: &str) -> Result<Self, JmesPathError> {
        Self::compile_with_limits(expression, Limits::default())
    }

    /// Compiles a query with the given limits and uses them for subsequent calls to `search`.
    pub fn compile_with_limits(expression: &str, limits: Limits) -> Result<Self, JmesPathError> {
        let (tree, nodes) = Parser::with_limits(limits).parse_counted(expression)?;
        // Reserve room for the source, decoded names and strings, and per-node
        // storage including spare capacity in vectors and JSON object maps.
        let cache_weight_bytes = size_of::<Self>()
            .saturating_add(expression.len().saturating_mul(2))
            .saturating_add(nodes.saturating_mul(512));
        Ok(Self {
            tree,
            source: Arc::from(expression),
            cache_weight_bytes,
            limits,
        })
    }

    /// Returns the original query text.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    pub(crate) fn cache_weight_bytes(&self) -> usize {
        self.cache_weight_bytes
    }

    pub(crate) fn source(&self) -> Arc<str> {
        self.source.clone()
    }

    /// Returns the AST, corresponding to PHP's `JmesPath\Parser::parse` result.
    pub const fn ast(&self) -> &Ast {
        &self.tree
    }

    /// Evaluates the query, corresponding to PHP's `JmesPath\AstRuntime::__invoke`.
    pub fn search(&self, data: &Value) -> Result<Value, JmesPathError> {
        self.search_with_limits(data, self.limits)
    }

    /// Evaluates the compiled query with explicit evaluation limits.
    pub fn search_with_limits(&self, data: &Value, limits: Limits) -> Result<Value, JmesPathError> {
        TreeInterpreter::with_limits(limits).visit(self.ast(), data)
    }
}
