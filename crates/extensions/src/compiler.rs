use crate::Manifest;
use anyhow::{Context, Result, bail, ensure};
use cadence_core::Param;
use std::collections::BTreeMap;

pub(crate) const INPUTS: &[&str] = &[
    "length",
    "count",
    "selected",
    "clip_start",
    "tempo",
    "audio",
    "seed",
];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Function {
    Time,
    Beats,
    Velocity,
    Pitch,
    Random,
    Read,
    Base,
    Abs,
    Min,
    Max,
    Clamp,
    Round,
    Floor,
    Ceil,
    Sin,
    Cos,
    Sqrt,
    Pow,
    Pick,
    Lerp,
}

fn function(name: &str) -> Option<(Function, usize)> {
    use Function::*;
    Some(match name {
        "time" => (Time, 1),
        "beats" => (Beats, 1),
        "pitch" => (Pitch, 1),
        "velocity" => (Velocity, 1),
        "random" => (Random, 0),
        "read" => (Read, 2),
        "base" => (Base, 1),
        "abs" => (Abs, 1),
        "min" => (Min, 2),
        "max" => (Max, 2),
        "clamp" => (Clamp, 3),
        "round" => (Round, 1),
        "floor" => (Floor, 1),
        "ceil" => (Ceil, 1),
        "sin" => (Sin, 1),
        "cos" => (Cos, 1),
        "sqrt" => (Sqrt, 1),
        "pow" => (Pow, 2),
        "pick" => (Pick, 2),
        "lerp" => (Lerp, 3),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    Push(f64),
    Load(usize),
    Store(usize),
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Neg,
    Not,
    Call(Function, usize),
    Emit,
    Set,
    Drop,
    Point,
    Mix,
    Jump(usize),
    IfFalse(usize),
    Short(bool, usize),
    Loop(usize, usize),
    Next(usize, usize),
}

fn infix(token: &str) -> Option<(u8, Op)> {
    use Op::*;
    Some(match token {
        "||" => (1, Short(true, 0)),
        "&&" => (2, Short(false, 0)),
        "==" => (3, Eq),
        "!=" => (3, Ne),
        "<" => (4, Lt),
        "<=" => (4, Le),
        ">" => (4, Gt),
        ">=" => (4, Ge),
        "+" => (5, Add),
        "-" => (5, Sub),
        "*" => (6, Mul),
        "/" => (6, Div),
        "%" => (6, Rem),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    line: usize,
    column: usize,
}

fn identifier(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && word.len() <= 48
}

fn lex(source: &str, header: usize) -> Result<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    for (i, line) in source.lines().enumerate().skip(header) {
        let mut rest = line;
        while !rest.is_empty() {
            rest = rest.trim_start();
            if rest.is_empty() || rest.starts_with("//") {
                break;
            }
            let line_number = i + 1;
            let column = line.len() - rest.len() + 1;
            let bytes = rest.as_bytes();
            let len = match bytes[0] {
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => bytes
                    .iter()
                    .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                    .count(),
                b'0'..=b'9' | b'.' => bytes
                    .iter()
                    .take_while(|b| b.is_ascii_digit() || **b == b'.')
                    .count(),
                _ if matches!(rest.get(..2), Some("==" | "!=" | "<=" | ">=" | "&&" | "||")) => 2,
                b'(' | b')' | b'{' | b'}' | b',' | b';' | b'=' | b'!' | b'+' | b'-' | b'*'
                | b'/' | b'%' | b'<' | b'>' => 1,
                _ => bail!("Line {line_number}:{column}: unexpected character"),
            };
            ensure!(len <= 48, "Line {line_number}:{column}: token too long");
            tokens.push(Token {
                text: &rest[..len],
                line: line_number,
                column,
            });
            rest = &rest[len..];
        }
    }
    ensure!(!tokens.is_empty(), "Add a script body after the header");
    tokens.push(Token {
        text: "",
        line: source.lines().count() + 1,
        column: 1,
    });
    Ok(tokens)
}

pub(crate) struct Program {
    pub code: Vec<(Op, usize)>,
    pub slots: usize,
}

struct Compiler<'a> {
    tokens: &'a [Token<'a>],
    at: usize,
    names: BTreeMap<&'a str, (usize, bool)>,
    locals: Vec<&'a str>,
    program: Program,
}

pub(super) fn compile<'a>(source: &'a str, header: usize, meta: &'a Manifest) -> Result<Program> {
    let tokens = lex(source, header)?;
    let mut c = Compiler {
        tokens: &tokens,
        at: 0,
        names: BTreeMap::new(),
        locals: Vec::new(),
        program: Program {
            code: vec![],
            slots: 0,
        },
    };
    for &name in INPUTS {
        c.bind(name, false)?;
    }
    for knob in &meta.controls {
        c.bind(&knob.key, false).context("Control key")?;
    }
    while !c.peek().is_empty() {
        c.statement(0).with_context(|| {
            let token = tokens[c.at];
            format!("Line {}:{}", token.line, token.column)
        })?;
    }
    Ok(c.program)
}

fn constant(name: &str) -> Option<f64> {
    match name {
        "pi" => Some(std::f64::consts::PI),
        "tick" => Some(cadence_core::MIN_BEAT),
        _ => Param::ALL
            .iter()
            .position(|p| p.name().eq_ignore_ascii_case(name))
            .map(|n| n as f64),
    }
}

