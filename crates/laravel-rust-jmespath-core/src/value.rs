use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{Map, Number, Value};

use crate::budget::{Budget, add, check};
use crate::interpreter::Scope;
use crate::utils::FiniteNumber;
use crate::{Ast, JmesPathError, LimitKind};

/// The evaluator borrows input JSON, and shares intermediate values with lexical
/// scopes. Each constructed container still accounts for its expanded JSON size.
#[derive(Clone)]
pub(crate) enum Datum<'a> {
    Json(&'a Value),
    Shared(Rc<Computed<'a>>),
}

pub(crate) struct Computed<'a> {
    kind: Kind<'a>,
    shape: Shape,
}

enum Kind<'a> {
    Scalar(Value),
    OwnedJson(Value),
    Array(Vec<Datum<'a>>),
    Object(BTreeMap<String, Field<'a>>),
    Reference(&'a Ast, Scope<'a>),
}

pub(crate) enum Array<'d, 'a> {
    Json(&'a [Value]),
    Computed(&'d [Datum<'a>]),
    Owned(&'d [Value]),
}

pub(crate) type Field<'a> = (Datum<'a>, Shape);

pub(crate) enum Object<'d, 'a> {
    Json(&'a Map<String, Value>),
    Computed(&'d BTreeMap<String, Field<'a>>),
    Owned(&'d Map<String, Value>),
}

// Owned values from a custom function can outlive a borrow of their container.
// Shared JSON children keep an owner and a borrowed path is resolved immediately
// by copying only for custom outputs, which are validated and bounded first.
#[derive(Clone)]
pub(crate) enum Item<'a, 'd> {
    Value(Datum<'a>),
    Owned(&'d Value),
}

impl<'a> Item<'a, '_> {
    pub(crate) fn resolve(self, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
        match self {
            Self::Value(value) => Ok(value),
            Self::Owned(value) => {
                let shape = Datum::Json(value).shape(budget, 1)?;
                budget.allocate(shape.nodes, shape.bytes)?;
                Ok(Datum::shared(Kind::OwnedJson(value.clone()), shape))
            }
        }
    }
}

impl<'a, 'd> Array<'d, 'a> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Json(array) => array.len(),
            Self::Owned(array) => array.len(),
            Self::Computed(array) => array.len(),
        }
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = Item<'a, 'd>> {
        let (json, owned, computed) = match *self {
            Self::Json(array) => (array, &[][..], &[][..]),
            Self::Owned(array) => (&[][..], array, &[][..]),
            Self::Computed(array) => (&[][..], &[][..], array),
        };
        json.iter()
            .map(|value| Item::Value(Datum::Json(value)))
            .chain(owned.iter().map(Item::Owned))
            .chain(computed.iter().cloned().map(Item::Value))
    }

    pub(crate) fn get(&self, index: usize) -> Option<Item<'a, 'd>> {
        match *self {
            Self::Json(array) => array.get(index).map(|value| Item::Value(Datum::Json(value))),
            Self::Owned(array) => array.get(index).map(Item::Owned),
            Self::Computed(array) => array.get(index).cloned().map(Item::Value),
        }
    }
}

impl<'a, 'd> Object<'d, 'a> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Json(object) => object.len(),
            Self::Owned(object) => object.len(),
            Self::Computed(object) => object.len(),
        }
    }

    pub(crate) fn get(&self, key: &str, budget: &Budget) -> Result<Option<Item<'a, 'd>>, JmesPathError> {
        budget.scan(
            key.len()
                .saturating_mul(usize::BITS as usize - self.len().leading_zeros() as usize),
        )?;
        Ok(match *self {
            Self::Json(object) => object.get(key).map(|value| Item::Value(Datum::Json(value))),
            Self::Owned(object) => object.get(key).map(Item::Owned),
            Self::Computed(object) => object.get(key).map(|(value, _)| Item::Value(value.clone())),
        })
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&'d str, Item<'a, 'd>)>
    where
        'a: 'd,
    {
        let (json, owned, computed) = match *self {
            Self::Json(object) => (Some(object.iter()), None, None),
            Self::Owned(object) => (None, Some(object.iter()), None),
            Self::Computed(object) => (None, None, Some(object.iter())),
        };
        json.into_iter()
            .flatten()
            .map(|(key, value)| (key.as_str(), Item::Value(Datum::Json(value))))
            .chain(
                owned
                    .into_iter()
                    .flatten()
                    .map(|(key, value)| (key.as_str(), Item::Owned(value))),
            )
            .chain(
                computed
                    .into_iter()
                    .flatten()
                    .map(|(key, (value, _))| (key.as_str(), Item::Value(value.clone()))),
            )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub(crate) nodes: usize,
    pub(crate) bytes: usize,
    depth: usize,
    ownership_depth: usize,
}

impl Shape {
    const fn leaf(bytes: usize) -> Self {
        Self {
            nodes: 1,
            bytes,
            depth: 1,
            ownership_depth: 1,
        }
    }

    fn validate(self, budget: &Budget, depth: usize) -> Result<Self, JmesPathError> {
        budget.depth(depth.saturating_add(self.depth - 1))?;
        budget.depth(self.ownership_depth)?;
        check(
            self.nodes,
            budget.limits.max_output_values(),
            LimitKind::OutputValues,
        )?;
        budget.string_bytes(self.bytes)?;
        Ok(self)
    }

    fn extend(&mut self, child: Self, syntax_bytes: usize, budget: &Budget) -> Result<(), JmesPathError> {
        self.nodes = add(
            self.nodes,
            child.nodes,
            budget.limits.max_output_values(),
            LimitKind::OutputValues,
        )?;
        let max = budget.limits.max_output_bytes();
        let bytes = add(child.bytes, syntax_bytes, max, LimitKind::OutputBytes)?;
        self.bytes = add(self.bytes, bytes, max, LimitKind::OutputBytes)?;
        self.depth = self.depth.max(child.depth + 1);
        self.ownership_depth = self.ownership_depth.max(child.ownership_depth + 1);
        budget.depth(self.depth.max(self.ownership_depth))
    }
}

fn escaped_bytes(text: &[u8], budget: &Budget) -> Result<usize, JmesPathError> {
    let max = budget.limits.max_output_bytes();
    check(text.len(), max, LimitKind::OutputBytes)?;
    budget.scan(text.len())?;
    escaped_len(text, max)
}

pub(crate) fn escaped_len(text: &[u8], max: usize) -> Result<usize, JmesPathError> {
    let mut bytes = text.len();
    for byte in text {
        let extra = match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 8 | 12 => 1,
            0..=31 => 5,
            _ => 0,
        };
        bytes = add(bytes, extra, max, LimitKind::OutputBytes)?;
    }
    Ok(bytes)
}

