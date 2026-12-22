//! Recursive-descent parser for R.

use crate::ast::*;
use crate::lexer::{lex, Tok, Token};

#[derive(Debug, Clone)]
pub struct ParseError {
    pub msg: String,
    pub pos: Pos,
}

impl ParseError {
    pub fn new(msg: impl Into<String>, pos: Pos) -> Self {
        ParseError {
            msg: msg.into(),
            pos,
        }
    }
    pub fn render(&self, file: &str) -> String {
        format!("error: {}\n  --> {}:{}:{}", self.msg, file, self.pos.line, self.pos.col)
    }
}

pub type PResult<T> = Result<T, ParseError>;

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    /// True while parsing a `match` arm pattern: a bare uppercase identifier
    /// (`Red`) is an enum variant there, whereas in `let`/`for` it is a binding.
    in_match_pat: bool,
}

impl Parser {
    pub fn new(src: &str) -> PResult<Self> {
        let raw = lex(src).map_err(|e| ParseError::new(e.msg, e.pos))?;
        // Line continuation: a newline directly before `|>`, `.`, `??`, `&&`
        // or `||` does not end the statement, so method/pipe chains can be
        // written one step per line.
        let n = raw.len();
        let mut toks: Vec<Token> = Vec::with_capacity(n);
        for i in 0..n {
            if matches!(raw[i].tok, Tok::Newline) {
                let mut j = i + 1;
                while j < n && matches!(raw[j].tok, Tok::Newline) {
                    j += 1;
                }
                if j < n
                    && matches!(
                        raw[j].tok,
                        Tok::PipeGt | Tok::Dot | Tok::QuestionQuestion | Tok::AndAnd | Tok::OrOr
                    )
                {
                    continue;
                }
            }
            toks.push(raw[i].clone());
        }
        Ok(Parser { toks, pos: 0, in_match_pat: false })
    }

    pub fn parse_program(&mut self) -> PResult<Vec<Stmt>> {
        self.parse_stmt_list(Tok::Eof)
    }

    /// Parse a single interpolated expression `{ ... }` from a string literal.
    fn parse_interp(src: &str, pos: Pos) -> PResult<Expr> {
        let mut p = Parser::new(src).map_err(|e| ParseError::new(e.msg, pos))?;
        p.skip_newlines();
        let e = p.parse_expr().map_err(|e| ParseError::new(e.msg, pos))?;
        p.skip_newlines();
        if !p.is(&Tok::Eof) {
            return Err(ParseError::new(
                format!("unexpected trailing input in string interpolation: `{src}`"),
                pos,
            ));
        }
        Ok(e)
    }

    // ---------------- token helpers ----------------

