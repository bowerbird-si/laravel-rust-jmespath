//! Rust port of mtdowling/jmespath.php: JMESPath query parser and evaluator for JSON documents.
//!
//! Upstream: <https://github.com/jmespath/jmespath.php>
//!
//! ```
//! assert_eq!(laravel_rust_jmespath::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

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