pub(crate) fn number_bytes(value: &Number) -> Result<usize, JmesPathError> {
    #[derive(Default)]
    struct ByteCount(usize);

    impl std::io::Write for ByteCount {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // Count the original representation without copying its decimal text.
    // With arbitrary_precision, a finite number can still have a long encoding.
    let mut bytes = ByteCount::default();
    serde_json::to_writer(&mut bytes, value).map_err(|error| JmesPathError::Runtime {
        message: error.to_string(),
    })?;
    Ok(bytes.0)
}

fn checked_number(value: &Number, budget: &Budget) -> Result<(FiniteNumber, usize), JmesPathError> {
    let bytes = number_bytes(value)?;
    budget.scan(bytes.saturating_sub(24))?;
    Ok((FiniteNumber::from_json(value)?, bytes))
}

fn string_shape(text: &str, budget: &Budget) -> Result<Shape, JmesPathError> {
    let bytes = add(
        escaped_bytes(text.as_bytes(), budget)?,
        2,
        budget.limits.max_output_bytes(),
        LimitKind::OutputBytes,
    )?;
    Ok(Shape::leaf(bytes))
}

/// A JSON string under construction. Raw bytes and their escaped JSON size are
/// accounted before growing the buffer, including when serde writes in chunks.
pub(crate) struct StringBuilder<'b> {
    budget: &'b Budget,
    raw: Vec<u8>,
    encoded_bytes: usize,
    error: Option<JmesPathError>,
}

