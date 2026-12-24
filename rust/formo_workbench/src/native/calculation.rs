// SPDX-License-Identifier: GPL-3.0-or-later
//! Arithmetic in the measurements box. No names, calls or implicit multiplication.
use super::commands::literal;

pub(crate) type Issue = (&'static str, &'static str);
const NUMBER: Issue = ("Enter a number or measurement.", "请输入数值或尺寸。");
const LIMIT: Issue = ("The calculation is too large.", "算式过长或结果过大。");

#[derive(Clone, Copy)]
pub(crate) struct Value {
    pub number: f64,
    pub measured: bool,
}

impl Value {
    fn in_units(self, bare: f64) -> f64 {
        if self.measured {
            self.number
        } else {
            self.number * bare
        }
    }
}

struct Parser<'a> {
    rest: &'a str,
    kind: &'a str,
    bare: f64,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    // A slash before a denominator with its own unit belongs to a
    // marked fraction (3/4"). A slash after a unit is division (3m/4).
    fn operand(&mut self) -> Result<Value, Issue> {
        let end = self
            .rest
            .find(['+', '-', '*', '/', '(', ')'])
            .unwrap_or(self.rest.len());
        let (head, tail) = self.rest.split_at(end);
        let mut token = head.trim_end();
        if let Some(right) = tail.strip_prefix('/')
            && !head.is_empty()
            && !head.ends_with(char::is_whitespace)
            && head
                .split_whitespace()
                .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
        {
            let denom = right.trim_start_matches(|c: char| c.is_ascii_digit());
            if denom.len() < right.len()
                && denom
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '\'' | '"' | '°'))
            {
                let n = right
                    .find(['+', '-', '*', '/', '(', ')'])
                    .unwrap_or(right.len());
                token = self.rest[..end + 1 + n].trim_end();
            }
        }
        if token.is_empty() || token.strip_suffix("deg").unwrap_or(token).contains('e') {
            return Err(NUMBER);
        }
        self.rest = &self.rest[token.len()..];
        if token.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            let number = token.parse::<f64>().map_err(|_| NUMBER)?;
            if number > 1e9 {
                return Err(LIMIT);
            }
            Ok(Value {
                number,
                measured: false,
            })
        } else {
            let number = literal(self.kind, token, self.bare).ok_or(NUMBER)?;
            Ok(Value {
                number,
                measured: true,
            })
        }
    }

    fn expression(&mut self, min_order: u8, depth: u8) -> Result<Value, Issue> {
        if depth > 32 {
            return Err(LIMIT);
        }
        let mut negative = false;
        while let Some(sign @ ('+' | '-')) = self.peek() {
            negative ^= sign == '-';
            self.rest = &self.rest[1..];
        }
        let mut a = if self.peek() == Some('(') {
            self.rest = &self.rest[1..];
            let v = self.expression(0, depth + 1)?;
            if self.peek() != Some(')') {
                return Err(("Close the parenthesis.", "请补上右括号。"));
            }
            self.rest = &self.rest[1..];
            v
        } else {
            self.operand()?
        };
        if negative {
            a.number = -a.number;
        }
        while let Some(op) = self.peek() {
            let order = match op {
                '+' | '-' => 1,
                '*' | '/' => 2,
                _ => break,
            };
            if order < min_order {
                break;
            }
            self.rest = &self.rest[1..];
            let b = self.expression(order + 1, depth + 1)?;
            match op {
                '*' if a.measured && b.measured => {
                    return Err((
                        "Multiply a measurement by a number.",
                        "两个尺寸不能相乘，请把其中一项改为纯数值。",
                    ));
                }
                '*' => {
                    a.number *= b.number;
                    a.measured |= b.measured;
                }
                '/' if b.number == 0. => return Err(("Cannot divide by zero.", "除数不能为零。")),
                '/' if b.measured && !a.measured => {
                    return Err((
                        "A number cannot be divided by a measurement.",
                        "纯数值不能除以带单位的尺寸。",
                    ));
                }
                '/' => {
                    a.number /= b.number;
                    a.measured &= !b.measured;
                }
                _ => {
                    let sign = if op == '+' { 1. } else { -1. };
                    if a.measured != b.measured {
                        a.number = a.in_units(self.bare) + sign * b.in_units(self.bare);
                        a.measured = true;
                    } else {
                        a.number += sign * b.number;
                    }
                }
            }
            if !a.number.is_finite() {
                return Err(LIMIT);
            }
        }
        Ok(a)
    }
}

/// Keep dimension information for scale grips, where a plain number is a factor.
pub(crate) fn parse(kind: &str, text: &str, bare: f64, comma: bool) -> Result<Value, Issue> {
    parse_field(kind, text, bare, comma, false)
}

pub(crate) fn scale(text: &str, bare: f64, comma: bool) -> Result<Value, Issue> {
    parse_field("length", text, bare, comma, true)
}

fn parse_field(
    kind: &str,
    text: &str,
    bare: f64,
    comma: bool,
    scale: bool,
) -> Result<Value, Issue> {
    if text.len() > 150 {
        return Err(LIMIT);
    }
    let mut field = text
        .trim()
        .to_ascii_lowercase()
        .replace(['′', '’', '‘'], "'")
        .replace(['″', '“', '”'], "\"");
    if comma || field.starts_with('=') {
        field = field.replace(',', ".");
    }
    let Some(rest) = field.strip_prefix('=') else {
        let measured = field
            .ends_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '\'' | '"' | '°'))
            || field.contains(['\'', '"'])
            || field.contains("ft")
            || field.contains('m');
        // Unmarked scale entries retain their dimensionless factor semantics.
        let factor = if scale && !measured { 1. } else { bare };
        let number = literal(kind, &field, factor)
            .filter(|n| n.is_finite())
            .ok_or(NUMBER)?;
        return Ok(Value { number, measured });
    };
    let mut parser = Parser { rest, kind, bare };
    let value = parser.expression(0, 0)?;
    if parser.peek().is_some() {
        return Err(("Check operators and parentheses.", "请检查运算符和括号。"));
    }
    let number = if scale {
        value.number
    } else {
        value.in_units(bare)
    };
    if !number.is_finite() || number.abs() > 1e9 {
        return Err(LIMIT);
    }
    Ok(Value { number, ..value })
}
