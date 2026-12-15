// Behaviour from mtdowling/jmespath.php 2.11.0 (MIT).
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Number, Value};

use crate::JmesPathError;
use crate::budget::Budget;
use crate::interpreter::Evaluator;
use crate::lexer::{identifier_continue, identifier_start};
use crate::utils::compare_numbers;
use crate::value::{Array, ArrayBuilder, Datum, ObjectBuilder, StringBuilder, equal};

type Callback = dyn Fn(&[Value]) -> Result<Value, JmesPathError> + Send + Sync;

/// Registers trusted Rust callbacks, corresponding to PHP's custom `JmesPath\FnDispatcher`.
///
/// The interpreter limits conversion of callback arguments and results. The
/// callback itself controls its own execution and allocations.
#[derive(Clone, Default)]
pub struct FunctionRegistry {
    functions: BTreeMap<String, Arc<Callback>>,
}

impl FunctionRegistry {
    /// Creates a registry with the standard JMESPath functions.
    pub const fn new() -> Self {
        Self {
            functions: BTreeMap::new(),
        }
    }

    /// Registers or replaces a function under a valid unquoted identifier.
    ///
    /// ```
    /// use laravel_rust_jmespath_core::FunctionRegistry;
    /// use serde_json::json;
    /// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
    /// let mut registry = FunctionRegistry::new();
    /// registry.register("answer", |_| Ok(json!(42)))?;
    /// assert!(registry.contains("answer"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn register(
        &mut self,
        name: impl Into<String>,
        function: impl Fn(&[Value]) -> Result<Value, JmesPathError> + Send + Sync + 'static,
    ) -> Result<(), JmesPathError> {
        let name = name.into();
        let mut chars = name.chars();
        if !chars.next().is_some_and(identifier_start) || !chars.all(identifier_continue) {
            return Err(JmesPathError::InvalidValue {
                message: format!("Invalid function name: {name}"),
            });
        }
        self.functions.insert(name, Arc::new(function));
        Ok(())
    }

    /// Reports whether a built-in or registered function has the given name.
    pub fn contains(&self, name: &str) -> bool {
        self.functions.contains_key(name) || arity(name).is_some()
    }
}

fn arity(name: &str) -> Option<(usize, bool)> {
    match name {
        "not_null" | "merge" => Some((1, true)),
        "contains" | "ends_with" | "join" | "max_by" | "min_by" | "sort_by" | "starts_with" | "map" => {
            Some((2, false))
        }
        "abs" | "avg" | "ceil" | "floor" | "keys" | "length" | "max" | "min" | "reverse" | "sum" | "sort"
        | "type" | "to_string" | "to_number" | "values" | "to_array" => Some((1, false)),
        _ => None,
    }
}

fn wrong_type(name: &str, expected: &str, actual: &Datum<'_>) -> JmesPathError {
    JmesPathError::InvalidType {
        message: format!("{name} expects {expected}; got {}", actual.type_name()),
    }
}

fn require_str<'d>(name: &str, value: &'d Datum<'_>) -> Result<&'d str, JmesPathError> {
    value.as_str().ok_or_else(|| wrong_type(name, "a string", value))
}

fn require_array<'a, 'd>(name: &str, value: &'d Datum<'a>) -> Result<Array<'d, 'a>, JmesPathError> {
    value.array().ok_or_else(|| wrong_type(name, "an array", value))
}

fn finite(value: f64) -> Result<Number, JmesPathError> {
    Number::from_f64(value).ok_or_else(|| JmesPathError::InvalidValue {
        message: "Numeric result is not finite".to_owned(),
    })
}