impl<'b> StringBuilder<'b> {
    pub(crate) fn new(budget: &'b Budget) -> Result<Self, JmesPathError> {
        budget.allocate(1, 2)?;
        Ok(Self {
            budget,
            raw: Vec::new(),
            encoded_bytes: 2,
            error: None,
        })
    }

    pub(crate) fn push(&mut self, text: &str) -> Result<(), JmesPathError> {
        self.push_bytes(text.as_bytes())
    }

    fn push_bytes(&mut self, text: &[u8]) -> Result<(), JmesPathError> {
        let bytes = escaped_bytes(text, self.budget)?;
        self.encoded_bytes = add(
            self.encoded_bytes,
            bytes,
            self.budget.limits.max_output_bytes(),
            LimitKind::OutputBytes,
        )?;
        self.budget.allocate(0, bytes)?;
        self.raw.extend_from_slice(text);
        Ok(())
    }

    pub(crate) fn serialize(&mut self, value: &impl serde::Serialize) -> Result<(), JmesPathError> {
        serde_json::to_writer(&mut *self, value).map_err(|error| {
            self.error.take().unwrap_or_else(|| JmesPathError::Runtime {
                message: error.to_string(),
            })
        })
    }

    pub(crate) fn finish<'a>(self) -> Result<Datum<'a>, JmesPathError> {
        let text = String::from_utf8(self.raw).map_err(|error| JmesPathError::Runtime {
            message: error.to_string(),
        })?;
        Ok(Datum::shared(
            Kind::Scalar(Value::String(text)),
            Shape::leaf(self.encoded_bytes),
        ))
    }
}

impl std::io::Write for StringBuilder<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self.push_bytes(bytes) {
            Ok(()) => Ok(bytes.len()),
            Err(error) => {
                self.error = Some(error);
                Err(std::io::Error::other("JSON string budget exhausted"))
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> Datum<'a> {
    pub(crate) const NULL: Self = Self::Json(&Value::Null);
    pub(crate) const TRUE: Self = Self::Json(&Value::Bool(true));
    pub(crate) const FALSE: Self = Self::Json(&Value::Bool(false));

    fn shared(kind: Kind<'a>, shape: Shape) -> Self {
        Self::Shared(Rc::new(Computed { kind, shape }))
    }

    fn computed(&self) -> Option<&Kind<'a>> {
        match self {
            Self::Json(_) => None,
            Self::Shared(value) => Some(&value.kind),
        }
    }

    pub(crate) fn reference(tree: &'a Ast, scope: Scope<'a>, budget: &Budget) -> Result<Self, JmesPathError> {
        let mut shape = Shape::leaf(4);
        shape.ownership_depth = scope.as_ref().map_or(1, |frame| frame.ownership_depth + 1);
        budget.depth(shape.ownership_depth)?;
        budget.allocate(1, 0)?;
        Ok(Self::shared(Kind::Reference(tree, scope), shape))
    }

    pub(crate) fn ownership_depth(&self) -> usize {
        match self {
            Self::Json(_) => 1,
            Self::Shared(value) => value.shape.ownership_depth,
        }
    }

    pub(crate) fn as_reference(&self) -> Option<(&'a Ast, &Scope<'a>)> {
        match self.computed() {
            Some(Kind::Reference(tree, scope)) => Some((tree, scope)),
            _ => None,
        }
    }

    pub(crate) fn owned(value: Value, budget: &Budget) -> Result<Self, JmesPathError> {
        let shape = Datum::Json(&value).shape(budget, 1)?;
        budget.allocate(shape.nodes, shape.bytes)?;
        Ok(Self::shared(Kind::OwnedJson(value), shape))
    }