    fn peek(&self) -> &Tok {
        &self.toks[self.pos.min(self.toks.len() - 1)].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }
    fn pos(&self) -> Pos {
        self.toks[self.pos.min(self.toks.len() - 1)].pos
    }
    fn advance(&mut self) -> Token {
        let t = self.toks[self.pos.min(self.toks.len() - 1)].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is(&self, t: &Tok) -> bool {
        self.peek() == t
    }
    fn is_eof(&self) -> bool {
        matches!(self.peek(), Tok::Eof)
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.is(t) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, t: &Tok, what: &str) -> PResult<Token> {
        if self.is(t) {
            Ok(self.advance())
        } else {
            Err(ParseError::new(
                format!("expected {what}, found {}", describe(self.peek())),
                self.pos(),
            ))
        }
    }
    fn at_kw(&self, k: &str) -> bool {
        matches!(self.peek(), Tok::Kw(x) if *x == k)
    }
    fn eat_kw(&mut self, k: &str) -> bool {
        if self.at_kw(k) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn expect_kw(&mut self, k: &str) -> PResult<()> {
        if self.at_kw(k) {
            self.advance();
            Ok(())
        } else {
            Err(ParseError::new(
                format!("expected `{k}`, found {}", describe(self.peek())),
                self.pos(),
            ))
        }
    }
    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Tok::Newline) {
            self.advance();
        }
    }
    fn expect_ident(&mut self) -> PResult<(String, Pos)> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.advance();
                Ok((s, pos))
            }
            other => Err(ParseError::new(
                format!("expected identifier, found {}", describe(&other)),
                pos,
            )),
        }
    }
    fn expect_str_literal(&mut self) -> PResult<String> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::Str(parts) => {
                self.advance();
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrPart::Text(t) => s.push_str(&t),
                        StrPart::Expr(_) => {
                            return Err(ParseError::new(
                                "string interpolation is not allowed here",
                                pos,
                            ))
                        }
                    }
                }
                Ok(s)
            }
            other => Err(ParseError::new(
                format!("expected string literal, found {}", describe(&other)),
                pos,
            )),
        }
    }

    // ---------------- statements ----------------

    fn parse_stmt_list(&mut self, stop: Tok) -> PResult<Vec<Stmt>> {
        let mut out = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !(self.is(&stop)) {
            out.push(self.parse_stmt()?);
            if self.eat(&Tok::Semi) {
                self.skip_newlines();
            } else if matches!(self.peek(), Tok::Newline) {
                self.skip_newlines();
            } else if !self.is(&stop) && !self.is_eof() {
                return Err(ParseError::new(
                    format!(
                        "expected newline or `;` between statements, found {}",
                        describe(self.peek())
                    ),
                    self.pos(),
                ));
            }
        }
        Ok(out)
    }

    fn parse_block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect(&Tok::LBrace, "`{`")?;
        let stmts = self.parse_stmt_list(Tok::RBrace)?;
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> PResult<Stmt> {
        let pos = self.pos();

        // cap fs.read "path"
        if self.eat_kw("cap") {
            let (first, _) = self.expect_ident()?;
            let mut name = first;
            while self.eat(&Tok::Dot) {
                let (part, _) = self.expect_ident()?;
                name.push('.');
                name.push_str(&part);
            }
            let arg = if matches!(self.peek(), Tok::Str(_)) {
                Some(self.expect_str_literal()?)
            } else {
                None
            };
            return Ok(Stmt {
                kind: StmtKind::Cap { cap: name, arg },
                pos,
            });
        }

        // use "./mod.r" as mod granting (fs.read, env)
        if self.eat_kw("use") {
            let path = self.expect_str_literal()?;
            let mut alias = None;
            if self.eat_kw("as") {
                alias = Some(self.expect_ident()?.0);
            }
            let mut grant = Vec::new();
            if self.eat_kw("granting") {
                self.expect(&Tok::LParen, "`(` after `granting`")?;
                self.skip_newlines();
                while !self.is(&Tok::RParen) {
                    let (first, _) = self.expect_ident()?;
                    let mut name = first;
                    while self.eat(&Tok::Dot) {
                        let (part, _) = self.expect_ident()?;
                        name.push('.');
                        name.push_str(&part);
                    }
                    grant.push(name);
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RParen, "`)`")?;
            }
            return Ok(Stmt {
                kind: StmtKind::Use {
                    path,
                    alias,
                    grant,
                },
                pos,
            });
        }

        let public = self.eat_kw("pub");

        if self.at_kw("fn") && matches!(self.peek_at(1), Tok::Ident(_)) {
            let (kind, _) = self.parse_fn_decl(public, pos)?;
            return Ok(Stmt { kind, pos });
        }

        if self.at_kw("let") {
            self.advance();
            let mutable = self.eat_kw("mut");
            let pat = self.parse_pattern()?;
            let ty = if self.eat(&Tok::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            self.expect(&Tok::Eq, "`=` in let binding")?;
            self.skip_newlines();
            let init = self.parse_expr()?;
            return Ok(Stmt {
                kind: StmtKind::Let {
                    pat,
                    ty,
                    init,
                    mutable,
                    public,
                },
                pos,
            });
        }

        if self.eat_kw("struct") {
            let (name, _) = self.expect_ident()?;
            self.expect(&Tok::LBrace, "`{`")?;
            self.skip_newlines();
            let mut fields = Vec::new();
            while !self.is(&Tok::RBrace) {
                let (fname, fpos) = self.expect_ident()?;
                if !self.eat(&Tok::Colon) {
                    return Err(ParseError::new(
                        format!("expected `:` after field `{fname}`"),
                        self.pos(),
                    ));
                }
                let fty = self.parse_type()?;
                let _ = fpos;
                fields.push((fname, fty));
                self.skip_newlines();
                if !self.eat(&Tok::Comma) {
                    break;
                }
                self.skip_newlines();
            }
            self.skip_newlines();
            self.expect(&Tok::RBrace, "`}`")?;
            return Ok(Stmt {
                kind: StmtKind::Struct {
                    name,
                    fields,
                    public,
                },
                pos,
            });
        }

        if self.eat_kw("enum") {
            let (name, _) = self.expect_ident()?;
            self.expect(&Tok::LBrace, "`{`")?;
            self.skip_newlines();
            let mut variants = Vec::new();
            while !self.is(&Tok::RBrace) {
                let (vname, _) = self.expect_ident()?;
                let mut args = Vec::new();
                if self.eat(&Tok::LParen) {
                    self.skip_newlines();
                    while !self.is(&Tok::RParen) {
                        args.push(self.parse_type()?);
                        self.skip_newlines();
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                        self.skip_newlines();
                    }
                    self.expect(&Tok::RParen, "`)`")?;
                }
                variants.push((vname, args));
                self.skip_newlines();
                if !self.eat(&Tok::Comma) {
                    break;
                }
                self.skip_newlines();
            }
            self.skip_newlines();
            self.expect(&Tok::RBrace, "`}`")?;
            return Ok(Stmt {
                kind: StmtKind::Enum {
                    name,
                    variants,
                    public,
                },
                pos,
            });
        }

        if self.eat_kw("type") {
            let (name, _) = self.expect_ident()?;
            self.expect(&Tok::Eq, "`=` in type alias")?;
            let ty = self.parse_type()?;
            return Ok(Stmt {
                kind: StmtKind::TypeAlias { name, ty, public },
                pos,
            });
        }

        if public {
            return Err(ParseError::new(
                "`pub` must be followed by `fn`, `let`, `struct`, `enum` or `type`",
                pos,
            ));
        }

        if self.eat_kw("while") {
            let cond = self.parse_expr()?;
            let body = self.parse_block()?;
            return Ok(Stmt {
                kind: StmtKind::While { cond, body },
                pos,
            });
        }

        if self.eat_kw("for") {
            let pat = self.parse_pattern()?;
            self.expect_kw("in")?;
            let iter = self.parse_expr()?;
            let body = self.parse_block()?;
            return Ok(Stmt {
                kind: StmtKind::For { pat, iter, body },
                pos,
            });
        }

        if self.eat_kw("return") {
            let v = if matches!(self.peek(), Tok::Newline | Tok::Semi | Tok::RBrace | Tok::Eof) {
                None
            } else {
                Some(self.parse_expr()?)
            };
            return Ok(Stmt {
                kind: StmtKind::Return(v),
                pos,
            });
        }
        if self.eat_kw("break") {
            return Ok(Stmt {
                kind: StmtKind::Break,
                pos,
            });
        }
        if self.eat_kw("continue") {
            return Ok(Stmt {
                kind: StmtKind::Continue,
                pos,
            });
        }

        let e = self.parse_expr()?;
        Ok(Stmt {
            kind: StmtKind::Expr(e),
            pos,
        })
    }

    fn parse_fn_decl(&mut self, public: bool, pos: Pos) -> PResult<(StmtKind, Pos)> {
        self.expect_kw("fn")?;
        let (name, _) = self.expect_ident()?;
        let params = self.parse_params()?;
        let ret = if self.eat(&Tok::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        Ok((
            StmtKind::Fn {
                name,
                params,
                ret,
                body,
                public,
            },
            pos,
        ))
    }

    fn parse_params(&mut self) -> PResult<Vec<Param>> {
        self.expect(&Tok::LParen, "`(`")?;
        self.skip_newlines();
        let mut params = Vec::new();
        while !self.is(&Tok::RParen) {
            let (name, pos) = self.expect_ident()?;
            let ty = if self.eat(&Tok::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let default = if self.eat(&Tok::Eq) {
                self.skip_newlines();
                Some(self.parse_expr()?)
            } else {
                None
            };
            params.push(Param {
                name,
                ty,
                default,
                pos,
            });
            self.skip_newlines();
            if !self.eat(&Tok::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(&Tok::RParen, "`)`")?;
        Ok(params)
    }

    // ---------------- types ----------------

    fn parse_type(&mut self) -> PResult<Type> {
        let mut t = self.parse_type_atom()?;
        loop {
            if self.eat(&Tok::Question) {
                t = Type::Option(Box::new(t));
            } else if self.eat(&Tok::Bang) {
                t = Type::Result(Box::new(t), Box::new(Type::Str));
            } else {
                break;
            }
        }
        Ok(t)
    }

    fn parse_type_atom(&mut self) -> PResult<Type> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::LBracket => {
                self.advance();
                let inner = self.parse_type()?;
                self.expect(&Tok::RBracket, "`]`")?;
                Ok(Type::List(Box::new(inner)))
            }
            Tok::LBrace => {
                self.advance();
                let k = self.parse_type()?;
                if !self.eat(&Tok::Colon) {
                    return Err(ParseError::new("expected `:` in map type", self.pos()));
                }
                let v = self.parse_type()?;
                self.expect(&Tok::RBrace, "`}`")?;
                Ok(Type::Map(Box::new(k), Box::new(v)))
            }
            Tok::LParen => {
                self.advance();
                self.skip_newlines();
                let mut ts = Vec::new();
                while !self.is(&Tok::RParen) {
                    ts.push(self.parse_type()?);
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RParen, "`)`")?;
                if self.eat(&Tok::Arrow) {
                    let ret = self.parse_type()?;
                    return Ok(Type::Fn(ts, Box::new(ret)));
                }
                if ts.len() == 1 {
                    Ok(ts.pop().unwrap())
                } else {
                    Ok(Type::Tuple(ts))
                }
            }
            Tok::Kw("fn") => {
                self.advance();
                self.expect(&Tok::LParen, "`(`")?;
                self.skip_newlines();
                let mut ts = Vec::new();
                while !self.is(&Tok::RParen) {
                    ts.push(self.parse_type()?);
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RParen, "`)`")?;
                let ret = if self.eat(&Tok::Arrow) {
                    self.parse_type()?
                } else {
                    Type::Nil
                };
                Ok(Type::Fn(ts, Box::new(ret)))
            }
            Tok::Kw("nil") => {
                self.advance();
                Ok(Type::Nil)
            }
            Tok::Ident(name) => {
                self.advance();
                let t = match name.as_str() {
                    "int" => Type::Int,
                    "float" => Type::Float,
                    "bool" => Type::Bool,
                    "str" => Type::Str,
                    "any" => Type::Any,
                    "Secret" => {
                        self.expect(&Tok::Lt, "`<`")?;
                        let inner = self.parse_type()?;
                        self.expect(&Tok::Gt, "`>`")?;
                        Type::Secret(Box::new(inner))
                    }
                    "Option" => {
                        self.expect(&Tok::Lt, "`<`")?;
                        let inner = self.parse_type()?;
                        self.expect(&Tok::Gt, "`>`")?;
                        Type::Option(Box::new(inner))
                    }
                    "List" => {
                        self.expect(&Tok::Lt, "`<`")?;
                        let inner = self.parse_type()?;
                        self.expect(&Tok::Gt, "`>`")?;
                        Type::List(Box::new(inner))
                    }
                    "Result" => {
                        self.expect(&Tok::Lt, "`<`")?;
                        let ok = self.parse_type()?;
                        self.expect(&Tok::Comma, "`,`")?;
                        let err = self.parse_type()?;
                        self.expect(&Tok::Gt, "`>`")?;
                        Type::Result(Box::new(ok), Box::new(err))
                    }
                    other => Type::Named(other.to_string()),
                };
                Ok(t)
            }
            other => Err(ParseError::new(
                format!("expected type, found {}", describe(&other)),
                pos,
            )),
        }
    }

    // ---------------- patterns ----------------

    fn parse_pattern(&mut self) -> PResult<Pattern> {
        let first = self.parse_pattern_atom()?;
        if !self.is(&Tok::Pipe) {
            return Ok(first);
        }
        let mut alts = vec![first];
        while self.eat(&Tok::Pipe) {
            alts.push(self.parse_pattern_atom()?);
        }
        Ok(Pattern::Or(alts))
    }

    fn parse_pattern_atom(&mut self) -> PResult<Pattern> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::Kw("mut") => {
                self.advance();
                let (name, _) = self.expect_ident()?;
                Ok(Pattern::Bind(name, true))
            }
            Tok::Ident(name) => {
                self.advance();
                if name == "_" {
                    return Ok(Pattern::Wild);
                }
                let upper = name.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
                if !upper {
                    return Ok(Pattern::Bind(name, false));
                }
                if name == "None" && !matches!(self.peek(), Tok::LParen | Tok::Dot | Tok::LBrace) {
                    return Ok(Pattern::NonePat);
                }
                if !self.in_match_pat
                    && !matches!(self.peek(), Tok::LParen | Tok::Dot | Tok::LBrace)
                {
                    // In `let` / `for` a bare uppercase name is a binding, e.g. `let N = 10`.
                    return Ok(Pattern::Bind(name, false));
                }
                if name == "Some" && self.is(&Tok::LParen) {
                    self.advance();
                    let inner = self.parse_pattern()?;
                    self.expect(&Tok::RParen, "`)`")?;
                    return Ok(Pattern::Some(Box::new(inner)));
                }
                if name == "Ok" && self.is(&Tok::LParen) {
                    self.advance();
                    let inner = self.parse_pattern()?;
                    self.expect(&Tok::RParen, "`)`")?;
                    return Ok(Pattern::OkPat(Box::new(inner)));
                }
                if name == "Err" && self.is(&Tok::LParen) {
                    self.advance();
                    let inner = self.parse_pattern()?;
                    self.expect(&Tok::RParen, "`)`")?;
                    return Ok(Pattern::ErrPat(Box::new(inner)));
                }
                if self.eat(&Tok::Dot) {
                    let (variant, _) = self.expect_ident()?;
                    let args = self.parse_pattern_args()?;
                    return Ok(Pattern::Variant {
                        enum_name: Some(name),
                        name: variant,
                        args,
                    });
                }
                if self.is(&Tok::LBrace) {
                    self.advance();
                    self.skip_newlines();
                    let mut fields = Vec::new();
                    let mut rest = false;
                    while !self.is(&Tok::RBrace) {
                        if self.eat(&Tok::DotDot) {
                            rest = true;
                            self.skip_newlines();
                            break;
                        }
                        let (fname, _) = self.expect_ident()?;
                        let pat = if self.eat(&Tok::Colon) {
                            self.parse_pattern()?
                        } else {
                            Pattern::Bind(fname.clone(), false)
                        };
                        fields.push((fname, pat));
                        self.skip_newlines();
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                        self.skip_newlines();
                    }
                    self.expect(&Tok::RBrace, "`}`")?;
                    return Ok(Pattern::Struct { name, fields, rest });
                }
                let args = self.parse_pattern_args()?;
                Ok(Pattern::Variant {
                    enum_name: None,
                    name,
                    args,
                })
            }
            Tok::Kw("true") => {
                self.advance();
                Ok(Pattern::Lit(LitVal::Bool(true)))
            }
            Tok::Kw("false") => {
                self.advance();
                Ok(Pattern::Lit(LitVal::Bool(false)))
            }
            Tok::Kw("nil") => {
                self.advance();
                Ok(Pattern::Lit(LitVal::Nil))
            }
            Tok::Int(n) => {
                self.advance();
                Ok(Pattern::Lit(LitVal::Int(n)))
            }
            Tok::Minus => {
                self.advance();
                match self.peek().clone() {
                    Tok::Int(n) => {
                        self.advance();
                        Ok(Pattern::Lit(LitVal::Int(-n)))
                    }
                    Tok::Float(f) => {
                        self.advance();
                        Ok(Pattern::Lit(LitVal::Float(-f)))
                    }
                    other => Err(ParseError::new(
                        format!("expected number after `-` in pattern, found {}", describe(&other)),
                        pos,
                    )),
                }
            }
            Tok::Float(f) => {
                self.advance();
                Ok(Pattern::Lit(LitVal::Float(f)))
            }
            Tok::Str(parts) => {
                self.advance();
                let mut s = String::new();
                for p in parts {
                    if let StrPart::Text(t) = p {
                        s.push_str(&t);
                    }
                }
                Ok(Pattern::Lit(LitVal::Str(s)))
            }
            Tok::LBracket => {
                self.advance();
                self.skip_newlines();
                let mut items = Vec::new();
                let mut rest = None;
                while !self.is(&Tok::RBracket) {
                    if self.eat(&Tok::DotDot) {
                        if matches!(self.peek(), Tok::Ident(_)) {
                            let (n, _) = self.expect_ident()?;
                            rest = Some(Box::new(Pattern::Bind(n, false)));
                        } else {
                            rest = Some(Box::new(Pattern::Wild));
                        }
                        self.skip_newlines();
                        break;
                    }
                    items.push(self.parse_pattern()?);
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RBracket, "`]`")?;
                Ok(Pattern::List(items, rest))
            }
            Tok::LParen => {
                self.advance();
                self.skip_newlines();
                if self.eat(&Tok::RParen) {
                    return Ok(Pattern::Tuple(Vec::new()));
                }
                let first = self.parse_pattern()?;
                if self.is(&Tok::RParen) {
                    self.advance();
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.eat(&Tok::Comma) {
                    self.skip_newlines();
                    if self.is(&Tok::RParen) {
                        break;
                    }
                    items.push(self.parse_pattern()?);
                }
                self.expect(&Tok::RParen, "`)`")?;
                Ok(Pattern::Tuple(items))
            }
            other => Err(ParseError::new(
                format!("expected pattern, found {}", describe(&other)),
                pos,
            )),
        }
    }

    fn parse_pattern_args(&mut self) -> PResult<Vec<Pattern>> {
        let mut args = Vec::new();
        if self.eat(&Tok::LParen) {
            self.skip_newlines();
            while !self.is(&Tok::RParen) {
                args.push(self.parse_pattern()?);
                self.skip_newlines();
                if !self.eat(&Tok::Comma) {
                    break;
                }
                self.skip_newlines();
            }
            self.expect(&Tok::RParen, "`)`")?;
        }
        Ok(args)
    }

    // ---------------- expressions ----------------

    pub fn parse_expr(&mut self) -> PResult<Expr> {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> PResult<Expr> {
        let lhs = self.parse_pipe()?;
        let op = match self.peek() {
            Tok::Eq => Some(AssignOp::Set),
            Tok::PlusEq => Some(AssignOp::Add),
            Tok::MinusEq => Some(AssignOp::Sub),
            Tok::StarEq => Some(AssignOp::Mul),
            Tok::SlashEq => Some(AssignOp::Div),
            Tok::PercentEq => Some(AssignOp::Mod),
            _ => None,
        };
        if let Some(op) = op {
            let pos = lhs.pos;
            match &lhs.kind {
                ExprKind::Ident(_) => {}
                ExprKind::Member(..) | ExprKind::Index(..) => {
                    return Err(ParseError::new(
                        "values are immutable: cannot assign to a field or index. Use `set(collection, key, value)` which returns a new value",
                        pos,
                    ));
                }
                _ => {
                    return Err(ParseError::new("invalid assignment target", pos));
                }
            }
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_assign()?;
            return Ok(Expr::new(
                ExprKind::Assign(Box::new(lhs), op, Box::new(rhs)),
                pos,
            ));
        }
        Ok(lhs)
    }

    fn parse_pipe(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_coalesce()?;
        while self.is(&Tok::PipeGt) {
            let pos = self.pos();
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_postfix()?;
            lhs = Expr::new(ExprKind::Pipe(Box::new(lhs), Box::new(rhs)), pos);
        }
        Ok(lhs)
    }

    fn parse_coalesce(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_or()?;
        while self.is(&Tok::QuestionQuestion) {
            let pos = self.pos();
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_or()?;
            lhs = Expr::new(ExprKind::Coalesce(Box::new(lhs), Box::new(rhs)), pos);
        }
        Ok(lhs)
    }

    fn parse_or(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_and()?;
        loop {
            let pos = self.pos();
            if self.eat(&Tok::OrOr) || self.eat_kw("or") {
                self.skip_newlines();
                let rhs = self.parse_and()?;
                lhs = Expr::new(
                    ExprKind::Binary(BinOp::Or, Box::new(lhs), Box::new(rhs)),
                    pos,
                );
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let pos = self.pos();
            if self.eat(&Tok::AndAnd) || self.eat_kw("and") {
                self.skip_newlines();
                let rhs = self.parse_cmp()?;
                lhs = Expr::new(
                    ExprKind::Binary(BinOp::And, Box::new(lhs), Box::new(rhs)),
                    pos,
                );
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_range()?;
        loop {
            let pos = self.pos();
            let op = match self.peek() {
                Tok::EqEq => Some(BinOp::Eq),
                Tok::BangEq => Some(BinOp::Ne),
                Tok::Lt => Some(BinOp::Lt),
                Tok::LtEq => Some(BinOp::Le),
                Tok::Gt => Some(BinOp::Gt),
                Tok::GtEq => Some(BinOp::Ge),
                _ => None,
            };
            let Some(op) = op else { break };
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_range()?;
            lhs = Expr::new(
                ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                pos,
            );
        }
        Ok(lhs)
    }

    fn parse_range(&mut self) -> PResult<Expr> {
        let start = self.parse_add()?;
        let pos = self.pos();
        if self.eat(&Tok::DotDot) {
            let end = self.parse_add()?;
            return Ok(Expr::new(
                ExprKind::Range {
                    start: Some(Box::new(start)),
                    end: Some(Box::new(end)),
                    inclusive: false,
                },
                pos,
            ));
        }
        if self.eat(&Tok::DotDotEq) {
            let end = self.parse_add()?;
            return Ok(Expr::new(
                ExprKind::Range {
                    start: Some(Box::new(start)),
                    end: Some(Box::new(end)),
                    inclusive: true,
                },
                pos,
            ));
        }
        Ok(start)
    }

    fn parse_add(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_mul()?;
        loop {
            let pos = self.pos();
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_mul()?;
            lhs = Expr::new(
                ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                pos,
            );
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_unary()?;
        loop {
            let pos = self.pos();
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_unary()?;
            lhs = Expr::new(
                ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                pos,
            );
        }
        Ok(lhs)
    }

    /// `**` binds tighter than unary minus: `-2 ** 2` is `-(2 ** 2)`.
    fn parse_unary(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        if self.eat(&Tok::Minus) {
            let e = self.parse_unary()?;
            return Ok(Expr::new(ExprKind::Unary(UnOp::Neg, Box::new(e)), pos));
        }
        if self.eat(&Tok::Bang) || self.eat_kw("not") {
            let e = self.parse_unary()?;
            return Ok(Expr::new(ExprKind::Unary(UnOp::Not, Box::new(e)), pos));
        }
        self.parse_pow()
    }

    fn parse_pow(&mut self) -> PResult<Expr> {
        let lhs = self.parse_as()?;
        if self.is(&Tok::StarStar) {
            let pos = self.pos();
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_unary()?;
            return Ok(Expr::new(
                ExprKind::Binary(BinOp::Pow, Box::new(lhs), Box::new(rhs)),
                pos,
            ));
        }
        Ok(lhs)
    }

    fn parse_as(&mut self) -> PResult<Expr> {
        let mut e = self.parse_postfix()?;
        while self.at_kw("as") {
            self.advance();
            let ty = self.parse_type_atom()?;
            let pos = e.pos;
            e = Expr::new(ExprKind::As(Box::new(e), ty), pos);
        }
        Ok(e)
    }

    fn parse_postfix(&mut self) -> PResult<Expr> {
        let mut e = self.parse_primary()?;
        loop {
            match self.peek() {
                Tok::Dot => {
                    self.advance();
                    let (name, _) = self.expect_ident()?;
                    let pos = e.pos;
                    e = Expr::new(ExprKind::Member(Box::new(e), name), pos);
                }
                Tok::LParen => {
                    let args = self.parse_args()?;
                    let pos = e.pos;
                    e = Expr::new(ExprKind::Call(Box::new(e), args), pos);
                }
                Tok::LBracket => {
                    self.advance();
                    self.skip_newlines();
                    let idx = self.parse_expr()?;
                    self.skip_newlines();
                    self.expect(&Tok::RBracket, "`]`")?;
                    let pos = e.pos;
                    e = Expr::new(ExprKind::Index(Box::new(e), Box::new(idx)), pos);
                }
                Tok::Question => {
                    self.advance();
                    let pos = e.pos;
                    e = Expr::new(ExprKind::Try(Box::new(e)), pos);
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn parse_args(&mut self) -> PResult<Vec<Expr>> {
        self.expect(&Tok::LParen, "`(`")?;
        self.skip_newlines();
        let mut args = Vec::new();
        while !self.is(&Tok::RParen) {
            args.push(self.parse_expr()?);
            self.skip_newlines();
            if !self.eat(&Tok::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(&Tok::RParen, "`)`")?;
        Ok(args)
    }

    fn parse_primary(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        match self.peek().clone() {
            Tok::Int(n) => {
                self.advance();
                Ok(Expr::new(ExprKind::Int(n), pos))
            }
            Tok::Float(f) => {
                self.advance();
                Ok(Expr::new(ExprKind::Float(f), pos))
            }
            Tok::Str(parts) => {
                self.advance();
                let mut out = Vec::new();
                for p in parts {
                    match p {
                        StrPart::Text(t) => out.push(StrSeg::Text(t)),
                        StrPart::Expr(src) => {
                            let e = Parser::parse_interp(&src, pos)?;
                            out.push(StrSeg::Expr(e));
                        }
                    }
                }
                Ok(Expr::new(ExprKind::Str(out), pos))
            }
            Tok::Kw("true") => {
                self.advance();
                Ok(Expr::new(ExprKind::Bool(true), pos))
            }
            Tok::Kw("false") => {
                self.advance();
                Ok(Expr::new(ExprKind::Bool(false), pos))
            }
            Tok::Kw("nil") => {
                self.advance();
                Ok(Expr::new(ExprKind::Nil, pos))
            }
            Tok::Ident(name) => {
                self.advance();
                let is_type_name = name.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
                let looks_like_struct_lit = is_type_name
                    && self.is(&Tok::LBrace)
                    && match self.peek_at(1) {
                        Tok::RBrace => true,
                        Tok::Ident(_) => matches!(
                            self.peek_at(2),
                            Tok::Colon | Tok::Comma | Tok::RBrace
                        ),
                        _ => false,
                    };
                if looks_like_struct_lit {
                    self.advance();
                    self.skip_newlines();
                    let mut fields = Vec::new();
                    while !self.is(&Tok::RBrace) {
                        let (fname, _) = self.expect_ident()?;
                        let fval = if self.eat(&Tok::Colon) {
                            self.skip_newlines();
                            self.parse_expr()?
                        } else {
                            // field shorthand: `Point { x, y }`
                            Expr::new(ExprKind::Ident(fname.clone()), pos)
                        };
                        fields.push((fname, fval));
                        self.skip_newlines();
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                        self.skip_newlines();
                    }
                    self.expect(&Tok::RBrace, "`}`")?;
                    return Ok(Expr::new(ExprKind::StructLit { name, fields }, pos));
                }
                Ok(Expr::new(ExprKind::Ident(name), pos))
            }
            Tok::LParen => {
                self.advance();
                self.skip_newlines();
                if self.eat(&Tok::RParen) {
                    return Ok(Expr::new(ExprKind::Nil, pos));
                }
                let first = self.parse_expr()?;
                self.skip_newlines();
                if self.eat(&Tok::Comma) {
                    let mut items = vec![first];
                    self.skip_newlines();
                    while !self.is(&Tok::RParen) {
                        items.push(self.parse_expr()?);
                        self.skip_newlines();
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                        self.skip_newlines();
                    }
                    self.expect(&Tok::RParen, "`)`")?;
                    return Ok(Expr::new(ExprKind::Tuple(items), pos));
                }
                self.expect(&Tok::RParen, "`)`")?;
                Ok(first)
            }
            Tok::LBracket => {
                self.advance();
                self.skip_newlines();
                let mut items = Vec::new();
                while !self.is(&Tok::RBracket) {
                    items.push(self.parse_expr()?);
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RBracket, "`]`")?;
                Ok(Expr::new(ExprKind::List(items), pos))
            }
            Tok::LBrace => {
                self.advance();
                self.skip_newlines();
                let mut entries = Vec::new();
                while !self.is(&Tok::RBrace) {
                    let k = self.parse_expr()?;
                    if !self.eat(&Tok::Colon) {
                        return Err(ParseError::new(
                            "expected `:` in map literal (keys are written as `key: value`)",
                            self.pos(),
                        ));
                    }
                    self.skip_newlines();
                    let v = self.parse_expr()?;
                    entries.push((k, v));
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::RBrace, "`}`")?;
                Ok(Expr::new(ExprKind::Map(entries), pos))
            }
            Tok::Pipe => {
                self.advance();
                let mut params = Vec::new();
                self.skip_newlines();
                while !self.is(&Tok::Pipe) {
                    let (name, ppos) = self.expect_ident()?;
                    let ty = if self.eat(&Tok::Colon) {
                        Some(self.parse_type()?)
                    } else {
                        None
                    };
                    params.push(Param {
                        name,
                        ty,
                        default: None,
                        pos: ppos,
                    });
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(&Tok::Pipe, "`|` closing lambda parameters")?;
                self.skip_newlines();
                let body = self.parse_expr()?;
                Ok(Expr::new(ExprKind::Lambda(params, Box::new(body)), pos))
            }
            Tok::Kw("fn") => {
                self.advance();
                let params = self.parse_params()?;
                let _ret = if self.eat(&Tok::Arrow) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                let body = self.parse_block()?;
                let bpos = pos;
                Ok(Expr::new(
                    ExprKind::Lambda(
                        params,
                        Box::new(Expr::new(ExprKind::Block(body), bpos)),
                    ),
                    pos,
                ))
            }
            Tok::Kw("if") => self.parse_if_expr(),
            Tok::Kw("match") => self.parse_match_expr(),
            other => Err(ParseError::new(
                format!("expected expression, found {}", describe(&other)),
                pos,
            )),
        }
    }

    fn parse_if_expr(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.expect_kw("if")?;
        let cond = self.parse_expr()?;
        let then = self.parse_block()?;
        let else_ = if self.eat_kw("else") {
            if self.at_kw("if") {
                Some(Box::new(self.parse_if_expr()?))
            } else {
                let epos = self.pos();
                let stmts = self.parse_block()?;
                Some(Box::new(Expr::new(ExprKind::Block(stmts), epos)))
            }
        } else {
            None
        };
        Ok(Expr::new(
            ExprKind::If {
                cond: Box::new(cond),
                then,
                else_,
            },
            pos,
        ))
    }

    fn parse_match_expr(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.expect_kw("match")?;
        let subject = self.parse_expr()?;
        self.expect(&Tok::LBrace, "`{`")?;
        self.skip_newlines();
        let mut arms = Vec::new();
        while !self.is(&Tok::RBrace) {
            let arm_pos = self.pos();
            let prev = self.in_match_pat;
            self.in_match_pat = true;
            let pat = self.parse_pattern()?;
            self.in_match_pat = prev;
            let guard = if self.eat_kw("if") {
                Some(self.parse_expr()?)
            } else {
                None
            };
            self.expect(&Tok::FatArrow, "`=>`")?;
            self.skip_newlines();
            let body = if self.is(&Tok::LBrace) {
                let bpos = self.pos();
                let stmts = self.parse_block()?;
                Expr::new(ExprKind::Block(stmts), bpos)
            } else {
                self.parse_expr()?
            };
            arms.push(Arm {
                pat,
                guard,
                body,
                pos: arm_pos,
            });
            if self.eat(&Tok::Comma) {
                self.skip_newlines();
            } else if matches!(self.peek(), Tok::Newline) {
                self.skip_newlines();
            } else if !self.is(&Tok::RBrace) {
                return Err(ParseError::new(
                    "expected `,` or newline between match arms",
                    self.pos(),
                ));
            }
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(Expr::new(
            ExprKind::Match {
                subject: Box::new(subject),
                arms,
            },
            pos,
        ))
    }
}

pub fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(n) => format!("`{n}`"),
        Tok::Float(f) => format!("`{f}`"),
        Tok::Str(_) => "string literal".into(),
        Tok::Ident(s) => format!("`{s}`"),
        Tok::Kw(k) => format!("`{k}`"),
        Tok::LParen => "`(`".into(),
        Tok::RParen => "`)`".into(),
        Tok::LBracket => "`[`".into(),
        Tok::RBracket => "`]`".into(),
        Tok::LBrace => "`{`".into(),
        Tok::RBrace => "`}`".into(),
        Tok::Comma => "`,`".into(),
        Tok::Colon => "`:`".into(),
        Tok::Semi => "`;`".into(),
        Tok::Dot => "`.`".into(),
        Tok::DotDot => "`..`".into(),
        Tok::DotDotEq => "`..=`".into(),
        Tok::Pipe => "`|`".into(),
        Tok::PipeGt => "`|>`".into(),
        Tok::FatArrow => "`=>`".into(),
        Tok::Arrow => "`->`".into(),
        Tok::Question => "`?`".into(),
        Tok::QuestionQuestion => "`??`".into(),
        Tok::Plus => "`+`".into(),
        Tok::Minus => "`-`".into(),
        Tok::Star => "`*`".into(),
        Tok::Slash => "`/`".into(),
        Tok::Percent => "`%`".into(),
        Tok::StarStar => "`**`".into(),
        Tok::Eq => "`=`".into(),
        Tok::EqEq => "`==`".into(),
        Tok::BangEq => "`!=`".into(),
        Tok::Lt => "`<`".into(),
        Tok::LtEq => "`<=`".into(),
        Tok::Gt => "`>`".into(),
        Tok::GtEq => "`>=`".into(),
        Tok::AndAnd => "`&&`".into(),
        Tok::OrOr => "`||`".into(),
        Tok::Bang => "`!`".into(),
        Tok::PlusEq => "`+=`".into(),
        Tok::MinusEq => "`-=`".into(),
        Tok::StarEq => "`*=`".into(),
        Tok::SlashEq => "`/=`".into(),
        Tok::PercentEq => "`%=`".into(),
        Tok::Newline => "newline".into(),
        Tok::Eof => "end of file".into(),
    }
}

pub fn parse(src: &str) -> PResult<Vec<Stmt>> {
    let mut p = Parser::new(src)?;
    p.parse_program()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fn_and_pipe() {
        let stmts = parse("fn dbl(x: int) -> int { x * 2 }\nlet y = 3 |> dbl\n").unwrap();
        assert_eq!(stmts.len(), 2);
    }

    #[test]
    fn parse_match() {
        let src = r#"
match x {
  Some(v) => v,
  None => 0,
}
"#;
        let stmts = parse(src).unwrap();
        assert_eq!(stmts.len(), 1);
    }

    #[test]
    fn parse_struct_lit() {
        let stmts = parse("struct P { x: int, y: int }\nlet p = P { x: 1, y: 2 }\n").unwrap();
        assert_eq!(stmts.len(), 2);
    }

    #[test]
    fn parse_if_and_map() {
        let stmts = parse(
            "let m = { \"a\": 1 }\nif m[\"a\"] == 1 {\n  print(\"ok\")\n} else {\n  print(\"no\")\n}\n",
        )
        .unwrap();
        assert_eq!(stmts.len(), 2);
    }

    #[test]
    fn parse_lambda() {
        let stmts = parse("let f = |x, y| x + y\nlet z = f(1, 2)\n").unwrap();
        assert_eq!(stmts.len(), 2);
    }
}