pub(crate) fn dispatch<'a>(
    evaluator: &Evaluator<'_>,
    name: &str,
    args: &[Datum<'a>],
    depth: usize,
) -> Result<Datum<'a>, JmesPathError> {
    let budget = &evaluator.budget;
    if let Some(callback) = evaluator.registry.functions.get(name) {
        let mut json = Vec::new();
        for arg in args {
            budget.step()?;
            let shape = arg.shape(budget, 1)?;
            budget.allocate(shape.nodes, shape.bytes)?;
            json.push(arg.to_json(budget)?);
        }
        return Datum::owned(callback(&json)?, budget);
    }

    let (count, variadic) = arity(name).ok_or_else(|| JmesPathError::UnknownFunction {
        name: name.to_owned(),
    })?;
    if args.len() < count || (!variadic && args.len() != count) {
        let expected = if variadic {
            format!("at least {count}")
        } else {
            count.to_string()
        };
        return Err(JmesPathError::InvalidArity {
            function: name.to_owned(),
            expected,
            actual: args.len(),
        });
    }

    let first = &args[0];
    match name {
        "abs" | "ceil" | "floor" => round(name, first, budget),
        "avg" | "sum" => aggregate(name, require_array(name, first)?, budget),
        "contains" => contains(first, &args[1], budget),
        "starts_with" | "ends_with" => {
            let text = require_str(name, first)?;
            let pattern = require_str(name, &args[1])?;
            budget.scan(text.len().min(pattern.len()))?;
            Ok(Datum::boolean(if name == "starts_with" {
                text.starts_with(pattern)
            } else {
                text.ends_with(pattern)
            }))
        }
        "not_null" => {
            for arg in args {
                budget.step()?;
                if !arg.is_null() {
                    return Ok(arg.clone());
                }
            }
            Ok(Datum::NULL)
        }
        "join" => join(require_str(name, first)?, require_array(name, &args[1])?, budget),
        "length" => length(first, budget),
        "reverse" => reverse(first, budget),
        "keys" | "values" => object_parts(name, first, budget),
        "merge" => merge(args, budget),
        "to_array" => {
            if first.array().is_some() {
                return Ok(first.clone());
            }
            let mut array = ArrayBuilder::new(budget)?;
            array.push(first.clone(), budget)?;
            Ok(array.finish())
        }
        "type" => Datum::copy_string(first.type_name(), budget),
        "to_string" => {
            if first.as_str().is_some() {
                return Ok(first.clone());
            }
            let shape = first.shape(budget, 1)?;
            budget.string_bytes(shape.bytes.saturating_add(2))?;
            let mut output = StringBuilder::new(budget)?;
            first.write_json(&mut output, 1)?;
            output.finish()
        }
        "to_number" => {
            if first.as_number().is_some() {
                return Ok(first.clone());
            }
            let Some(text) = first.as_str() else {
                return Ok(Datum::NULL);
            };
            budget.scan(text.len())?;
            if text.trim() != text {
                return Ok(Datum::NULL);
            }
            match serde_json::from_str::<Number>(text) {
                Ok(number) => Datum::number(number, budget),
                Err(_) => Ok(Datum::NULL),
            }
        }
        "map" => {
            let (tree, scope) = args[0]
                .as_reference()
                .ok_or_else(|| wrong_type(name, "an expression reference", &args[0]))?;
            let mut result = ArrayBuilder::new(budget)?;
            for item in require_array(name, &args[1])?.iter() {
                budget.step()?;
                let input = item.resolve(budget)?;
                result.push(evaluator.eval(tree, &input, scope, depth)?, budget)?;
            }
            Ok(result.finish())
        }
        _ => order(evaluator, name, args, depth),
    }
}

fn round<'a>(name: &str, value: &Datum<'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let number = value
        .as_number()
        .ok_or_else(|| wrong_type(name, "a number", value))?;
    if let Some(integer) = number.as_i64() {
        return if name == "abs" {
            Datum::number(Number::from(integer.unsigned_abs()), budget)
        } else {
            Ok(value.clone())
        };
    }
    if number.is_u64() {
        return Ok(value.clone());
    }
    let input = number.as_f64().unwrap_or_default();
    let result = match name {
        "abs" => input.abs(),
        "ceil" => input.ceil(),
        _ => input.floor(),
    };
    Datum::number(finite(result)?, budget)
}

