// Behaviour from mtdowling/jmespath.php 2.11.0 (MIT).
use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::Value;

use crate::budget::Budget;
use crate::functions::dispatch;
use crate::utils::{array_index, compare_numbers, slice_indices};
use crate::value::{Array, ArrayBuilder, Datum, Item, ObjectBuilder, equal};
use crate::{Ast, Comparator, FunctionRegistry, JmesPathError, Limits};

/// Evaluates an AST, corresponding to PHP's `JmesPath\TreeInterpreter`.
///
/// ```
/// use laravel_rust_jmespath_core::{Parser, TreeInterpreter};
/// use serde_json::json;
/// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
/// let ast = Parser::new().parse("[0]")?;
/// assert_eq!(TreeInterpreter::new().visit(&ast, &json!([42]))?, json!(42));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Default)]
pub struct TreeInterpreter {
    limits: Limits,
    registry: FunctionRegistry,
}

impl TreeInterpreter {
    /// Creates an interpreter with built-in functions and default limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an interpreter with built-in functions and explicit limits.
    pub fn with_limits(limits: Limits) -> Self {
        Self::with_limits_and_registry(limits, FunctionRegistry::new())
    }

    /// Creates an interpreter with explicit limits and a custom function registry.
    pub const fn with_limits_and_registry(limits: Limits, registry: FunctionRegistry) -> Self {
        Self { limits, registry }
    }

    /// Visits the tree against the supplied JSON, as in PHP's `JmesPath\TreeInterpreter::visit`.
    pub fn visit(&self, ast: &Ast, data: &Value) -> Result<Value, JmesPathError> {
        let evaluator = Evaluator {
            registry: &self.registry,
            budget: Budget::new(self.limits),
        };
        let result = evaluator.eval(ast, &Datum::Json(data), &None, 1)?;
        result.to_json(&evaluator.budget)
    }
}

pub(crate) type Scope<'a> = Option<Rc<Frame<'a>>>;

pub(crate) struct Frame<'a> {
    // Limit the retained ownership chain independently of AST traversal depth.
    // Expressions can successively wrap prior results in captured environments.
    pub(crate) ownership_depth: usize,
    parent: Scope<'a>,
    bindings: BTreeMap<&'a str, Datum<'a>>,
}

pub(crate) struct Evaluator<'r> {
    pub(crate) budget: Budget,
    pub(crate) registry: &'r FunctionRegistry,
}

