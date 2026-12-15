// Behaviour from mtdowling/jmespath.php 2.11.0 (MIT).
use std::fmt;

use serde::Serialize;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use crate::budget::{add, check};
use crate::utils::{FiniteNumber, number_out_of_range};
use crate::value::{escaped_len, number_bytes};
use crate::{JmesPathError, LimitKind, Limits};

macro_rules! token_kinds {
    ($($(#[$doc:meta])* $kind:ident => $name:literal),+ $(,)?) => {
        /// A token category from PHP's `JmesPath\Lexer`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
        #[non_exhaustive]
        pub enum TokenKind {
            $($(#[$doc])* #[serde(rename = $name)] $kind),+
        }

        impl TokenKind {
            /// Returns the token's name in PHP's lexer output.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$kind => $name),+ }
            }
        }
    };
}

token_kinds! {
    /// A dot.
    Dot => "dot",
    /// A wildcard.
    Star => "star",
    /// A comma.
    Comma => "comma",
    /// A colon.
    Colon => "colon",
    /// A variable assignment operator.
    Assign => "assign",
    /// The current value marker.
    Current => "current",
    /// The expression reference marker.
    Expref => "expref",
    /// An opening parenthesis.
    LParen => "lparen",
    /// A closing parenthesis.
    RParen => "rparen",
    /// An opening brace.
    LBrace => "lbrace",
    /// A closing brace.
    RBrace => "rbrace",
    /// An opening bracket.
    LBracket => "lbracket",
    /// A closing bracket.
    RBracket => "rbracket",
    /// A flatten operator.
    Flatten => "flatten",
    /// An unquoted identifier.
    Identifier => "identifier",
    /// A variable name.
    Variable => "variable",
    /// A signed index or slice integer.
    Number => "number",
    /// A quoted identifier.
    QuotedIdentifier => "quoted_identifier",
    /// An invalid or unrecognized token.
    Unknown => "unknown",
    /// A pipe operator.
    Pipe => "pipe",
    /// A logical OR operator.
    Or => "or",
    /// A logical AND operator.
    And => "and",
    /// A logical NOT operator.
    Not => "not",
    /// An opening filter marker.
    Filter => "filter",
    /// A raw string or JSON literal.
    Literal => "literal",
    /// End of input.
    Eof => "eof",
    /// A comparison operator.
    Comparator => "comparator",
}

/// Payload of a token from PHP's `JmesPath\Lexer::tokenize`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum TokenValue {
    /// The end-of-input payload.
    None,
    /// An identifier, operator or unknown token.
    Text(String),
    /// An index or slice integer.
    Number(i64),
    /// A raw string or JSON literal.
    Literal(Value),
}

/// A token from PHP's `JmesPath\Lexer::tokenize`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Token {
    /// Token category, serialized as `type`.
    #[serde(rename = "type")]
    pub kind: TokenKind,
    /// Token payload.
    pub value: TokenValue,
    /// PHP lexer position, serialized as `pos`.
    #[serde(rename = "pos")]
    pub position: isize,
    #[serde(skip)]
    pub(crate) literal_depth: usize,
    #[serde(skip)]
    pub(crate) literal_nodes: usize,
}

/// Tokenizes JMESPath input like PHP's `JmesPath\Lexer`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Lexer {
    limits: Limits,
}

impl Lexer {
    /// Creates a lexer with default limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a lexer with the specified limits.
    pub const fn with_limits(limits: Limits) -> Self {
        Self { limits }
    }

