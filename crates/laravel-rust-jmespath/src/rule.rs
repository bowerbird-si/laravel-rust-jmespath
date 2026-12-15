use laravel::{
    context::Context,
    validation::{Field, Rule, RuleError, ValidationRule},
};

use crate::{DEFAULT_VALIDATION_MESSAGE, Expression, JmesPath, JmesPathConfig, Limits};

/// Validates the syntax of a JMESPath expression, as parsed by PHP's `JmesPath\Parser`.
///
/// Empty strings, null and missing fields pass. Pair this rule with [`Rule::required`]
/// for mandatory fields.
///
/// ```
/// use laravel::validation::{Rule, Rules};
/// use laravel_rust_jmespath::JmesPathRule;
///
/// let _rules = Rules::new().field("query", [Rule::required(), JmesPathRule::new().into()]);
/// ```
#[derive(Clone, Debug, Default)]
pub struct JmesPathRule {
    limits: Option<Limits>,
    message: Option<String>,
}

impl JmesPathRule {
    /// Uses the application's service limits when available, or [`Limits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Overrides the resource limits for syntax checks, such as the query byte budget.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Sets a template such as `"Check the query in :attribute."` and keeps the builder.
    #[must_use]
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Sets a message and converts into a Laravel [`Rule`], for example `.message("Enter a query.")`.
    #[must_use]
    pub fn message(self, message: impl Into<String>) -> Rule {
        Rule::from(self).message(message)
    }

    async fn expression_limits(&self) -> Limits {
        if let Some(limits) = self.limits {
            return limits;
        }
        if Context::current().is_some()
            && let Ok(service) = laravel::resolve::<JmesPath>().await
        {
            return service.limits();
        }
        Limits::default()
    }
}

impl ValidationRule for JmesPathRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(value) = field.value.filter(|value| !value.is_null()) else {
            return Ok(());
        };

        if let Some(text) = value.as_str()
            && (text.is_empty()
                || Expression::compile_with_limits(text, self.expression_limits().await).is_ok())
        {
            return Ok(());
        }

        let config = Context::current().map(|_| laravel::config());
        let message = self
            .message
            .as_deref()
            .or_else(|| {
                config
                    .as_ref()?
                    .get::<JmesPathConfig>()
                    .map(|config| config.validation_message.as_str())
            })
            .unwrap_or(DEFAULT_VALIDATION_MESSAGE);
        Err(field.reject(message))
    }
}

impl From<JmesPathRule> for Rule {
    fn from(rule: JmesPathRule) -> Self {
        Self::custom(rule)
    }
}