impl<'a> Compiler<'a> {
    fn peek(&self) -> &'a str {
        self.tokens[self.at].text
    }

    fn take(&mut self) -> Result<&'a str> {
        let word = self.peek();
        ensure!(!word.is_empty(), "Unexpected end of script");
        self.at += 1;
        Ok(word)
    }

    fn accept(&mut self, token: &str) -> bool {
        if self.peek() != token {
            return false;
        }
        self.at += 1;
        true
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        ensure!(self.accept(token), "Expected '{token}'");
        Ok(())
    }

    fn bind(&mut self, name: &'a str, writable: bool) -> Result<usize> {
        ensure!(
            identifier(name)
                && constant(name).is_none()
                && function(name).is_none()
                && !matches!(
                    name,
                    "let" | "for" | "in" | "if" | "else" | "add" | "set" | "drop" | "point" | "mix"
                )
                && !self.names.contains_key(name),
            "Invalid, reserved or duplicate name '{name}'"
        );
        let slot = self.program.slots;
        self.program.slots += 1;
        self.names.insert(name, (slot, writable));
        self.locals.push(name);
        Ok(slot)
    }

    fn emit(&mut self, op: Op, line: usize) -> usize {
        let pos = self.program.code.len();
        self.program.code.push((op, line));
        pos
    }

    fn block(&mut self, depth: usize) -> Result<()> {
        ensure!(depth < 24, "Nested more than 24 blocks");
        self.expect("{")?;
        let start = self.locals.len();
        while !self.accept("}") {
            self.statement(depth + 1)?;
        }
        for name in self.locals.drain(start..) {
            self.names.remove(name);
        }
        Ok(())
    }

    fn statement(&mut self, depth: usize) -> Result<()> {
        use Op::*;
        let line = self.tokens[self.at].line;
        match self.take()? {
            "if" => {
                self.expression(1, 0)?;
                let test = self.emit(IfFalse(0), line);
                self.block(depth)?;
                let end = self.emit(Jump(0), line);
                self.program.code[test].0 = IfFalse(end + 1);
                if self.accept("else") {
                    self.block(depth)?;
                }
                self.program.code[end].0 = Jump(self.program.code.len());
                return Ok(());
            }
            "for" => {
                let name = self.take()?;
                self.expect("in")?;
                self.expression(1, 0)?;
                let slot = self.bind(name, false)?;
                let test = self.emit(Loop(slot, 0), line);
                self.block(depth)?;
                self.names.remove(name);
                self.locals.pop();
                let end = self.emit(Next(slot, test + 1), line);
                self.program.code[test].0 = Loop(slot, end + 1);
                return Ok(());
            }
            "let" => {
                let name = self.take()?;
                self.expect("=")?;
                self.expression(1, 0)?;
                let slot = self.bind(name, true)?;
                self.emit(Store(slot), line);
            }
            name if self.peek() == "=" => {
                let &(slot, writable) = self
                    .names
                    .get(name)
                    .with_context(|| format!("Use 'let {name} = ...' before reassignment"))?;
                ensure!(writable, "Cannot assign to '{name}'");
                self.take()?;
                self.expression(1, 0)?;
                self.emit(Store(slot), line);
            }
            name => {
                let (op, n) = match name {
                    "add" => (Emit, 4),
                    "set" => (Set, 5),
                    "drop" => (Drop, 1),
                    "point" => (Point, 3),
                    "mix" => (Mix, 2),
                    _ => bail!("Unknown statement '{name}'"),
                };
                ensure!(self.args(0)? == n, "{name} expects {n} arguments");
                self.emit(op, line);
            }
        }
        self.expect(";")
    }

    fn args(&mut self, depth: usize) -> Result<usize> {
        self.expect("(")?;
        if self.accept(")") {
            return Ok(0);
        }
        let mut n = 0;
        loop {
            self.expression(1, depth + 1)?;
            n += 1;
            if self.accept(")") {
                return Ok(n);
            }
            self.expect(",")?;
        }
    }

    fn expression(&mut self, min: u8, depth: usize) -> Result<()> {
        use Op::*;
        ensure!(
            depth < 32,
            "Expression nesting exceeds 32; split into let statements"
        );
        let line = self.tokens[self.at].line;
        match self.take()? {
            "(" => {
                self.expression(1, depth + 1)?;
                self.expect(")")?;
            }
            sign @ ("+" | "-" | "!") => {
                self.expression(7, depth + 1)?;
                if sign != "+" {
                    self.emit(if sign == "-" { Neg } else { Not }, line);
                }
            }
            word if self.peek() == "(" => {
                let (fun, n) =
                    function(word).with_context(|| format!("Unknown function '{word}'"))?;
                let argc = self.args(depth)?;
                if matches!(fun, Function::Pick) {
                    ensure!(argc >= n, "pick expects an index and at least one value");
                } else {
                    ensure!(argc == n, "{word} expects {n} arguments");
                }
                self.emit(Call(fun, argc), line);
            }
            word if identifier(word) => {
                if let Some(&(slot, _)) = self.names.get(word) {
                    self.emit(Load(slot), line);
                } else {
                    self.emit(
                        Push(constant(word).with_context(|| format!("Unknown variable '{word}'"))?),
                        line,
                    );
                }
            }
            word => {
                let value = word
                    .parse::<f64>()
                    .with_context(|| format!("Expected a number or name, got '{word}'"))?;
                ensure!(value.is_finite(), "Non-finite number");
                self.emit(Push(value), line);
            }
        }
        while let Some((prec, op)) = infix(self.peek()) {
            if prec < min {
                break;
            }
            let line = self.tokens[self.at].line;
            self.take()?;
            if let Short(on, _) = op {
                let i = self.emit(op, line);
                self.expression(prec + 1, depth + 1)?;
                self.emit(Not, line);
                self.emit(Not, line);
                self.program.code[i].0 = Short(on, self.program.code.len());
            } else {
                self.expression(prec + 1, depth + 1)?;
                self.emit(op, line);
            }
        }
        Ok(())
    }
}
