//! Lexer for R.

use crate::ast::{Pos, StrPart};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(Vec<StrPart>),
    Ident(String),
    Kw(&'static str),

    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semi,
    Dot,
    DotDot,
    DotDotEq,
    Pipe,
    PipeGt,
    FatArrow,
    Arrow,
    Question,
    QuestionQuestion,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    Eq,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,
    Bang,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,

    Newline,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct LexError {
    pub msg: String,
    pub pos: Pos,
}

pub const KEYWORDS: &[&str] = &[
    "let",
    "mut",
    "fn",
    "pub",
    "cap",
    "use",
    "as",
    "granting",
    "if",
    "else",
    "match",
    "while",
    "for",
    "in",
    "return",
    "break",
    "continue",
    "true",
    "false",
    "nil",
    "struct",
    "enum",
    "type",
    "and",
    "or",
    "not",
];

fn keyword(s: &str) -> Option<&'static str> {
    KEYWORDS.iter().find(|k| **k == s).copied()
}

struct Cursor<'a> {
    src: &'a [u8],
    i: usize,
    line: u32,
    col: u32,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.i).copied()
    }
    fn peek2(&self) -> Option<u8> {
        self.src.get(self.i + 1).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        if c == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }
    fn pos(&self) -> Pos {
        Pos {
            line: self.line,
            col: self.col,
        }
    }
}

pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let mut c = Cursor {
        src: src.as_bytes(),
        i: 0,
        line: 1,
        col: 1,
    };
    let mut out: Vec<Token> = Vec::new();
    loop {
        let start = c.pos();
        let ch = match c.peek() {
            None => break,
            Some(ch) => ch,
        };
        match ch {
            b' ' | b'\t' | b'\r' => {
                c.bump();
            }
            b'\n' => {
                c.bump();
                out.push(Token {
                    tok: Tok::Newline,
                    pos: start,
                });
            }
            b'/' if c.peek2() == Some(b'/') => {
                while let Some(x) = c.peek() {
                    if x == b'\n' {
                        break;
                    }
                    c.bump();
                }
            }
            b'/' if c.peek2() == Some(b'*') => {
                c.bump();
                c.bump();
                let mut depth = 1;
                while depth > 0 {
                    match c.bump() {
                        None => {
                            return Err(LexError {
                                msg: "unterminated block comment".into(),
                                pos: start,
                            })
                        }
                        Some(b'/') if c.peek() == Some(b'*') => {
                            c.bump();
                            depth += 1;
                        }
                        Some(b'*') if c.peek() == Some(b'/') => {
                            c.bump();
                            depth -= 1;
                        }
                        _ => {}
                    }
                }
            }
            b'"' => {
                let parts = lex_string(&mut c, start)?;
                out.push(Token {
                    tok: Tok::Str(parts),
                    pos: start,
                });
            }
            b'0'..=b'9' => {
                let tok = lex_number(&mut c, start)?;
                out.push(Token { tok, pos: start });
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let begin = c.i;
                while let Some(x) = c.peek() {
                    if x.is_ascii_alphanumeric() || x == b'_' {
                        c.bump();
                    } else {
                        break;
                    }
                }
                let word = std::str::from_utf8(&c.src[begin..c.i]).unwrap_or("").to_string();
                let tok = match keyword(&word) {
                    Some(k) => Tok::Kw(k),
                    None => Tok::Ident(word),
                };
                out.push(Token { tok, pos: start });
            }
            _ => {
                let tok = lex_punct(&mut c, start)?;
                out.push(Token { tok, pos: start });
            }
        }
    }
    out.push(Token {
        tok: Tok::Eof,
        pos: c.pos(),
    });
    Ok(out)
}