    pub(crate) fn copy_string(value: &str, budget: &Budget) -> Result<Self, JmesPathError> {
        let shape = string_shape(value, budget)?;
        budget.allocate(1, shape.bytes)?;
        Ok(Self::shared(Kind::Scalar(Value::String(value.to_owned())), shape))
    }

    pub(crate) fn number(value: Number, budget: &Budget) -> Result<Self, JmesPathError> {
        let shape = Shape::leaf(checked_number(&value, budget)?.1);
        budget.allocate(1, shape.bytes)?;
        Ok(Self::shared(Kind::Scalar(Value::Number(value)), shape))
    }

    pub(crate) fn boolean(value: bool) -> Self {
        if value { Self::TRUE } else { Self::FALSE }
    }

    pub(crate) fn array(&self) -> Option<Array<'_, 'a>> {
        match self {
            Self::Json(Value::Array(array)) => Some(Array::Json(array)),
            Self::Shared(value) => match &value.kind {
                Kind::Array(array) => Some(Array::Computed(array)),
                Kind::OwnedJson(Value::Array(array)) => Some(Array::Owned(array)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn object(&self) -> Option<Object<'_, 'a>> {
        match self {
            Self::Json(Value::Object(object)) => Some(Object::Json(object)),
            Self::Shared(value) => match &value.kind {
                Kind::Object(object) => Some(Object::Computed(object)),
                Kind::OwnedJson(Value::Object(object)) => Some(Object::Owned(object)),
                _ => None,
            },
            _ => None,
        }
    }

    fn scalar(&self) -> Option<&Value> {
        match self {
            Self::Json(value) => Some(value),
            Self::Shared(value) => match &value.kind {
                Kind::Scalar(value) | Kind::OwnedJson(value) => Some(value),
                _ => None,
            },
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        self.scalar()?.as_str()
    }

    pub(crate) fn as_number(&self, budget: &Budget) -> Result<Option<FiniteNumber>, JmesPathError> {
        self.scalar()
            .and_then(Value::as_number)
            .map(|value| checked_number(value, budget).map(|(number, _)| number))
            .transpose()
    }

    pub(crate) fn is_null(&self) -> bool {
        self.scalar().is_some_and(Value::is_null)
    }

    pub(crate) fn is_truthy(&self) -> bool {
        if let Some(value) = self.scalar() {
            return crate::utils::is_truthy(value);
        }
        self.array().is_some_and(|array| array.len() != 0)
            || self.object().is_some_and(|object| object.len() != 0)
            || self.as_reference().is_some()
    }

    pub(crate) fn type_name(&self) -> &'static str {
        if let Some(value) = self.scalar() {
            return crate::utils::jmespath_type(value);
        }
        match self.computed() {
            Some(Kind::Array(_)) => "array",
            Some(Kind::Object(_)) => "object",
            _ => "expression",
        }
    }

    pub(crate) fn shape(&self, budget: &Budget, depth: usize) -> Result<Shape, JmesPathError> {
        budget.depth(depth)?;
        budget.step()?;
        let shape = match self {
            Self::Shared(value) => value.shape,
            Self::Json(value) => match value {
                Value::Null => Shape::leaf(4),
                Value::Bool(value) => Shape::leaf(if *value { 4 } else { 5 }),
                Value::Number(value) => Shape::leaf(checked_number(value, budget)?.1),
                Value::String(value) => string_shape(value, budget)?,
                Value::Array(values) => {
                    let mut shape = Shape::leaf(2);
                    for (index, value) in values.iter().enumerate() {
                        shape.extend(
                            Datum::Json(value).shape(budget, depth + 1)?,
                            usize::from(index != 0),
                            budget,
                        )?;
                    }
                    shape
                }
                Value::Object(entries) => {
                    let mut shape = Shape::leaf(2);
                    for (index, (key, value)) in entries.iter().enumerate() {
                        let syntax = string_shape(key, budget)?
                            .bytes
                            .saturating_add(1 + usize::from(index != 0));
                        shape.extend(Datum::Json(value).shape(budget, depth + 1)?, syntax, budget)?;
                    }
                    shape
                }
            },
        };
        shape.validate(budget, depth)
    }

    pub(crate) fn to_json(&self, budget: &Budget) -> Result<Value, JmesPathError> {
        self.shape(budget, 1)?;
        self.materialize(budget, 1)
    }

    pub(crate) fn write_json(
        &self,
        output: &mut StringBuilder<'_>,
        depth: usize,
    ) -> Result<(), JmesPathError> {
        output.budget.depth(depth)?;
        output.budget.step()?;
        if let Some(array) = self.array() {
            output.push("[")?;
            for (index, item) in array.iter().enumerate() {
                if index != 0 {
                    output.push(",")?;
                }
                item.write_json(output, depth + 1)?;
            }
            return output.push("]");
        }
        if let Some(object) = self.object() {
            output.push("{")?;
            for (index, (key, item)) in object.iter().enumerate() {
                if index != 0 {
                    output.push(",")?;
                }
                output.serialize(&key)?;
                output.push(":")?;
                item.write_json(output, depth + 1)?;
            }
            return output.push("}");
        }
        let value = self.scalar().ok_or_else(reference_type_error)?;
        output.serialize(value)
    }

    fn materialize(&self, budget: &Budget, depth: usize) -> Result<Value, JmesPathError> {
        budget.depth(depth)?;
        budget.step()?;
        if let Some(array) = self.array() {
            let values = array
                .iter()
                .map(|value| value.materialize(budget, depth + 1))
                .collect::<Result<_, _>>()?;
            return Ok(Value::Array(values));
        }
        if let Some(object) = self.object() {
            let mut entries = Map::new();
            for (key, value) in object.iter() {
                budget.scan(key.len())?;
                entries.insert(key.to_owned(), value.materialize(budget, depth + 1)?);
            }
            return Ok(Value::Object(entries));
        }
        if let Some(text) = self.as_str() {
            budget.scan(text.len())?;
        }
        self.scalar().cloned().ok_or_else(reference_type_error)
    }
}

fn reference_type_error() -> JmesPathError {
    JmesPathError::InvalidType {
        message: "An expression reference cannot be represented as JSON".to_owned(),
    }
}

impl Item<'_, '_> {
    fn write_json(&self, output: &mut StringBuilder<'_>, depth: usize) -> Result<(), JmesPathError> {
        match self {
            Self::Value(value) => value.write_json(output, depth),
            Self::Owned(value) => Datum::Json(value).write_json(output, depth),
        }
    }

    fn materialize(&self, budget: &Budget, depth: usize) -> Result<Value, JmesPathError> {
        match self {
            Self::Value(value) => value.materialize(budget, depth),
            Self::Owned(value) => Datum::Json(value).materialize(budget, depth),
        }
    }
}

pub(crate) struct ArrayBuilder<'a> {
    values: Vec<Datum<'a>>,
    shape: Shape,
}

impl<'a> ArrayBuilder<'a> {
    pub(crate) fn new(budget: &Budget) -> Result<Self, JmesPathError> {
        budget.allocate(1, 0)?;
        Ok(Self {
            values: Vec::new(),
            shape: Shape::leaf(2).validate(budget, 1)?,
        })
    }

    pub(crate) fn push(&mut self, value: Datum<'a>, budget: &Budget) -> Result<(), JmesPathError> {
        self.shape.extend(
            value.shape(budget, 1)?,
            usize::from(!self.values.is_empty()),
            budget,
        )?;
        budget.allocate(1, 0)?;
        self.values.push(value);
        Ok(())
    }

    pub(crate) fn finish(self) -> Datum<'a> {
        Datum::shared(Kind::Array(self.values), self.shape)
    }
}

pub(crate) struct ObjectBuilder<'a> {
    values: BTreeMap<String, Field<'a>>,
    shape: Shape,
}

impl<'a> ObjectBuilder<'a> {
    pub(crate) fn new(budget: &Budget) -> Result<Self, JmesPathError> {
        budget.allocate(1, 0)?;
        Ok(Self {
            values: BTreeMap::new(),
            shape: Shape::leaf(2).validate(budget, 1)?,
        })
    }