    /// Returns tokens followed by EOF, corresponding to PHP's `JmesPath\Lexer::tokenize`.
    ///
    /// ```
    /// use laravel_rust_jmespath_core::{Lexer, TokenKind};
    /// # fn main() -> Result<(), laravel_rust_jmespath_core::JmesPathError> {
    /// assert_eq!(Lexer::new().tokenize("name")?[0].kind, TokenKind::Identifier);
    /// # Ok(())
    /// # }
    /// ```
    pub fn tokenize(&self, input: &str) -> Result<Vec<Token>, JmesPathError> {
        check(
            input.len(),
            self.limits.max_expression_bytes(),
            LimitKind::ExpressionBytes,
        )?;
        let mut scanner = Scanner {
            input,
            offset: 0,
            limits: self.limits,
            literal_nodes: 0,
        };
        let mut tokens = Vec::new();
        loop {
            scanner.consume_while(is_space);
            check(
                tokens.len().saturating_add(1),
                self.limits.max_tokens(),
                LimitKind::Tokens,
            )?;
            let token = scanner.next()?;
            let eof = token.kind == TokenKind::Eof;
            tokens.push(token);
            if eof {
                return Ok(tokens);
            }
        }
    }
}

struct Scanner<'a> {
    input: &'a str,
    offset: usize,
    limits: Limits,
    literal_nodes: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.input[self.offset..].chars().next()
    }

    fn take(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.offset += c.len_utf8();
        Some(c)
    }

    fn consume_while(&mut self, predicate: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&predicate) {
            self.take();
        }
    }

    fn next(&mut self) -> Result<Token, JmesPathError> {
        use TokenKind::*;
        let start = self.offset;
        let mut token = Token {
            kind: Eof,
            value: TokenValue::None,
            position: start as isize,
            literal_depth: 0,
            literal_nodes: 0,
        };
        let Some(c) = self.take() else {
            token.position = self.input.chars().count() as isize;
            return Ok(token);
        };
        token.position = start as isize;
        token.kind = match c {
            '.' => Dot,
            '*' => Star,
            ',' => Comma,
            ':' => Colon,
            '@' => Current,
            '(' => LParen,
            ')' => RParen,
            '{' => LBrace,
            '}' => RBrace,
            ']' => RBracket,
            '[' => match self.peek() {
                Some(']') => {
                    self.take();
                    Flatten
                }
                Some('?') => {
                    self.take();
                    Filter
                }
                _ => LBracket,
            },
            c if identifier_start(c) => {
                self.consume_while(identifier_continue);
                Identifier
            }
            '$' if self.peek().is_some_and(identifier_start) => {
                self.consume_while(identifier_continue);
                token.value = TokenValue::Text(self.input[start + 1..self.offset].to_owned());
                Variable
            }
            '-' | '0'..='9' => {
                self.consume_while(|c| c.is_ascii_digit());
                if let Ok(number) = self.input[start..self.offset].parse::<i64>() {
                    token.value = TokenValue::Number(number);
                    Number
                } else {
                    Unknown
                }
            }
            '\'' | '"' | '`' => return self.delimited(token, c),
            '|' | '&' | '=' | '!' | '<' | '>' => {
                let (suffix, single, double) = match c {
                    '|' => ('|', Pipe, Or),
                    '&' => ('&', Expref, And),
                    '=' => ('=', Assign, Comparator),
                    '!' => ('=', Not, Comparator),
                    _ => ('=', Comparator, Comparator),
                };
                let kind = if self.peek() == Some(suffix) {
                    self.take();
                    double
                } else {
                    single
                };
                // PHP's matchOr reports the ending byte, or -1 at the end of the stream.
                token.position = if self.offset == self.input.len() {
                    -1
                } else {
                    (self.offset - 1) as isize
                };
                kind
            }
            _ => Unknown,
        };
        if token.value == TokenValue::None {
            token.value = TokenValue::Text(self.input[start..self.offset].to_owned());
        }
        Ok(token)
    }

    fn delimited(&mut self, mut token: Token, delimiter: char) -> Result<Token, JmesPathError> {
        let start = self.offset;
        let mut end = start;
        let mut closed = false;
        while let Some(c) = self.take() {
            if c == delimiter {
                closed = true;
                break;
            }
            if c == '\\' {
                self.take();
            }
            end = self.offset;
        }
        let body = &self.input[start..end];
        token.kind = TokenKind::Unknown;
        if !closed {
            token.value = TokenValue::Text(if delimiter == '\'' {
                unescape_delimiter(body, delimiter)
            } else {
                body.to_owned()
            });
            return Ok(token);
        }
        match delimiter {
            '\'' => {
                check(
                    body.len() - body.match_indices("\\'").count(),
                    self.limits.max_output_bytes(),
                    LimitKind::OutputBytes,
                )?;
                token.kind = TokenKind::Literal;
                token.value = TokenValue::Literal(Value::String(unescape_delimiter(body, delimiter)));
                self.literal(&mut token, 1, 1)?;
            }
            '"' => {
                let quoted = &self.input[start - 1..self.offset];
                if let Some((Value::String(value), _, _)) = decode_json(quoted, self.limits, 0)? {
                    token.kind = TokenKind::QuotedIdentifier;
                    token.value = TokenValue::Text(value);
                } else {
                    token.value = TokenValue::Text(quoted.to_owned());
                }
            }
            _ => {
                let body = unescape_delimiter(body, delimiter);
                let decoded = match decode_json(&body, self.limits, self.literal_nodes)? {
                    Some(decoded) => Some(decoded),
                    // PHP also accepts backtick-delimited strings without double quotes.
                    None => decode_json(&format!("\"{body}\""), self.limits, self.literal_nodes)?,
                };
                if let Some((value, depth, nodes)) = decoded {
                    token.kind = TokenKind::Literal;
                    token.value = TokenValue::Literal(value);
                    self.literal(&mut token, depth, nodes)?;
                } else {
                    token.value = TokenValue::Text(body);
                }
            }
        }
        Ok(token)
    }

    fn literal(&mut self, token: &mut Token, depth: usize, nodes: usize) -> Result<(), JmesPathError> {
        check(depth, self.limits.ast_depth(), LimitKind::AstDepth)?;
        self.literal_nodes = add(
            self.literal_nodes,
            nodes,
            self.limits.max_ast_nodes(),
            LimitKind::AstNodes,
        )?;
        token.literal_depth = depth;
        token.literal_nodes = nodes;
        Ok(())
    }
}

