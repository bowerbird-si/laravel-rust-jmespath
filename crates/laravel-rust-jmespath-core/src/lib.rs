//! Framework-free JMESPath queries, corresponding to PHP's `JmesPath\search`.
//!
//! ```
//! use laravel_rust_jmespath_core::search;
//! use serde_json::json;
//!
//! # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
//! assert_eq!(search("users[*].name", &json!({"users": [{"name": "sample"}]}))?, json!(["sample"]));
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Nodes produced by PHP's `JmesPath\Parser`.
pub mod ast;
mod budget;
mod debug;
mod error;
mod functions;
mod interpreter;
mod lexer;
/// Resource limits for compilation and evaluation.
pub mod limits;
mod parser;
mod runtime;
/// JSON helpers corresponding to PHP's `JmesPath\Utils`.
pub mod utils;
mod value;

pub use ast::{Ast, Comparator, Expression};
pub use debug::{DebugReport, DebugRuntime};
pub use error::{JmesPathError, LimitKind};
pub use functions::FunctionRegistry;
pub use interpreter::TreeInterpreter;
pub use lexer::{Lexer, Token, TokenKind, TokenValue};
pub use limits::Limits;
pub use parser::Parser;
pub use runtime::{Runtime, search, search_with_limits};
pub use utils::{
    is_array, is_equal, is_equal_bounded, is_object, is_truthy, jmespath_type, slice_array, slice_str,
};
