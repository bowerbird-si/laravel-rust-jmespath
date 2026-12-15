use std::cmp::Ordering;

use serde_json::{Number, Value};

use crate::budget::{Budget, add};
use crate::value::{ArrayBuilder, Datum, equal};
use crate::{JmesPathError, LimitKind, Limits};

/// Returns the JSON type name, corresponding to PHP's `JmesPath\Utils::type`.
pub const fn jmespath_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Tests truthiness, corresponding to PHP's `JmesPath\Utils::isTruthy`.
///
/// ```
/// use laravel_rust_jmespath_core::is_truthy;
/// use serde_json::json;
/// assert!(is_truthy(&json!(0)));
/// assert!(!is_truthy(&json!([])));
/// ```
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(values) => !values.is_empty(),
        _ => true,
    }
}

/// Tests whether the value is a JSON array, corresponding to PHP's `JmesPath\Utils::isArray`.
pub const fn is_array(value: &Value) -> bool {
    matches!(value, Value::Array(_))
}

/// Tests whether the value is a JSON object, corresponding to PHP's `JmesPath\Utils::isObject`.
pub const fn is_object(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

/// Compares JSON values with default limits, corresponding to PHP's `JmesPath\Utils::isEqual`.
pub fn is_equal(left: &Value, right: &Value) -> Result<bool, JmesPathError> {
    is_equal_bounded(left, right, Limits::default())
}

/// Compares JSON values with explicit depth and work limits.
///
/// Integer and floating-point representations of the same number compare equal.
/// JSON object equality is independent of key order.
pub fn is_equal_bounded(left: &Value, right: &Value, limits: Limits) -> Result<bool, JmesPathError> {
    equal(&Datum::Json(left), &Datum::Json(right), &Budget::new(limits), 1)
}

#[derive(Clone, Copy)]
pub(crate) enum FiniteNumber {
    I64(i64),
    U64(u64),
    F64(f64),
}

impl FiniteNumber {
    pub(crate) fn from_json(number: &Number) -> Result<Self, JmesPathError> {
        if let Some(value) = number.as_i64() {
            Ok(Self::I64(value))
        } else if let Some(value) = number.as_u64() {
            Ok(Self::U64(value))
        } else if let Some(value) = number.as_f64().filter(|value| value.is_finite()) {
            if value == 0.0 && number_has_nonzero_significand(number) {
                return Err(number_out_of_range());
            }
            Ok(Self::F64(value))
        } else {
            Err(number_out_of_range())
        }
    }

    pub(crate) fn parse_json(text: &str) -> Option<Number> {
        let mut bytes = text.as_bytes();
        if let Some(rest) = bytes.strip_prefix(b"-") {
            bytes = rest;
        }
        bytes = match bytes {
            [b'0', rest @ ..] => rest,
            [b'1'..=b'9', ..] => skip_digits(bytes),
            _ => return None,
        };
        if let Some(rest) = bytes.strip_prefix(b".") {
            bytes = skip_digits(rest);
            if bytes.len() == rest.len() {
                return None;
            }
        }
        if let [b'e' | b'E', rest @ ..] = bytes {
            let rest = match rest {
                [b'+' | b'-', tail @ ..] => tail,
                _ => rest,
            };
            bytes = skip_digits(rest);
            if bytes.len() == rest.len() {
                return None;
            }
        }
        if !bytes.is_empty() {
            return None;
        }
        if text != "-0" {
            if let Ok(value) = text.parse::<i64>() {
                return Some(Number::from(value));
            }
            if let Ok(value) = text.parse::<u64>() {
                return Some(Number::from(value));
            }
        }
        let value: f64 = text.parse().ok()?;
        if value == 0.0 {
            if has_nonzero_significand(text) {
                return None;
            }
            return Number::from_f64(0.0);
        }
        Number::from_f64(value)
    }

    pub(crate) fn integer(self) -> Option<i128> {
        match self {
            Self::I64(value) => Some(i128::from(value)),
            Self::U64(value) => Some(i128::from(value)),
            Self::F64(_) => None,
        }
    }

    pub(crate) fn as_f64(self) -> f64 {
        match self {
            Self::I64(value) => value as f64,
            Self::U64(value) => value as f64,
            Self::F64(value) => value,
        }
    }
}

fn skip_digits(bytes: &[u8]) -> &[u8] {
    &bytes[bytes.iter().take_while(|byte| byte.is_ascii_digit()).count()..]
}

fn has_nonzero_significand(text: &str) -> bool {
    for byte in text.bytes() {
        match byte {
            b'e' | b'E' => return false,
            b'1'..=b'9' => return true,
            _ => {}
        }
    }
    false
}

fn number_has_nonzero_significand(number: &Number) -> bool {
    use std::fmt::Write as _;

    struct SignificandScanner {
        in_exponent: bool,
        nonzero: bool,
    }

    impl std::fmt::Write for SignificandScanner {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            if self.in_exponent || self.nonzero {
                return Ok(());
            }
            for byte in s.bytes() {
                match byte {
                    b'e' | b'E' => {
                        self.in_exponent = true;
                        break;
                    }
                    b'1'..=b'9' => {
                        self.nonzero = true;
                        break;
                    }
                    _ => {}
                }
            }
            Ok(())
        }
    }

    let mut scanner = SignificandScanner {
        in_exponent: false,
        nonzero: false,
    };
    let _ = write!(scanner, "{number}");
    scanner.nonzero
}