fn lex_punct(c: &mut Cursor, pos: Pos) -> Result<Tok, LexError> {
    let ch = c.bump().unwrap();
    let two = |c: &mut Cursor, b: u8| -> bool {
        if c.peek() == Some(b) {
            c.bump();
            true
        } else {
            false
        }
    };
    let tok = match ch {
        b'(' => Tok::LParen,
        b')' => Tok::RParen,
        b'[' => Tok::LBracket,
        b']' => Tok::RBracket,
        b'{' => Tok::LBrace,
        b'}' => Tok::RBrace,
        b',' => Tok::Comma,
        b':' => Tok::Colon,
        b';' => Tok::Semi,
        b'.' => {
            if two(c, b'.') {
                if two(c, b'=') {
                    Tok::DotDotEq
                } else {
                    Tok::DotDot
                }
            } else {
                Tok::Dot
            }
        }
        b'|' => {
            if two(c, b'>') {
                Tok::PipeGt
            } else if two(c, b'|') {
                Tok::OrOr
            } else {
                Tok::Pipe
            }
        }
        b'&' => {
            if two(c, b'&') {
                Tok::AndAnd
            } else {
                return Err(LexError {
                    msg: "unexpected character `&` (did you mean `&&`?)".into(),
                    pos,
                });
            }
        }
        b'=' => {
            if two(c, b'>') {
                Tok::FatArrow
            } else if two(c, b'=') {
                Tok::EqEq
            } else {
                Tok::Eq
            }
        }
        b'!' => {
            if two(c, b'=') {
                Tok::BangEq
            } else {
                Tok::Bang
            }
        }
        b'<' => {
            if two(c, b'=') {
                Tok::LtEq
            } else {
                Tok::Lt
            }
        }
        b'>' => {
            if two(c, b'=') {
                Tok::GtEq
            } else {
                Tok::Gt
            }
        }
        b'+' => {
            if two(c, b'=') {
                Tok::PlusEq
            } else {
                Tok::Plus
            }
        }
        b'-' => {
            if two(c, b'>') {
                Tok::Arrow
            } else if two(c, b'=') {
                Tok::MinusEq
            } else {
                Tok::Minus
            }
        }
        b'*' => {
            if two(c, b'*') {
                Tok::StarStar
            } else if two(c, b'=') {
                Tok::StarEq
            } else {
                Tok::Star
            }
        }
        b'/' => {
            if two(c, b'=') {
                Tok::SlashEq
            } else {
                Tok::Slash
            }
        }
        b'%' => {
            if two(c, b'=') {
                Tok::PercentEq
            } else {
                Tok::Percent
            }
        }
        b'?' => {
            if two(c, b'?') {
                Tok::QuestionQuestion
            } else {
                Tok::Question
            }
        }
        other => {
            return Err(LexError {
                msg: format!("unexpected character `{}`", other as char),
                pos,
            })
        }
    };
    Ok(tok)
}

fn lex_number(c: &mut Cursor, pos: Pos) -> Result<Tok, LexError> {
    let begin = c.i;
    if c.peek() == Some(b'0') {
        match c.peek2() {
            Some(b'x') | Some(b'X') => {
                c.bump();
                c.bump();
                let b = c.i;
                while let Some(x) = c.peek() {
                    if x.is_ascii_hexdigit() || x == b'_' {
                        c.bump();
                    } else {
                        break;
                    }
                }
                let s: String = std::str::from_utf8(&c.src[b..c.i])
                    .unwrap_or("")
                    .replace('_', "");
                let n = i64::from_str_radix(&s, 16).map_err(|_| LexError {
                    msg: format!("invalid hex literal `0x{s}`"),
                    pos,
                })?;
                return Ok(Tok::Int(n));
            }
            Some(b'b') | Some(b'B') => {
                c.bump();
                c.bump();
                let b = c.i;
                while let Some(x) = c.peek() {
                    if x == b'0' || x == b'1' || x == b'_' {
                        c.bump();
                    } else {
                        break;
                    }
                }
                let s: String = std::str::from_utf8(&c.src[b..c.i])
                    .unwrap_or("")
                    .replace('_', "");
                let n = i64::from_str_radix(&s, 2).map_err(|_| LexError {
                    msg: format!("invalid binary literal `0b{s}`"),
                    pos,
                })?;
                return Ok(Tok::Int(n));
            }
            Some(b'o') | Some(b'O') => {
                c.bump();
                c.bump();
                let b = c.i;
                while let Some(x) = c.peek() {
                    if (b'0'..=b'7').contains(&x) || x == b'_' {
                        c.bump();
                    } else {
                        break;
                    }
                }
                let s: String = std::str::from_utf8(&c.src[b..c.i])
                    .unwrap_or("")
                    .replace('_', "");
                let n = i64::from_str_radix(&s, 8).map_err(|_| LexError {
                    msg: format!("invalid octal literal `0o{s}`"),
                    pos,
                })?;
                return Ok(Tok::Int(n));
            }
            _ => {}
        }
    }
    let mut is_float = false;
    while let Some(x) = c.peek() {
        if x.is_ascii_digit() || x == b'_' {
            c.bump();
        } else {
            break;
        }
    }
    if c.peek() == Some(b'.') && c.peek2().map(|x| x.is_ascii_digit()).unwrap_or(false) {
        is_float = true;
        c.bump();
        while let Some(x) = c.peek() {
            if x.is_ascii_digit() || x == b'_' {
                c.bump();
            } else {
                break;
            }
        }
    }
    if matches!(c.peek(), Some(b'e') | Some(b'E')) {
        let save = (c.i, c.line, c.col);
        c.bump();
        if matches!(c.peek(), Some(b'+') | Some(b'-')) {
            c.bump();
        }
        let digits = c.peek().map(|x| x.is_ascii_digit()).unwrap_or(false);
        if digits {
            is_float = true;
            while let Some(x) = c.peek() {
                if x.is_ascii_digit() || x == b'_' {
                    c.bump();
                } else {
                    break;
                }
            }
        } else {
            c.i = save.0;
            c.line = save.1;
            c.col = save.2;
        }
    }
    let raw = std::str::from_utf8(&c.src[begin..c.i]).unwrap_or("");
    let clean: String = raw.chars().filter(|ch| *ch != '_').collect();
    if is_float {
        let f: f64 = clean.parse().map_err(|_| LexError {
            msg: format!("invalid float literal `{raw}`"),
            pos,
        })?;
        Ok(Tok::Float(f))
    } else {
        let n: i64 = clean.parse().map_err(|_| LexError {
            msg: format!("invalid integer literal `{raw}`"),
            pos,
        })?;
        Ok(Tok::Int(n))
    }
}