fn aggregate<'a>(name: &str, array: Array<'_, 'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let average = name == "avg";
    let len = array.len();
    if len == 0 && average {
        return Ok(Datum::NULL);
    }
    let mut float = None;
    let mut integer = 0i128;
    for item in array.iter() {
        budget.step()?;
        let item = item.resolve(budget)?;
        let number = item
            .as_number()
            .ok_or_else(|| wrong_type(name, "an array of numbers", &item))?;
        let whole = number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from));
        if let (None, Some(whole)) = (float, whole) {
            integer = integer
                .checked_add(whole)
                .ok_or_else(|| JmesPathError::InvalidValue {
                    message: "Numeric sum is out of range".to_owned(),
                })?;
        } else {
            let next = float.unwrap_or(integer as f64) + number.as_f64().unwrap_or_default();
            float = Some(next);
        }
    }
    let result = if average {
        finite(float.unwrap_or(integer as f64) / len as f64)?
    } else if let Some(float) = float {
        finite(float)?
    } else if let Ok(whole) = i64::try_from(integer) {
        Number::from(whole)
    } else if let Ok(whole) = u64::try_from(integer) {
        Number::from(whole)
    } else {
        finite(integer as f64)?
    };
    Datum::number(result, budget)
}

fn contains<'a>(
    haystack: &Datum<'a>,
    needle: &Datum<'a>,
    budget: &Budget,
) -> Result<Datum<'a>, JmesPathError> {
    if let Some(array) = haystack.array() {
        for item in array.iter() {
            budget.step()?;
            if equal(&item.resolve(budget)?, needle, budget, 1)? {
                return Ok(Datum::TRUE);
            }
        }
        return Ok(Datum::FALSE);
    }

    let text = require_str("contains", haystack)?;
    let Some(needle) = needle.as_str() else {
        return Ok(Datum::FALSE);
    };
    if needle.is_empty() || needle.len() > text.len() {
        return Ok(Datum::boolean(needle.is_empty()));
    }
    budget.scan(text.len().saturating_add(needle.len()))?;
    Ok(Datum::boolean(text.contains(needle)))
}

fn join<'a>(separator: &str, array: Array<'_, 'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let mut output = StringBuilder::new(budget)?;
    for (index, item) in array.iter().enumerate() {
        budget.step()?;
        let item = item.resolve(budget)?;
        let text = require_str("join", &item)?;
        if index != 0 {
            output.push(separator)?;
        }
        output.push(text)?;
    }
    output.finish()
}

fn length<'a>(value: &Datum<'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let len = if let Some(array) = value.array() {
        array.len()
    } else if let Some(object) = value.object() {
        object.len()
    } else if let Some(text) = value.as_str() {
        budget.scan(text.len())?;
        let mut len = 0;
        for _ in text.chars() {
            budget.step()?;
            len += 1;
        }
        len
    } else {
        return Err(wrong_type("length", "an array, object or string", value));
    };
    Datum::number(Number::from(len), budget)
}

fn reverse<'a>(value: &Datum<'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    if let Some(array) = value.array() {
        let mut output = ArrayBuilder::new(budget)?;
        for item in array.iter().rev() {
            budget.step()?;
            output.push(item.resolve(budget)?, budget)?;
        }
        return Ok(output.finish());
    }
    let text = require_str("reverse", value)?;
    budget.string_bytes(text.len().saturating_add(2))?;
    let mut output = StringBuilder::new(budget)?;
    let mut utf8 = [0; 4];
    for c in text.chars().rev() {
        budget.step()?;
        output.push(c.encode_utf8(&mut utf8))?;
    }
    output.finish()
}

fn object_parts<'a>(name: &str, value: &Datum<'a>, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let object = value
        .object()
        .ok_or_else(|| wrong_type(name, "an object", value))?;
    let mut output = ArrayBuilder::new(budget)?;
    for (key, item) in object.iter() {
        budget.step()?;
        let part = if name == "keys" {
            Datum::copy_string(key, budget)?
        } else {
            item.resolve(budget)?
        };
        output.push(part, budget)?;
    }
    Ok(output.finish())
}