    pub(crate) fn insert(
        &mut self,
        key: &str,
        value: Datum<'a>,
        budget: &Budget,
    ) -> Result<(), JmesPathError> {
        let shape = value.shape(budget, 1)?;
        let key_bytes = string_shape(key, budget)?.bytes;
        budget.scan(
            key.len()
                .saturating_mul(usize::BITS as usize - self.values.len().leading_zeros() as usize),
        )?;
        if let Some((entry, previous)) = self.values.get_mut(key) {
            self.shape.nodes -= previous.nodes;
            self.shape.bytes -= previous.bytes;
            self.shape.extend(shape, 0, budget)?;
            *entry = value;
            *previous = shape;
        } else {
            budget.allocate(1, key_bytes)?;
            let syntax = key_bytes.saturating_add(1 + usize::from(!self.values.is_empty()));
            self.shape.extend(shape, syntax, budget)?;
            self.values.insert(key.to_owned(), (value, shape));
        }
        Ok(())
    }

    pub(crate) fn finish(mut self, budget: &Budget) -> Result<Datum<'a>, JmesPathError> {
        self.shape.depth = 1;
        self.shape.ownership_depth = 1;
        for (_, shape) in self.values.values() {
            budget.step()?;
            self.shape.depth = self.shape.depth.max(shape.depth + 1);
            self.shape.ownership_depth = self.shape.ownership_depth.max(shape.ownership_depth + 1);
        }
        Ok(Datum::shared(Kind::Object(self.values), self.shape))
    }
}

