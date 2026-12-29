#![deny(clippy::float_arithmetic)]

//! Exact Zero-Float Parametric Expression Engine (`Decimal` arithmetic only).
//!
//! Evaluates engineering expressions like `span_mm / 2 + flange_mm * 2` without any floating point,
//! supporting topological ordering, dependency tracking, and cycle detection.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ParamError {
    #[error("unknown parameter reference: {0}")]
    UnknownParam(String),
    #[error("cyclic parameter dependency involving: {0}")]
    CycleDetected(String),
    #[error("expression parse error: {0}")]
    ParseError(String),
    #[error("division by zero in expression: {0}")]
    DivisionByZero(String),
    #[error("decimal arithmetic overflow in expression: {0}")]
    Overflow(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParameterDef {
    pub name: String,
    pub expression: String, // e.g. "12000" or "bay_span_mm * 2"
    pub unit: String,       // "mm", "m", "days", "kN/m2", "ratio"
    pub description: String,
    pub min_value: Option<Decimal>,
    pub max_value: Option<Decimal>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExactParamStore {
    pub defs: BTreeMap<String, ParameterDef>,
    pub evaluated: BTreeMap<String, Decimal>,
}

impl ExactParamStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, def: ParameterDef) -> Result<Decimal, ParamError> {
        let name = def.name.clone();
        let mut chars = name.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err(ParamError::ParseError("invalid parameter name".into()));
        }
        // Evaluate an independent copy: a failed cycle, missing reference,
        // invalid expression or overflow must not replace a valid definition.
        let mut staged = self.clone();
        staged.defs.insert(name.clone(), def);
        staged.evaluate_all()?;
        let value = staged.get(&name).ok_or_else(|| ParamError::UnknownParam(name.clone()))?;
        *self = staged;
        Ok(value)
    }

    pub fn set_value(&mut self, name: &str, value: Decimal, unit: &str, description: &str) -> Result<Decimal, ParamError> {
        self.set(ParameterDef {
            name: name.to_string(),
            expression: value.to_string(),
            unit: unit.to_string(),
            description: description.to_string(),
            min_value: None,
            max_value: None,
        })
    }

    pub fn get(&self, name: &str) -> Option<Decimal> {
        self.evaluated.get(name).copied()
    }

    /// Evaluates every parameter in dependency order, checking for cycles and bounds.
    pub fn evaluate_all(&mut self) -> Result<&BTreeMap<String, Decimal>, ParamError> {
        let mut resolved = BTreeMap::new();
        let mut visiting = HashSet::new();
        let names: Vec<String> = self.defs.keys().cloned().collect();
        for name in names {
            self.eval_recursive(&name, &mut resolved, &mut visiting)?;
        }
        self.evaluated = resolved;
        Ok(&self.evaluated)
    }

    fn eval_recursive(
        &self,
        name: &str,
        resolved: &mut BTreeMap<String, Decimal>,
        visiting: &mut HashSet<String>,
    ) -> Result<Decimal, ParamError> {
        if let Some(val) = resolved.get(name) {
            return Ok(*val);
        }
        if !visiting.insert(name.to_string()) {
            return Err(ParamError::CycleDetected(name.to_string()));
        }
        let def = self
            .defs
            .get(name)
            .ok_or_else(|| ParamError::UnknownParam(name.to_string()))?;
        let tokens = tokenize(&def.expression)?;
        // First resolve any referenced identifiers
        for tok in &tokens {
            if let Token::Ident(ident) = tok {
                if !resolved.contains_key(ident) {
                    self.eval_recursive(ident, resolved, visiting)?;
                }
            }
        }
        let mut parser = ExprParser {
            tokens: &tokens,
            pos: 0,
            env: resolved,
            raw: &def.expression,
        };
        let mut val = parser.parse_expr()?;
        if parser.pos != tokens.len() {
            return Err(ParamError::ParseError(format!(
                "unexpected trailing token in '{}'",
                def.expression
            )));
        }
        if let Some(min_v) = def.min_value {
            if val < min_v {
                val = min_v;
            }
        }
        if let Some(max_v) = def.max_value {
            if val > max_v {
                val = max_v;
            }
        }
        visiting.remove(name);
        resolved.insert(name.to_string(), val.normalize());
        Ok(val.normalize())
    }

    /// Evaluate an ad-hoc exact expression against the current parameter table.
    pub fn eval_expr(&self, expr: &str) -> Result<Decimal, ParamError> {
        let tokens = tokenize(expr)?;
        let mut parser = ExprParser {
            tokens: &tokens,
            pos: 0,
            env: &self.evaluated,
            raw: expr,
        };
        let val = parser.parse_expr()?;
        if parser.pos != tokens.len() {
            return Err(ParamError::ParseError(format!(
                "unexpected trailing token in '{expr}'"
            )));
        }
        Ok(val.normalize())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Number(Decimal),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Result<Vec<Token>, ParamError> {
    if input.len() > 512 { return Err(ParamError::ParseError("expression too long (512 bytes max)".into())); }
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            d if d.is_ascii_digit() || d == '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let num = Decimal::from_str_exact(&s)
                    .map_err(|e| ParamError::ParseError(format!("invalid number '{s}': {e}")))?;
                tokens.push(Token::Number(num));
            }
            a if a.is_ascii_alphabetic() || a == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
                {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                tokens.push(Token::Ident(s));
            }
            other => {
                return Err(ParamError::ParseError(format!(
                    "unexpected character '{other}' in '{input}'"
                )));
            }
        }
    }
    Ok(tokens)
}

struct ExprParser<'a> {
    tokens: &'a [Token],
    pos: usize,
    env: &'a BTreeMap<String, Decimal>,
    raw: &'a str,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn parse_expr(&mut self) -> Result<Decimal, ParamError> {
        let mut left = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.pos += 1;
                    let right = self.parse_term()?;
                    left = left.checked_add(right).ok_or_else(|| ParamError::Overflow(self.raw.into()))?;
                }
                Token::Minus => {
                    self.pos += 1;
                    let right = self.parse_term()?;
                    left = left.checked_sub(right).ok_or_else(|| ParamError::Overflow(self.raw.into()))?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Decimal, ParamError> {
        let mut left = self.parse_unary()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    let right = self.parse_unary()?;
                    left = left.checked_mul(right).ok_or_else(|| ParamError::Overflow(self.raw.into()))?;
                }
                Token::Slash => {
                    self.pos += 1;
                    let right = self.parse_unary()?;
                    if right.is_zero() {
                        return Err(ParamError::DivisionByZero(self.raw.to_string()));
                    }
                    left = left.checked_div(right).ok_or_else(|| ParamError::Overflow(self.raw.into()))?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Decimal, ParamError> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Decimal, ParamError> {
        match self.peek().cloned() {
            Some(Token::Number(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Token::Ident(name)) => {
                self.pos += 1;
                self.env
                    .get(&name)
                    .copied()
                    .ok_or(ParamError::UnknownParam(name))
            }
            Some(Token::LParen) => {
                self.pos += 1;
                let v = self.parse_expr()?;
                match self.peek() {
                    Some(Token::RParen) => {
                        self.pos += 1;
                        Ok(v)
                    }
                    _ => Err(ParamError::ParseError(format!(
                        "missing ')' in '{}'",
                        self.raw
                    ))),
                }
            }
            _ => Err(ParamError::ParseError(format!(
                "expected value in '{}'",
                self.raw
            ))),
        }
    }
}
