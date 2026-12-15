// Behaviour from mtdowling/jmespath.php 2.11.0 (MIT).
use std::collections::VecDeque;

use crate::budget::{add, check};
use crate::{Ast, Comparator, JmesPathError, Lexer, LimitKind, Limits, Token, TokenKind, TokenValue};

/// A JMESPath Pratt parser corresponding to PHP's `JmesPath\Parser`.
///
/// ```
/// use laravel_rust_jmespath_core::{Ast, Parser};
/// let parsed = Parser::new().parse("name");
/// assert!(matches!(parsed, Ok(Ast::Field(name)) if name == "name"));
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct Parser {
    limits: Limits,
}

impl Parser {
    /// Creates a parser with default limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a parser with explicit limits.
    pub const fn with_limits(limits: Limits) -> Self {
        Self { limits }
    }

    /// Parses a query into an AST, corresponding to PHP's `JmesPath\Parser::parse`.
    pub fn parse(&self, expression: &str) -> Result<Ast, JmesPathError> {
        self.parse_counted(expression).map(|(ast, _)| ast)
    }

    pub(crate) fn parse_counted(&self, expression: &str) -> Result<(Ast, usize), JmesPathError> {
        let tokens = Lexer::with_limits(self.limits).tokenize(expression)?;
        self.parse_counted_tokens(expression, tokens)
    }

    fn parse_counted_tokens(
        &self,
        expression: &str,
        tokens: Vec<Token>,
    ) -> Result<(Ast, usize), JmesPathError> {
        let mut state = State {
            tokens: tokens.into(),
            expression,
            limits: self.limits,
            nodes: 0,
            index: 0,
        };
        let node = state.expression(0, 1)?;
        if state.kind() != TokenKind::Eof {
            return Err(state.syntax("Did not reach the end of the token stream"));
        }
        Ok((node.ast, state.nodes))
    }
}

struct Node {
    ast: Ast,
    height: usize,
    callable: bool,
}

struct State<'a> {
    tokens: VecDeque<Token>,
    expression: &'a str,
    limits: Limits,
    nodes: usize,
    index: usize,
}

use TokenKind as T;

fn binding_power(kind: T) -> u8 {
    match kind {
        T::Pipe => 1,
        T::Or => 2,
        T::And => 3,
        T::Comparator => 5,
        T::Flatten => 9,
        T::Star => 20,
        T::Filter => 21,
        T::Dot => 40,
        T::Not => 45,
        T::LBrace => 50,
        T::LBracket => 55,
        T::LParen => 60,
        _ => 0,
    }
}