fn unescape_delimiter(body: &str, delimiter: char) -> String {
    // Both the PHP lexer and the pinned compliance suite preserve paired backslashes.
    let mut result = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let next = chars.next();
            if next != Some(delimiter) {
                result.push(c);
            }
            result.extend(next);
        } else {
            result.push(c);
        }
    }
    result
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

pub(crate) fn identifier_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic()
}

pub(crate) fn identifier_continue(c: char) -> bool {
    identifier_start(c) || c.is_ascii_digit()
}

fn decode_json(
    input: &str,
    limits: Limits,
    previous_nodes: usize,
) -> Result<Option<(Value, usize, usize)>, JmesPathError> {
    let mut budget = LiteralBudget {
        limits,
        nodes: previous_nodes,
        depth: 0,
        bytes: 0,
        error: None,
    };
    let mut deserializer = serde_json::Deserializer::from_str(input);
    let result = LiteralSeed {
        budget: &mut budget,
        depth: 1,
    }
    .deserialize(&mut deserializer)
    .and_then(|value| deserializer.end().map(|()| value));
    if let Some(error) = budget.error {
        return Err(error);
    }
    match result {
        Ok(value) => Ok(Some((value, budget.depth, budget.nodes - previous_nodes))),
        Err(error) if error.to_string().starts_with("number out of range") => Err(number_out_of_range()),
        Err(_) => Ok(None),
    }
}

struct LiteralBudget {
    limits: Limits,
    nodes: usize,
    depth: usize,
    bytes: usize,
    error: Option<JmesPathError>,
}

impl LiteralBudget {
    fn record<T, E: de::Error>(&mut self, result: Result<T, JmesPathError>) -> Result<T, E> {
        result.map_err(|error| {
            let serde_error = E::custom(&error);
            self.error = Some(error);
            serde_error
        })
    }