fn lex_string(c: &mut Cursor, pos: Pos) -> Result<Vec<StrPart>, LexError> {
    // opening quote
    c.bump();
    let mut parts: Vec<StrPart> = Vec::new();
    let mut text = String::new();
    loop {
        let ch = match c.bump() {
            None => {
                return Err(LexError {
                    msg: "unterminated string literal".into(),
                    pos,
                })
            }
            Some(ch) => ch,
        };
        match ch {
            b'"' => break,
            b'\\' => {
                let esc = c.bump().ok_or_else(|| LexError {
                    msg: "unterminated escape".into(),
                    pos,
                })?;
                match esc {
                    b'n' => text.push('\n'),
                    b't' => text.push('\t'),
                    b'r' => text.push('\r'),
                    b'0' => text.push('\0'),
                    b'\\' => text.push('\\'),
                    b'"' => text.push('"'),
                    b'{' => text.push('{'),
                    b'}' => text.push('}'),
                    other => {
                        text.push('\\');
                        text.push(other as char);
                    }
                }
            }
            b'{' => {
                if c.peek() == Some(b'{') {
                    c.bump();
                    text.push('{');
                    continue;
                }
                if !text.is_empty() {
                    parts.push(StrPart::Text(std::mem::take(&mut text)));
                }
                let expr_src = scan_interpolation(c, pos)?;
                parts.push(StrPart::Expr(expr_src));
            }
            b'}' => {
                if c.peek() == Some(b'}') {
                    c.bump();
                }
                text.push('}');
            }
            other => {
                // Decode UTF-8 properly: push bytes back into a buffer.
                if other < 0x80 {
                    text.push(other as char);
                } else {
                    let start_i = c.i - 1;
                    // Determine sequence length from leading byte.
                    let len = if other >> 5 == 0b110 {
                        2
                    } else if other >> 4 == 0b1110 {
                        3
                    } else if other >> 3 == 0b11110 {
                        4
                    } else {
                        1
                    };
                    for _ in 1..len {
                        c.bump();
                    }
                    let slice = &c.src[start_i..c.i];
                    text.push_str(&String::from_utf8_lossy(slice));
                }
            }
        }
    }
    if !text.is_empty() {
        parts.push(StrPart::Text(text));
    }
    Ok(parts)
}

/// Scan a `{expr}` interpolation until its matching `}`.
fn scan_interpolation(c: &mut Cursor, pos: Pos) -> Result<String, LexError> {
    let mut depth = 1usize;
    let start = c.i;
    let mut in_str = false;
    loop {
        let ch = match c.bump() {
            None => {
                return Err(LexError {
                    msg: "unterminated `{` in string interpolation".into(),
                    pos,
                })
            }
            Some(ch) => ch,
        };
        if in_str {
            if ch == b'\\' {
                c.bump();
            } else if ch == b'"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
    }
    let end = c.i - 1;
    let s = String::from_utf8_lossy(&c.src[start..end]).to_string();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lex_basic() {
        let toks = lex("let x = 1 + 2.5 // hi\n").unwrap();
        assert!(matches!(toks[0].tok, Tok::Kw("let")));
        assert!(matches!(toks[1].tok, Tok::Ident(_)));
        assert!(matches!(toks[3].tok, Tok::Int(1)));
        assert!(matches!(toks[5].tok, Tok::Float(f) if (f - 2.5).abs() < 1e-9));
        assert!(matches!(toks[6].tok, Tok::Newline));
    }

    #[test]
    fn lex_string_interp() {
        let toks = lex(r#""hi {name}, {a + 1}""#).unwrap();
        match &toks[0].tok {
            Tok::Str(parts) => {
                assert_eq!(parts.len(), 4);
                assert!(matches!(&parts[0], StrPart::Text(t) if t == "hi "));
                assert!(matches!(&parts[1], StrPart::Expr(e) if e == "name"));
                assert!(matches!(&parts[2], StrPart::Text(t) if t == ", "));
                assert!(matches!(&parts[3], StrPart::Expr(e) if e == "a + 1"));
            }
            _ => panic!("expected string"),
        }
    }

    #[test]
    fn lex_range() {
        let toks = lex("0..10").unwrap();
        assert!(matches!(toks[0].tok, Tok::Int(0)));
        assert!(matches!(toks[1].tok, Tok::DotDot));
        assert!(matches!(toks[2].tok, Tok::Int(10)));
    }
}