impl State<'_> {
    fn kind(&self) -> T {
        self.tokens.front().map_or(T::Eof, |token| token.kind)
    }

    fn next_kind(&self) -> T {
        self.tokens.get(1).map_or(T::Eof, |token| token.kind)
    }

    fn word(&self, word: &str) -> bool {
        matches!(self.tokens.front(), Some(Token { kind: T::Identifier, value: TokenValue::Text(value), .. }) if value == word)
    }

    fn is_let(&self) -> bool {
        self.word("let") && self.next_kind() == T::Variable
    }

    fn take(&mut self) -> Option<Token> {
        self.index += 1;
        self.tokens.pop_front()
    }

    fn take_if(&mut self, kind: T) -> bool {
        if self.kind() == kind {
            self.take();
            true
        } else {
            false
        }
    }

    fn require(&mut self, kind: T) -> Result<(), JmesPathError> {
        if self.take_if(kind) {
            Ok(())
        } else {
            Err(self.expected(&[kind]))
        }
    }

    fn text(&mut self) -> Result<String, JmesPathError> {
        match self.take().map(|token| token.value) {
            Some(TokenValue::Text(value)) => Ok(value),
            _ => Err(self.syntax("Expected text token")),
        }
    }

    fn syntax(&self, message: impl Into<String>) -> JmesPathError {
        JmesPathError::Syntax {
            message: message.into(),
            position: self.tokens.front().map_or_else(
                || self.expression.chars().count(),
                |token| token.position.max(0) as usize,
            ),
            expression: self.expression.to_owned(),
        }
    }

    fn expected(&self, kinds: &[T]) -> JmesPathError {
        let expected = kinds
            .iter()
            .map(|kind| kind.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let found = match self.tokens.front().map(|token| &token.value) {
            Some(TokenValue::Text(text)) => text.clone(),
            Some(TokenValue::Number(number)) => number.to_string(),
            Some(TokenValue::Literal(value)) => {
                value.as_str().map_or_else(|| value.to_string(), str::to_owned)
            }
            _ => String::new(),
        };
        self.syntax(format!(
            "Expected one of the following: {expected}; found {} \"{found}\"",
            self.kind().as_str()
        ))
    }

    fn unexpected(&self) -> JmesPathError {
        let kind = self.kind().as_str();
        self.syntax(format!(
            "Unexpected \"{kind}\" token (nud_{kind}). Expected one of the following tokens: \
             \"identifier\", \"quoted_identifier\", \"variable\", \"current\", \"literal\", \"expref\", \
             \"not\", \"lparen\", \"lbrace\", \"flatten\", \"filter\", \"star\", \"lbracket\""
        ))
    }

    fn count(&mut self, count: usize) -> Result<(), JmesPathError> {
        self.nodes = add(
            self.nodes,
            count,
            self.limits.max_ast_nodes(),
            LimitKind::AstNodes,
        )?;
        Ok(())
    }

    fn node(&mut self, ast: Ast, height: usize) -> Result<Node, JmesPathError> {
        check(height, self.limits.ast_depth(), LimitKind::AstDepth)?;
        self.count(1)?;
        Ok(Node {
            ast,
            height,
            callable: false,
        })
    }

    fn leaf(&mut self, ast: Ast) -> Result<Node, JmesPathError> {
        self.node(ast, 1)
    }

    fn unary(&mut self, child: Node, make: impl FnOnce(Box<Ast>) -> Ast) -> Result<Node, JmesPathError> {
        self.node(make(Box::new(child.ast)), child.height + 1)
    }

    fn binary(
        &mut self,
        left: Node,
        right: Node,
        make: impl FnOnce(Box<Ast>, Box<Ast>) -> Ast,
    ) -> Result<Node, JmesPathError> {
        self.node(
            make(Box::new(left.ast), Box::new(right.ast)),
            left.height.max(right.height) + 1,
        )
    }

    fn expression(&mut self, power: u8, depth: usize) -> Result<Node, JmesPathError> {
        check(depth, self.limits.ast_depth(), LimitKind::AstDepth)?;
        let mut left = self.prefix(depth)?;
        while power < binding_power(self.kind()) {
            left = self.infix(left, depth)?;
        }
        Ok(left)
    }

    fn prefix(&mut self, depth: usize) -> Result<Node, JmesPathError> {
        match self.kind() {
            T::Identifier if self.is_let() => self.let_expression(depth),
            T::Identifier | T::QuotedIdentifier => {
                let callable = self.kind() == T::Identifier;
                let name = self.text()?;
                if !callable && self.kind() == T::LParen {
                    return Err(self.syntax(format!("Token {} not allowed to be lparen", self.index)));
                }
                let mut field = self.leaf(Ast::Field(name))?;
                field.callable = callable;
                Ok(field)
            }
            T::Variable => {
                let name = self.text()?;
                self.leaf(Ast::Variable(name))
            }
            T::Current => {
                self.take();
                self.leaf(Ast::Current)
            }
            T::Literal => {
                let Some(Token {
                    value: TokenValue::Literal(value),
                    literal_depth,
                    literal_nodes,
                    ..
                }) = self.take()
                else {
                    return Err(self.syntax("Expected literal payload"));
                };
                self.count(literal_nodes.saturating_sub(1))?;
                self.node(Ast::Literal(value), literal_depth)
            }
            T::Expref | T::Not => {
                let kind = self.kind();
                self.take();
                let child = self.expression(binding_power(kind), depth + 1)?;
                let make = if kind == T::Not {
                    Ast::Not
                } else {
                    Ast::ExpressionReference
                };
                self.unary(child, make)
            }
            T::LParen => {
                self.take();
                let mut inner = self.expression(0, depth + 1)?;
                if !self.take_if(T::RParen) {
                    return Err(self.syntax("Unclosed `(`"));
                }
                inner.callable = false;
                Ok(inner)
            }
            T::LBrace => self.hash(depth),
            T::Flatten | T::Filter | T::Star => {
                let current = self.leaf(Ast::Current)?;
                let kind = self.kind();
                self.take();
                self.project_operator(current, kind, depth)
            }
            T::LBracket => {
                self.take();
                match self.kind() {
                    T::Number | T::Colon => self.index_or_slice(depth),
                    T::Star if self.next_kind() == T::RBracket => {
                        let current = self.leaf(Ast::Current)?;
                        self.array_wildcard(current, depth)
                    }
                    _ => self.list(depth),
                }
            }
            _ => Err(self.unexpected()),
        }
    }

    fn infix(&mut self, left: Node, depth: usize) -> Result<Node, JmesPathError> {
        let kind = self.kind();
        match kind {
            T::LBracket => {
                self.take();
                match self.kind() {
                    T::Number | T::Colon => {
                        let right = self.index_or_slice(depth)?;
                        self.binary(left, right, Ast::Subexpression)
                    }
                    T::Star => self.array_wildcard(left, depth),
                    _ => Err(self.expected(&[T::Number, T::Colon, T::Star])),
                }
            }
            T::Dot => {
                self.take();
                if self.take_if(T::Star) {
                    self.project_operator(left, T::Star, depth)
                } else {
                    let right = self.dot_operand(binding_power(T::Dot), depth)?;
                    self.binary(left, right, Ast::Subexpression)
                }
            }
            T::LParen => self.call(left, depth),
            T::Flatten | T::Filter => {
                self.take();
                self.project_operator(left, kind, depth)
            }
            T::Comparator => {
                let operator = match self.text()?.as_str() {
                    "==" => Comparator::Equal,
                    "!=" => Comparator::NotEqual,
                    "<" => Comparator::Less,
                    "<=" => Comparator::LessEqual,
                    ">" => Comparator::Greater,
                    ">=" => Comparator::GreaterEqual,
                    _ => return Err(self.syntax("Invalid comparator")),
                };
                let right = self.expression(binding_power(kind), depth + 1)?;
                self.binary(left, right, |a, b| Ast::Compare(operator, a, b))
            }
            T::Pipe | T::And | T::Or => {
                self.take();
                let right = self.expression(binding_power(kind), depth + 1)?;
                let make = match kind {
                    T::Pipe => Ast::Pipe,
                    T::And => Ast::And,
                    _ => Ast::Or,
                };
                self.binary(left, right, make)
            }
            _ => Err(self.syntax(format!("Unexpected \"{}\" after expression", kind.as_str()))),
        }
    }

    fn project_operator(&mut self, left: Node, kind: T, depth: usize) -> Result<Node, JmesPathError> {
        let power = binding_power(kind);
        match kind {
            T::Star => {
                let projection = self.projection(power, depth)?;
                self.binary(left, projection, Ast::ObjectProjection)
            }
            T::Flatten => {
                let left = self.unary(left, Ast::Flatten)?;
                let projection = self.projection(power, depth)?;
                self.binary(left, projection, Ast::ArrayProjection)
            }
            _ => {
                let predicate = self.expression(0, depth + 1)?;
                if !self.take_if(T::RBracket) {
                    return Err(self.syntax("Expected a closing rbracket for the filter"));
                }
                let projection = self.projection(power, depth)?;
                let condition = self.binary(predicate, projection, Ast::Condition)?;
                self.binary(left, condition, Ast::ArrayProjection)
            }
        }
    }

    fn projection(&mut self, power: u8, depth: usize) -> Result<Node, JmesPathError> {
        let kind = self.kind();
        if binding_power(kind) < 10 {
            return self.leaf(Ast::Current);
        }
        match kind {
            T::Dot => {
                self.take();
                self.dot_operand(power, depth)
            }
            T::LBracket | T::Filter => self.expression(power, depth + 1),
            _ => Err(self.syntax("Syntax error after projection")),
        }
    }

    fn dot_operand(&mut self, power: u8, depth: usize) -> Result<Node, JmesPathError> {
        match self.kind() {
            T::Identifier if self.is_let() => Err(self.syntax("A let expression is not allowed after a dot")),
            T::Identifier | T::QuotedIdentifier | T::Star | T::Filter => self.expression(power, depth + 1),
            T::LBrace => self.hash(depth),
            T::LBracket => {
                self.take();
                self.list(depth)
            }
            _ => Err(self.expected(&[
                T::Identifier,
                T::QuotedIdentifier,
                T::Star,
                T::LBrace,
                T::LBracket,
                T::Filter,
            ])),
        }
    }

    fn array_wildcard(&mut self, left: Node, depth: usize) -> Result<Node, JmesPathError> {
        self.require(T::Star)?;
        self.require(T::RBracket)?;
        let right = self.projection(binding_power(T::Star), depth)?;
        self.binary(left, right, Ast::ArrayProjection)
    }

    fn index_or_slice(&mut self, depth: usize) -> Result<Node, JmesPathError> {
        let mut parts = [None; 3];
        let mut colons = 0usize;
        loop {
            if self.kind() == T::Number
                && let Some(Token {
                    value: TokenValue::Number(value),
                    ..
                }) = self.take()
                && let Some(part) = parts.get_mut(colons)
            {
                *part = Some(value);
            }
            if self.take_if(T::Colon) {
                colons += 1;
            } else {
                self.require(T::RBracket)?;
                break;
            }
        }
        match colons {
            0 => match parts[0] {
                Some(index) => self.leaf(Ast::Index(index)),
                None => Err(self.syntax("Expected an index")),
            },
            1 | 2 => {
                let slice = self.leaf(Ast::Slice(parts))?;
                let right = self.projection(binding_power(T::Star), depth)?;
                self.binary(slice, right, Ast::ArrayProjection)
            }
            _ => Err(self.syntax("Invalid array slice syntax: too many colons")),
        }
    }

    fn sequence(&mut self, depth: usize, close: T) -> Result<(Vec<Ast>, usize), JmesPathError> {
        let mut children = Vec::new();
        let mut height = 0;
        loop {
            let node = self.expression(0, depth + 1)?;
            height = height.max(node.height);
            children.push(node.ast);
            if self.take_if(close) {
                return Ok((children, height));
            }
            self.require(T::Comma)?;
            if self.kind() == close {
                return Err(self.syntax(format!(
                    "Token {} not allowed to be {}",
                    self.index,
                    close.as_str()
                )));
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Node, JmesPathError> {
        let (children, height) = self.sequence(depth, T::RBracket)?;
        self.node(Ast::MultiSelectList(children), height + 1)
    }

    fn call(&mut self, left: Node, depth: usize) -> Result<Node, JmesPathError> {
        let Ast::Field(name) = left.ast else {
            return Err(self.syntax("Invalid function name"));
        };
        if !left.callable {
            return Err(self.syntax("Invalid function name"));
        }
        // The identifier names the call and does not occupy a child node.
        self.nodes -= 1;
        self.require(T::LParen)?;
        let (args, height) = if self.take_if(T::RParen) {
            (Vec::new(), 0)
        } else {
            self.sequence(depth, T::RParen)?
        };
        self.node(Ast::Function(name, args), height + 1)
    }

    fn hash(&mut self, depth: usize) -> Result<Node, JmesPathError> {
        self.require(T::LBrace)?;
        let mut entries = Vec::new();
        let mut height = 0;
        loop {
            if !matches!(self.kind(), T::Identifier | T::QuotedIdentifier) {
                return Err(self.expected(&[T::QuotedIdentifier, T::Identifier]));
            }
            self.count(1)?;
            let key = self.text()?;
            self.require(T::Colon)?;
            let node = self.expression(0, depth + 1)?;
            height = height.max(node.height + 1);
            entries.push((key, node.ast));
            if self.take_if(T::RBrace) {
                break;
            }
            self.require(T::Comma)?;
        }
        self.node(Ast::MultiSelectHash(entries), height + 1)
    }

    fn let_expression(&mut self, depth: usize) -> Result<Node, JmesPathError> {
        self.take();
        self.count(1)?;
        let mut bindings = Vec::new();
        let mut height = 0;
        loop {
            if self.kind() != T::Variable {
                return Err(self.expected(&[T::Variable]));
            }
            self.count(1)?;
            let name = self.text()?;
            self.require(T::Assign)?;
            let node = self.expression(0, depth + 1)?;
            height = height.max(node.height + 2);
            bindings.push((name, node.ast));
            if !self.take_if(T::Comma) {
                break;
            }
        }
        if !self.word("in") {
            return Err(self.syntax("Expected \"in\" after the let bindings"));
        }
        self.take();
        let body = self.expression(0, depth + 1)?;
        self.node(
            Ast::Let(bindings, Box::new(body.ast)),
            height.max(body.height) + 1,
        )
    }
}