impl Evaluator<'_> {
    pub(crate) fn eval<'a>(
        &self,
        ast: &'a Ast,
        data: &Datum<'a>,
        scope: &Scope<'a>,
        depth: usize,
    ) -> Result<Datum<'a>, JmesPathError> {
        let budget = &self.budget;
        budget.depth(depth)?;
        budget.step()?;
        let visit = |child| self.eval(child, data, scope, depth + 1);
        match ast {
            Ast::Current => Ok(data.clone()),
            Ast::Literal(value) => Ok(Datum::Json(value)),
            Ast::Field(name) => {
                let Some(object) = data.object() else {
                    return Ok(Datum::NULL);
                };
                object
                    .get(name, budget)?
                    .map_or(Ok(Datum::NULL), |item| item.resolve(budget))
            }
            Ast::Index(index) => {
                let Some(array) = data.array() else {
                    return Ok(Datum::NULL);
                };
                array_index(array.len(), *index)
                    .and_then(|index| array.get(index))
                    .map_or(Ok(Datum::NULL), |item| item.resolve(budget))
            }
            Ast::Slice(parts) => {
                let Some(array) = data.array() else {
                    return Ok(Datum::NULL);
                };
                let mut result = ArrayBuilder::new(budget)?;
                for index in slice_indices(array.len(), *parts)? {
                    budget.step()?;
                    if let Some(value) = array.get(index) {
                        result.push(value.resolve(budget)?, budget)?;
                    }
                }
                Ok(result.finish())
            }
            Ast::Subexpression(left, right) | Ast::Pipe(left, right) => {
                let value = visit(left)?;
                self.eval(right, &value, scope, depth + 1)
            }
            Ast::ArrayProjection(left, right) => {
                let left = visit(left)?;
                let Some(array) = left.array() else {
                    return Ok(Datum::NULL);
                };
                self.project(array.iter(), right, scope, depth + 1)
            }
            Ast::ObjectProjection(left, right) => {
                let left = visit(left)?;
                let Some(object) = left.object() else {
                    return Ok(Datum::NULL);
                };
                self.project(object.iter().map(|(_, item)| item), right, scope, depth + 1)
            }
            Ast::Flatten(child) => {
                let value = visit(child)?;
                let Some(array) = value.array() else {
                    return Ok(Datum::NULL);
                };
                self.flatten(array)
            }
            Ast::Condition(predicate, projection) => {
                if visit(predicate)?.is_truthy() {
                    visit(projection)
                } else {
                    Ok(Datum::NULL)
                }
            }
            Ast::Compare(operator, left, right) => {
                let left = visit(left)?;
                let right = visit(right)?;
                self.compare(*operator, &left, &right)
            }
            Ast::Or(left, right) => {
                let left = visit(left)?;
                if left.is_truthy() { Ok(left) } else { visit(right) }
            }
            Ast::And(left, right) => {
                let left = visit(left)?;
                if left.is_truthy() { visit(right) } else { Ok(left) }
            }
            Ast::Not(child) => Ok(Datum::boolean(!visit(child)?.is_truthy())),
            Ast::MultiSelectList(children) => {
                if data.is_null() {
                    return Ok(Datum::NULL);
                }
                let mut result = ArrayBuilder::new(budget)?;
                for child in children {
                    budget.step()?;
                    result.push(visit(child)?, budget)?;
                }
                Ok(result.finish())
            }
            Ast::MultiSelectHash(children) => {
                if data.is_null() {
                    return Ok(Datum::NULL);
                }
                let mut result = ObjectBuilder::new(budget)?;
                for (key, child) in children {
                    budget.step()?;
                    result.insert(key, visit(child)?, budget)?;
                }
                result.finish(budget)
            }
            Ast::Function(name, arguments) => {
                let mut args = Vec::new();
                for argument in arguments {
                    budget.step()?;
                    args.push(visit(argument)?);
                }
                dispatch(self, name, &args, depth + 1)
            }
            Ast::ExpressionReference(tree) => Datum::reference(tree, scope.clone(), budget),
            Ast::Let(bindings, body) => {
                let mut bound = BTreeMap::new();
                let mut ownership_depth = scope.as_ref().map_or(1, |frame| frame.ownership_depth + 1);
                for (name, expr) in bindings {
                    budget.step()?;
                    budget.allocate(1, 0)?;
                    budget.scan(
                        name.len()
                            .saturating_mul(usize::BITS as usize - bound.len().leading_zeros() as usize),
                    )?;
                    let value = visit(expr)?;
                    ownership_depth = ownership_depth.max(value.ownership_depth() + 1);
                    bound.insert(name.as_str(), value);
                }
                budget.depth(ownership_depth)?;
                let extended = Some(Rc::new(Frame {
                    ownership_depth,
                    bindings: bound,
                    parent: scope.clone(),
                }));
                self.eval(body, data, &extended, depth + 1)
            }
            Ast::Variable(name) => self.variable(name, scope),
        }
    }

    fn variable<'a>(&self, name: &str, scope: &Scope<'a>) -> Result<Datum<'a>, JmesPathError> {
        let mut frame = scope.as_deref();
        while let Some(current) = frame {
            self.budget.step()?;
            self.budget
                .scan(name.len().saturating_mul(
                    usize::BITS as usize - current.bindings.len().leading_zeros() as usize,
                ))?;
            if let Some(value) = current.bindings.get(name) {
                return Ok(value.clone());
            }
            frame = current.parent.as_deref();
        }
        Err(JmesPathError::UndefinedVariable {
            name: name.to_owned(),
        })
    }

    fn project<'a, 'd>(
        &self,
        items: impl Iterator<Item = Item<'a, 'd>>,
        ast: &'a Ast,
        scope: &Scope<'a>,
        depth: usize,
    ) -> Result<Datum<'a>, JmesPathError> {
        let mut result = ArrayBuilder::new(&self.budget)?;
        for value in items {
            self.budget.step()?;
            let value = self.eval(ast, &value.resolve(&self.budget)?, scope, depth)?;
            if !value.is_null() {
                result.push(value, &self.budget)?;
            }
        }
        Ok(result.finish())
    }

    fn flatten<'a>(&self, array: Array<'_, 'a>) -> Result<Datum<'a>, JmesPathError> {
        let mut result = ArrayBuilder::new(&self.budget)?;
        for value in array.iter() {
            self.budget.step()?;
            let value = value.resolve(&self.budget)?;
            if let Some(nested) = value.array() {
                for item in nested.iter() {
                    self.budget.step()?;
                    result.push(item.resolve(&self.budget)?, &self.budget)?;
                }
            } else {
                result.push(value, &self.budget)?;
            }
        }
        Ok(result.finish())
    }

    fn compare<'a>(
        &self,
        operator: Comparator,
        left: &Datum<'a>,
        right: &Datum<'a>,
    ) -> Result<Datum<'a>, JmesPathError> {
        if matches!(operator, Comparator::Equal | Comparator::NotEqual) {
            let same = equal(left, right, &self.budget, 1)?;
            return Ok(Datum::boolean(same == (operator == Comparator::Equal)));
        }

        let (Some(left), Some(right)) = (left.as_number(&self.budget)?, right.as_number(&self.budget)?)
        else {
            return Ok(Datum::NULL);
        };
        let order = compare_numbers(left, right);
        let result = match operator {
            Comparator::Less => order.is_lt(),
            Comparator::LessEqual => order.is_le(),
            Comparator::Greater => order.is_gt(),
            Comparator::GreaterEqual => order.is_ge(),
            Comparator::Equal => order.is_eq(),
            Comparator::NotEqual => order.is_ne(),
        };
        Ok(Datum::boolean(result))
    }
}
