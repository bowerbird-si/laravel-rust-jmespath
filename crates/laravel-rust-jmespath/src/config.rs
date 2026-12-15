use laravel::config::{Env, Section};

use crate::{Limits, limits::*};

/// Default template for a Laravel validation failure on a field such as `query`.
pub const DEFAULT_VALIDATION_MESSAGE: &str = "The :attribute must be a valid JMESPath expression.";

/// Invalid settings for the Laravel wrapper around PHP's `JmesPath\AstRuntime` equivalent.
///
/// ```
/// use laravel_rust_jmespath::JmesPathConfig;
/// let mut config = JmesPathConfig::default();
/// config.max_tokens = 0;
/// assert!(config.validate().is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[error("{setting} {requirement}")]
pub struct ConfigError {
    setting: &'static str,
    requirement: &'static str,
}

// Read numeric settings as text so the section can report malformed values from
// validate(), and an explicit provider limit override can bypass those settings.
macro_rules! limit_readers {
    ($($reader:ident => $key:literal),+ $(,)?) => {
        $(
            fn $reader(env: &Env) -> Option<usize> {
                env.get::<String>($key)?.parse().ok()
            }
        )+

        fn malformed_limit(env: &Env) -> Option<&'static str> {
            [$($key),+].into_iter().find(|key| {
                env.get::<String>(key).is_some_and(|value| value.parse::<usize>().is_err())
            })
        }
    };
}

limit_readers! {
    read_expression_bytes => "JMESPATH_MAX_EXPRESSION_BYTES",
    read_tokens => "JMESPATH_MAX_TOKENS",
    read_ast_depth => "JMESPATH_MAX_AST_DEPTH",
    read_ast_nodes => "JMESPATH_MAX_AST_NODES",
    read_eval_depth => "JMESPATH_MAX_EVAL_DEPTH",
    read_eval_steps => "JMESPATH_MAX_EVAL_STEPS",
    read_output_values => "JMESPATH_MAX_OUTPUT_VALUES",
    read_output_bytes => "JMESPATH_MAX_OUTPUT_BYTES",
    read_cache_entries => "JMESPATH_MAX_CACHE_ENTRIES",
    read_cache_bytes => "JMESPATH_MAX_CACHE_BYTES",
}

/// Laravel configuration for JMESPath queries, with defaults from [`Limits`].
///
/// PHP's `JmesPath\AstRuntime` manages a compiled-expression cache. These
/// settings also bound compilation and evaluation and configure [`crate::JmesPathRule`].
///
/// ```
/// use laravel::Application;
/// use laravel_rust_jmespath::{JmesPathConfig, JmesPathServiceProvider};
///
/// let _app = Application::configure()
///     .with_providers(|providers| { providers.add(JmesPathServiceProvider::new()); })
///     .with_config(|config, _| {
///         config.section_mut::<JmesPathConfig>().max_cache_entries = 0;
///     });
/// ```
#[derive(Debug, Clone, Section)]
#[non_exhaustive]
pub struct JmesPathConfig {
    /// Maximum query size in UTF-8 bytes (`JMESPATH_MAX_EXPRESSION_BYTES`).
    #[env(with = read_expression_bytes, default = DEFAULT_MAX_EXPRESSION_BYTES)]
    pub max_expression_bytes: usize,
    /// Maximum token count, including EOF (`JMESPATH_MAX_TOKENS`).
    #[env(with = read_tokens, default = DEFAULT_MAX_TOKENS)]
    pub max_tokens: usize,
    /// Maximum parser, AST or literal nesting (`JMESPATH_MAX_AST_DEPTH`).
    #[env(with = read_ast_depth, default = DEFAULT_MAX_AST_DEPTH)]
    pub max_ast_depth: usize,
    /// Maximum AST and JSON literal nodes (`JMESPATH_MAX_AST_NODES`).
    #[env(with = read_ast_nodes, default = DEFAULT_MAX_AST_NODES)]
    pub max_ast_nodes: usize,
    /// Maximum evaluation or JSON traversal depth (`JMESPATH_MAX_EVAL_DEPTH`).
    #[env(with = read_eval_depth, default = DEFAULT_MAX_EVAL_DEPTH)]
    pub max_eval_depth: usize,
    /// Maximum operations per evaluation (`JMESPATH_MAX_EVAL_STEPS`).
    #[env(with = read_eval_steps, default = DEFAULT_MAX_EVAL_STEPS)]
    pub max_eval_steps: usize,
    /// Maximum JSON nodes for outputs and intermediate allocations (`JMESPATH_MAX_OUTPUT_VALUES`).
    #[env(with = read_output_values, default = DEFAULT_MAX_OUTPUT_VALUES)]
    pub max_output_values: usize,
    /// Maximum compact JSON bytes for outputs and intermediate allocations (`JMESPATH_MAX_OUTPUT_BYTES`).
    #[env(with = read_output_bytes, default = DEFAULT_MAX_OUTPUT_BYTES)]
    pub max_output_bytes: usize,
    /// Maximum cached expressions (`JMESPATH_MAX_CACHE_ENTRIES`). Zero disables caching.
    #[env(with = read_cache_entries, default = DEFAULT_MAX_CACHE_ENTRIES)]
    pub max_cache_entries: usize,
    /// Aggregate cache weight budget in bytes (`JMESPATH_MAX_CACHE_BYTES`). Zero disables caching.
    #[env(with = read_cache_bytes, default = DEFAULT_MAX_CACHE_BYTES)]
    pub max_cache_bytes: usize,
    /// Laravel validation message template (`JMESPATH_VALIDATION_MESSAGE`), with `:attribute` substitution.
    ///
    /// Laravel's environment reader treats an empty variable as unset and uses the default.
    #[env("JMESPATH_VALIDATION_MESSAGE", default = DEFAULT_VALIDATION_MESSAGE.to_owned())]
    pub validation_message: String,
    #[env(with = malformed_limit)]
    malformed_limit: Option<&'static str>,
}