pub(crate) fn number_out_of_range() -> JmesPathError {
    JmesPathError::InvalidValue {
        message: "number out of finite range".into(),
    }
}

pub(crate) fn compare_numbers(left: FiniteNumber, right: FiniteNumber) -> Ordering {
    fn integer_float(integer: i128, float: f64) -> Ordering {
        // All supported unsigned and signed integers fit in i128. Convert the
        // float to its truncated integer to avoid rounding large integer operands.
        match integer.cmp(&(float as i128)) {
            Ordering::Equal if float.fract() > 0.0 => Ordering::Less,
            Ordering::Equal if float.fract() < 0.0 => Ordering::Greater,
            order => order,
        }
    }

    match (left.integer(), right.integer()) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(a), None) => integer_float(a, right.as_f64()),
        (None, Some(b)) => integer_float(b, left.as_f64()).reverse(),
        (None, None) => {
            let (left, right) = (left.as_f64(), right.as_f64());
            if left == right {
                Ordering::Equal
            } else {
                left.total_cmp(&right)
            }
        }
    }
}

/// Slices an array with Python-style indices, corresponding to PHP's `JmesPath\Utils::slice`.
pub fn slice_array(
    values: &[Value],
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
) -> Result<Vec<Value>, JmesPathError> {
    let budget = Budget::new(Limits::default());
    let mut result = ArrayBuilder::new(&budget)?;
    for index in slice_indices(values.len(), [start, stop, Some(step)])? {
        budget.step()?;
        result.push(Datum::Json(&values[index]), &budget)?;
    }
    match result.finish().to_json(&budget)? {
        Value::Array(values) => Ok(values),
        _ => Err(JmesPathError::Runtime {
            message: "Expected sliced array".to_owned(),
        }),
    }
}

/// Slices a string by Unicode scalar indices, corresponding to PHP's `JmesPath\Utils::slice`.
///
/// ```
/// use laravel_rust_jmespath_core::slice_str;
/// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
/// assert_eq!(slice_str("é☃", None, None, -1)?, "☃é");
/// # Ok(())
/// # }
/// ```
pub fn slice_str(
    value: &str,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
) -> Result<String, JmesPathError> {
    let budget = Budget::new(Limits::default());
    let mut len = 0;
    for _ in value.chars() {
        budget.step()?;
        len += 1;
    }
    let mut indices = slice_indices(len, [start, stop, Some(step)])?.peekable();
    let mut result = String::new();
    let run =
        |chars: &mut dyn Iterator<Item = (usize, char)>, result: &mut String| -> Result<(), JmesPathError> {
            for (index, c) in chars {
                budget.step()?;
                let Some(&next) = indices.peek() else {
                    break;
                };
                if index == next {
                    add(
                        result.len(),
                        c.len_utf8(),
                        budget.limits.max_output_bytes(),
                        LimitKind::OutputBytes,
                    )?;
                    result.push(c);
                    indices.next();
                }
            }
            Ok(())
        };
    let mut run = run;
    if step < 0 {
        run(
            &mut value
                .chars()
                .rev()
                .enumerate()
                .map(|(index, c)| (len - 1 - index, c)),
            &mut result,
        )?;
    } else {
        run(&mut value.chars().enumerate(), &mut result)?;
    }
    Ok(result)
}

pub(crate) fn array_index(len: usize, index: i64) -> Option<usize> {
    let len = len as i128;
    let index = i128::from(index);
    let absolute = if index < 0 { len + index } else { index };
    (0..len).contains(&absolute).then_some(absolute as usize)
}

pub(crate) fn slice_indices(
    len: usize,
    [start, stop, step]: [Option<i64>; 3],
) -> Result<impl Iterator<Item = usize>, JmesPathError> {
    let len = len as i128;
    let step = i128::from(step.unwrap_or(1));
    if step == 0 {
        return Err(JmesPathError::InvalidValue {
            message: "step cannot be 0".to_owned(),
        });
    }

    let (min, max, default_start, default_stop) = if step > 0 {
        (0, len, 0, len)
    } else {
        (-1, len - 1, len - 1, -1)
    };
    let bound = |index: i64| {
        let index = i128::from(index);
        (if index < 0 { len + index } else { index }).clamp(min, max)
    };
    let mut index = start.map_or(default_start, bound);
    let stop = stop.map_or(default_stop, bound);
    Ok(std::iter::from_fn(move || {
        if (step > 0 && index < stop) || (step < 0 && index > stop) {
            let item = index as usize;
            index += step;
            Some(item)
        } else {
            None
        }
    }))
}
