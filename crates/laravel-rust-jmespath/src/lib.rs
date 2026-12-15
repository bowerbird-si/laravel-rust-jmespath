//! Rust port of [mtdowling/jmespath.php](https://github.com/jmespath/jmespath.php)
//! for querying JSON documents. Community package, not affiliated with Laravel.
//!
//! Use [`search`] like PHP's `JmesPath\search`, or register
//! [`JmesPathServiceProvider`] for an application runtime with a shared cache.
//!
//! ```
//! use laravel_rust_jmespath::{search, serde_json::json};
//!
//! # fn main() -> Result<(), laravel_rust_jmespath::JmesPathError> {
//! let data = json!({"users": [{"name": "sample"}]});
//! assert_eq!(search("users[*].name", &data)?, json!(["sample"]));
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod config;
mod provider;
mod rule;
mod service;

pub use config::{ConfigError, DEFAULT_VALIDATION_MESSAGE, JmesPathConfig};
pub use laravel_rust_jmespath_core::*;
pub use provider::JmesPathServiceProvider;
pub use rule::JmesPathRule;
pub use serde_json;
pub use service::JmesPath;

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_jmespath::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