impl JmesPathConfig {
    /// Checks the settings for malformed environment limits, zero budgets and a blank message.
    ///
    /// For example, `JMESPATH_MAX_TOKENS=abc` reports a configuration error.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(setting) = self.malformed_limit {
            return Err(ConfigError {
                setting,
                requirement: "must be a non-negative integer that fits in usize",
            });
        }
        for (setting, value) in [
            ("JMESPATH_MAX_EXPRESSION_BYTES", self.max_expression_bytes),
            ("JMESPATH_MAX_TOKENS", self.max_tokens),
            ("JMESPATH_MAX_AST_DEPTH", self.max_ast_depth),
            ("JMESPATH_MAX_AST_NODES", self.max_ast_nodes),
            ("JMESPATH_MAX_EVAL_DEPTH", self.max_eval_depth),
            ("JMESPATH_MAX_EVAL_STEPS", self.max_eval_steps),
            ("JMESPATH_MAX_OUTPUT_VALUES", self.max_output_values),
            ("JMESPATH_MAX_OUTPUT_BYTES", self.max_output_bytes),
        ] {
            if value == 0 {
                return Err(ConfigError {
                    setting,
                    requirement: "must be greater than zero",
                });
            }
        }
        self.validate_message()
    }

    pub(crate) fn validate_message(&self) -> Result<(), ConfigError> {
        if self.validation_message.trim().is_empty() {
            return Err(ConfigError {
                setting: "JMESPATH_VALIDATION_MESSAGE",
                requirement: "must not be empty",
            });
        }
        Ok(())
    }

    /// Converts the validated settings to the resource limits for query compilation and evaluation.
    ///
    /// For example, `JMESPATH_MAX_CACHE_ENTRIES=0` yields limits with caching disabled.
    pub fn to_limits(&self) -> Result<Limits, ConfigError> {
        self.validate()?;
        Ok(Limits::default()
            .with_max_expression_bytes(self.max_expression_bytes)
            .with_max_tokens(self.max_tokens)
            .with_max_ast_depth(self.max_ast_depth)
            .with_max_ast_nodes(self.max_ast_nodes)
            .with_max_eval_depth(self.max_eval_depth)
            .with_max_eval_steps(self.max_eval_steps)
            .with_max_output_values(self.max_output_values)
            .with_max_output_bytes(self.max_output_bytes)
            .with_max_cache_entries(self.max_cache_entries)
            .with_max_cache_bytes(self.max_cache_bytes))
    }
}