pub(crate) fn equal(
    left: &Datum<'_>,
    right: &Datum<'_>,
    budget: &Budget,
    depth: usize,
) -> Result<bool, JmesPathError> {
    budget.depth(depth)?;
    budget.step()?;
    match (left.as_number(budget)?, right.as_number(budget)?) {
        (Some(a), Some(b)) => return Ok(crate::utils::compare_numbers(a, b).is_eq()),
        (None, None) => {}
        _ => return Ok(false),
    }
    match (left.array(), right.array()) {
        (Some(left), Some(right)) => {
            if left.len() != right.len() {
                return Ok(false);
            }
            for (a, b) in left.iter().zip(right.iter()) {
                if !equal_items(&a, &b, budget, depth + 1)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        (None, None) => {}
        _ => return Ok(false),
    }
    match (left.object(), right.object()) {
        (Some(left), Some(right)) => {
            if left.len() != right.len() {
                return Ok(false);
            }
            for (key, val) in left.iter() {
                let Some(other) = right.get(key, budget)? else {
                    return Ok(false);
                };
                if !equal_items(&val, &other, budget, depth + 1)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        (None, None) => {}
        _ => return Ok(false),
    }
    if let (Some(a), Some(b)) = (left.as_str(), right.as_str()) {
        budget.scan(a.len().min(b.len()))?;
        return Ok(a == b);
    }
    Ok(matches!(
        (left.scalar(), right.scalar()),
        (Some(Value::Null), Some(Value::Null))
            | (Some(Value::Bool(true)), Some(Value::Bool(true)))
            | (Some(Value::Bool(false)), Some(Value::Bool(false)))
    ))
}

fn equal_items(
    left: &Item<'_, '_>,
    right: &Item<'_, '_>,
    budget: &Budget,
    depth: usize,
) -> Result<bool, JmesPathError> {
    let left = match left {
        Item::Value(value) => value.clone(),
        Item::Owned(value) => Datum::Json(value),
    };
    let right = match right {
        Item::Value(value) => value.clone(),
        Item::Owned(value) => Datum::Json(value),
    };
    equal(&left, &right, budget, depth)
}