fn merge<'a>(args: &[Datum<'a>], budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
    let mut output = ObjectBuilder::new(budget)?;
    for arg in args {
        budget.step()?;
        let object = arg
            .object()
            .ok_or_else(|| wrong_type("merge", "an object", arg))?;
        for (key, item) in object.iter() {
            budget.step()?;
            output.insert(key, item.resolve(budget)?, budget)?;
        }
    }
    output.finish(budget)
}

type Keyed<'a> = (Datum<'a>, Datum<'a>);

fn order<'a>(
    evaluator: &Evaluator<'_>,
    name: &str,
    args: &[Datum<'a>],
    depth: usize,
) -> Result<Datum<'a>, JmesPathError> {
    let budget = &evaluator.budget;
    let array = require_array(name, &args[0])?;
    let reference = args
        .get(1)
        .map(|arg| {
            arg.as_reference()
                .ok_or_else(|| wrong_type(name, "an expression reference", arg))
        })
        .transpose()?;
    let sort = matches!(name, "sort" | "sort_by");
    let maximum = matches!(name, "max" | "max_by");
    let mut keys = Vec::new();
    let mut best: Option<Keyed<'a>> = None;
    let mut key_type = None;
    for item in array.iter() {
        budget.step()?;
        let item = item.resolve(budget)?;
        let key = if let Some((tree, scope)) = reference {
            evaluator.eval(tree, &item, scope, depth)?
        } else {
            item.clone()
        };
        let actual = key.type_name();
        if !matches!(actual, "string" | "number") || key_type.is_some_and(|expected| actual != expected) {
            return Err(wrong_type(
                name,
                key_type.unwrap_or("number or string keys of one type"),
                &key,
            ));
        }
        key_type = Some(actual);
        if sort {
            budget.allocate(1, 0)?;
            keys.push((key, item));
        } else {
            let take = if let Some((current, _)) = &best {
                let relation = compare_keys(&key, current, budget)?;
                if maximum {
                    relation.is_gt()
                } else {
                    relation.is_lt()
                }
            } else {
                true
            };
            if take {
                best = Some((key, item));
            }
        }
    }

    if sort {
        let mut output = ArrayBuilder::new(budget)?;
        for (_, value) in stable_sort(keys, budget)? {
            budget.step()?;
            output.push(value, budget)?;
        }
        Ok(output.finish())
    } else {
        Ok(best.map_or(Datum::NULL, |(_, item)| item))
    }
}

fn compare_keys(left: &Datum<'_>, right: &Datum<'_>, budget: &Budget) -> Result<Ordering, JmesPathError> {
    budget.step()?;
    if let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
        return Ok(compare_numbers(a, b));
    }
    if let (Some(a), Some(b)) = (left.as_str(), right.as_str()) {
        budget.scan(a.len().min(b.len()))?;
        return Ok(a.cmp(b));
    }
    Err(wrong_type("ordering", "comparable keys", right))
}

// Fallible stable merge sort. Exhausting the work budget must stop comparisons
// immediately. Returning artificial comparisons to slice::sort_by can violate
// the total ordering that its implementation requires.
fn stable_sort<'a>(mut source: Vec<Keyed<'a>>, budget: &Budget) -> Result<Vec<Keyed<'a>>, JmesPathError> {
    let len = source.len();
    let mut width = 1usize;
    let mut destination = Vec::with_capacity(len);
    while width < len {
        let mut start = 0;
        while start < len {
            budget.step()?;
            let middle = start.saturating_add(width).min(len);
            let end = middle.saturating_add(width).min(len);
            let (mut left, mut right) = (start, middle);
            while left < middle || right < end {
                budget.step()?;
                if right == end
                    || (left < middle && !compare_keys(&source[left].0, &source[right].0, budget)?.is_gt())
                {
                    destination.push(source[left].clone());
                    left += 1;
                } else {
                    destination.push(source[right].clone());
                    right += 1;
                }
            }
            start = end;
        }
        std::mem::swap(&mut source, &mut destination);
        destination.clear();
        width = width.saturating_mul(2);
    }
    Ok(source)
}
