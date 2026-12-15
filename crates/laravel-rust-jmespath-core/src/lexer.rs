// Behaviour from mtdowling/jmespath.php 2.11.0 (MIT).
use serde::Serialize;
use serde_json::Value;

use crate::budget::{add, check};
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
                match serde_json::from_str::<String>(quoted) {
                    Ok(value) => {
                        token.kind = TokenKind::QuotedIdentifier;
                        token.value = TokenValue::Text(value);
                    }
                    Err(_) => token.value = TokenValue::Text(quoted.to_owned()),
                }
            }
            _ => {
                let body = unescape_delimiter(body, delimiter);
                let (depth, count) = literal_shape(&body, self.limits, self.literal_nodes)?;
                match serde_json::from_str::<Value>(&body) {
                    Ok(value) => {
                        token.kind = TokenKind::Literal;
                        token.value = TokenValue::Literal(value);
                        self.literal(&mut token, depth.max(1), count.max(1))?;
                    }
                    Err(error) if error.to_string().starts_with("number out of range") => {
                        return Err(JmesPathError::InvalidValue {
                            message: "JSON literal number is out of range".to_owned(),
                        });
                    }
                    Err(_) => {
                        check_json_string(&mut body.chars().peekable(), self.limits)?;
                        let quoted = format!("\"{body}\"");
                        match serde_json::from_str::<String>(&quoted) {
                            Ok(value) => {
                                check(
                                    value.len(),
                                    self.limits.max_output_bytes(),
                                    LimitKind::OutputBytes,
                                )?;
                                token.kind = TokenKind::Literal;
                                token.value = TokenValue::Literal(Value::String(value));
                                self.literal(&mut token, 1, 1)?;
                            }
                            Err(_) => token.value = TokenValue::Text(body),
                        }
                    }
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

// Scan before deserializing. Container nesting and value counts are bounded even
// for malformed documents. Quoted object keys are skipped when counting values.
fn literal_shape(
    input: &str,
    limits: Limits,
    already_counted: usize,
) -> Result<(usize, usize), JmesPathError> {
    let mut chars = input.chars().peekable();
    let mut nesting = 0usize;
    let mut depth = 0;
    let mut nodes = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '}' | ']' => {
                nesting = nesting.saturating_sub(1);
                continue;
            }
            '[' | '{' => {}
            ':' | ',' | ' ' | '\t' | '\r' | '\n' => continue,
            '"' => {
                check_json_string(&mut chars, limits)?;
                while chars.peek().is_some_and(|c| is_space(*c)) {
                    chars.next();
                }
                if chars.peek() == Some(&':') {
                    continue;
                }
            }
            _ => {
                while chars
                    .peek()
                    .is_some_and(|c| !is_space(*c) && !matches!(c, '[' | ']' | '{' | '}' | ':' | ',' | '"'))
                {
                    chars.next();
                }
            }
        }
        let level = nesting.saturating_add(1);
        check(level, limits.ast_depth(), LimitKind::AstDepth)?;
        depth = depth.max(level);
        nodes = add(nodes, 1, limits.max_ast_nodes(), LimitKind::AstNodes)?;
        add(
            already_counted,
            nodes,
            limits.max_ast_nodes(),
            LimitKind::AstNodes,
        )?;
        if matches!(c, '[' | '{') {
            nesting = level;
        }
    }
    Ok((depth, nodes))
}

// The opening quote has already been consumed. This bounds string decoding
// before serde_json allocates for a literal, including nested string values.
fn check_json_string(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    limits: Limits,
) -> Result<(), JmesPathError> {
    let mut bytes = 0;
    while let Some(c) = chars.next() {
        let width = match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('u') => {
                    let mut code = 0;
                    for _ in 0..4 {
                        let Some(digit) = chars.peek().and_then(|c| c.to_digit(16)) else {
                            break;
                        };
                        chars.next();
                        code = code * 16 + digit;
                    }
                    match code {
                        0..=0x7f => 1,
                        0x80..=0x7ff | 0xd800..=0xdfff => 2,
                        _ => 3,
                    }
                }
                Some(escaped) => escaped.len_utf8(),
                None => 0,
            },
            _ => c.len_utf8(),
        };
        bytes = add(bytes, width, limits.max_output_bytes(), LimitKind::OutputBytes)?;
    }
    Ok(())
}
