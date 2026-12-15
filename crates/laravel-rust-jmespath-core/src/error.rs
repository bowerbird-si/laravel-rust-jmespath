use std::fmt;
use thiserror::Error;

/// A resource counted during compilation or evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitKind {
    /// UTF-8 bytes in the expression.
    ExpressionBytes,
    /// Tokens, including the end-of-input token.
    Tokens,
    /// Nesting of the parser, AST, or literal.
    AstDepth,
    /// AST and embedded JSON literal nodes.
    AstNodes,
    /// Nesting of evaluation or JSON traversal.
    EvalDepth,
    /// Evaluation operations.
    EvalSteps,
    /// JSON value nodes in constructed results and intermediate allocations.
    OutputValues,
    /// Bytes in compact JSON output and intermediate allocations.
    OutputBytes,
}

/// An error from tokenization, compilation or evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum JmesPathError {
    /// Malformed input, corresponding to PHP's `JmesPath\SyntaxErrorException`.
    #[error("Syntax error at character {position}\n{expression}\n{caret}\n{message}", caret = Caret(*.position))]
    Syntax {
        /// Explanation of the syntax error.
        message: String,
        /// Position reported by the lexer.
        position: usize,
        /// Original expression.
        expression: String,
    },
    /// A variable is absent from the lexical scope.
    #[error("Undefined variable: ${name}")]
    UndefinedVariable {
        /// Variable name without the dollar sign.
        name: String,
    },
    /// No function is registered under this name.
    #[error("Unknown function: {name}")]
    UnknownFunction {
        /// Name used in the call.
        name: String,
    },
    /// The call has the wrong number of arguments.
    #[error("{function} expects {expected} arguments; got {actual}")]
    InvalidArity {
        /// Name used in the call.
        function: String,
        /// A description of the accepted argument count.
        expected: String,
        /// The number of arguments in the call.
        actual: usize,
    },
    /// An argument has the wrong JSON type.
    #[error("{message}")]
    InvalidType {
        /// Explanation of the type mismatch.
        message: String,
    },
    /// A value falls outside the accepted domain.
    #[error("{message}")]
    InvalidValue {
        /// Explanation of the value restriction.
        message: String,
    },
    /// An operation crossed a resource limit.
    #[error("{limit:?} limit exceeded (maximum {max})")]
    LimitExceeded {
        /// The resource that reached its limit.
        limit: LimitKind,
        /// The effective maximum.
        max: usize,
    },
    /// An evaluation or custom function failed.
    #[error("{message}")]
    Runtime {
        /// Explanation of the failure.
        message: String,
    },
}

impl JmesPathError {
    /// Returns the error category used by the JMESPath compliance suite.
    pub const fn compliance_kind(&self) -> &'static str {
        match self {
            Self::Syntax { .. } => "syntax",
            Self::UndefinedVariable { .. } => "undefined-variable",
            Self::UnknownFunction { .. } => "unknown-function",
            Self::InvalidArity { .. } => "invalid-arity",
            Self::InvalidType { .. } => "invalid-type",
            Self::InvalidValue { .. } => "invalid-value",
            Self::LimitExceeded { .. } => "limit-exceeded",
            Self::Runtime { .. } => "runtime",
        }
    }
}

struct Caret(usize);

impl fmt::Display for Caret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:width$}^", "", width = self.0)
    }
}