    fn node<E: de::Error>(&mut self, depth: usize) -> Result<(), E> {
        self.record(check(depth, self.limits.ast_depth(), LimitKind::AstDepth))?;
        self.nodes = self.record(add(
            self.nodes,
            1,
            self.limits.max_ast_nodes(),
            LimitKind::AstNodes,
        ))?;
        self.depth = self.depth.max(depth);
        Ok(())
    }

    fn charge<E: de::Error>(&mut self, bytes: usize) -> Result<(), E> {
        self.bytes = self.record(add(
            self.bytes,
            bytes,
            self.limits.max_output_bytes(),
            LimitKind::OutputBytes,
        ))?;
        Ok(())
    }

    fn string<E: de::Error>(&mut self, value: &str, syntax: usize) -> Result<(), E> {
        // serde_json's temporary decoding buffer is bounded by the query size.
        // Check the decoded length before allocating a retained string or key.
        let bytes = self.record(escaped_len(value.as_bytes(), self.limits.max_output_bytes()))?;
        self.charge(bytes.saturating_add(syntax))
    }
}

struct LiteralSeed<'a> {
    budget: &'a mut LiteralBudget,
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for LiteralSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        self.budget.node(self.depth)?;
        deserializer.deserialize_any(self)
    }
}

impl LiteralSeed<'_> {
    fn number<E: de::Error>(self, value: Number) -> Result<Value, E> {
        let bytes = self.budget.record(number_bytes(&value))?;
        self.budget.charge(bytes)?;
        Ok(Value::Number(value))
    }
}

impl<'de> Visitor<'de> for LiteralSeed<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        self.budget.charge(4)?;
        Ok(Value::Null)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        self.budget.charge(if value { 4 } else { 5 })?;
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        self.number(value.into())
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        self.number(value.into())
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        let number = self
            .budget
            .record(Number::from_f64(value).ok_or_else(number_out_of_range))?;
        self.number(number)
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        self.budget.string(value, 2)?;
        Ok(Value::String(value.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        self.budget.charge(2)?;
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(LiteralSeed {
            budget: self.budget,
            depth: self.depth + 1,
        })? {
            self.budget.charge(usize::from(!values.is_empty()))?;
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(key) = map.next_key_seed(LiteralKey(self.budget))? {
            let Some(key) = key else {
                let text: String = map.next_value()?;
                let number = self
                    .budget
                    .record(FiniteNumber::parse_json(&text).ok_or_else(number_out_of_range))?;
                return self.number(number);
            };
            self.budget.charge(if values.is_empty() { 2 } else { 1 })?;
            let value = map.next_value_seed(LiteralSeed {
                budget: self.budget,
                depth: self.depth + 1,
            })?;
            values.insert(key, value);
        }
        if values.is_empty() {
            self.budget.charge(2)?;
        }
        Ok(Value::Object(values))
    }
}

struct LiteralKey<'a>(&'a mut LiteralBudget);

impl<'de> DeserializeSeed<'de> for LiteralKey<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_newtype_struct("JmesPathLiteralKey", self)
    }
}

impl<'de> Visitor<'de> for LiteralKey<'_> {
    type Value = Option<String>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object key or serde_json's number marker")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        // serde_json wraps actual object keys in a newtype when requested.
        struct ObjectKey<'a>(&'a mut LiteralBudget);

        impl Visitor<'_> for ObjectKey<'_> {
            type Value = String;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object key")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> Result<String, E> {
                self.0.string(key, 3)?;
                Ok(key.to_owned())
            }
        }

        deserializer.deserialize_str(ObjectKey(self.0)).map(Some)
    }

    fn visit_borrowed_str<E: de::Error>(self, key: &'de str) -> Result<Self::Value, E> {
        // The arbitrary_precision synthetic key forwards the newtype request
        // to deserialize_any. Real object keys, including this spelling, use
        // visit_newtype_struct above.
        if key == "$serde_json::private::Number" {
            Ok(None)
        } else {
            Err(E::custom("unexpected serde_json number marker"))
        }
    }
}
