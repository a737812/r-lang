//! Abstract syntax tree for R.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub fn new(line: u32, col: u32) -> Self {
        Pos { line, col }
    }
    pub fn fmt(&self) -> String {
        format!("{}:{}", self.line, self.col)
    }
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Nil,
    Any,
    List(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Tuple(Vec<Type>),
    Option(Box<Type>),
    Result(Box<Type>, Box<Type>),
    Secret(Box<Type>),
    Fn(Vec<Type>, Box<Type>),
    Named(String),
}

impl Type {
    pub fn option(t: Type) -> Type {
        Type::Option(Box::new(t))
    }
    pub fn result(t: Type) -> Type {
        Type::Result(Box::new(t), Box::new(Type::Str))
    }
    /// Strip `Option` / `Result` / `Secret` wrappers to get the payload type.
    pub fn inner(&self) -> Option<&Type> {
        match self {
            Type::Option(t) | Type::Secret(t) => Some(t),
            Type::Result(t, _) => Some(t),
            _ => None,
        }
    }
    pub fn display(&self) -> String {
        match self {
            Type::Int => "int".into(),
            Type::Float => "float".into(),
            Type::Bool => "bool".into(),
            Type::Str => "str".into(),
            Type::Nil => "nil".into(),
            Type::Any => "any".into(),
            Type::List(t) => format!("[{}]", t.display()),
            Type::Map(k, v) => format!("{{{}: {}}}", k.display(), v.display()),
            Type::Tuple(ts) => {
                let inner: Vec<String> = ts.iter().map(|t| t.display()).collect();
                format!("({})", inner.join(", "))
            }
            Type::Option(t) => format!("{}?", t.display()),
            Type::Result(t, e) => {
                if **e == Type::Str {
                    format!("{}!", t.display())
                } else {
                    format!("{}!{}", t.display(), e.display())
                }
            }
            Type::Secret(t) => format!("Secret<{}>", t.display()),
            Type::Fn(ps, r) => {
                let inner: Vec<String> = ps.iter().map(|t| t.display()).collect();
                format!("fn({}) -> {}", inner.join(", "), r.display())
            }
            Type::Named(n) => n.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum LitVal {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Nil,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wild,
    Bind(String, bool),
    Lit(LitVal),
    List(Vec<Pattern>, Option<Box<Pattern>>),
    Tuple(Vec<Pattern>),
    Some(Box<Pattern>),
    NonePat,
    OkPat(Box<Pattern>),
    ErrPat(Box<Pattern>),
    Variant {
        enum_name: Option<String>,
        name: String,
        args: Vec<Pattern>,
    },
    Struct {
        name: String,
        fields: Vec<(String, Pattern)>,
        rest: bool,
    },
    Or(Vec<Pattern>),
}

impl Pattern {
    pub fn bindings(&self) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        self.collect_bindings(&mut out);
        out
    }
    fn collect_bindings(&self, out: &mut Vec<(String, bool)>) {
        match self {
            Pattern::Bind(n, m) => out.push((n.clone(), *m)),
            Pattern::Wild | Pattern::Lit(_) | Pattern::NonePat => {}
            Pattern::List(ps, rest) => {
                for p in ps {
                    p.collect_bindings(out);
                }
                if let Some(r) = rest {
                    r.collect_bindings(out);
                }
            }
            Pattern::Tuple(ps) | Pattern::Or(ps) => {
                for p in ps {
                    p.collect_bindings(out);
                }
            }
            Pattern::Some(p) | Pattern::OkPat(p) | Pattern::ErrPat(p) => p.collect_bindings(out),
            Pattern::Variant { args, .. } => {
                for p in args {
                    p.collect_bindings(out);
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    p.collect_bindings(out);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Option<Type>,
    pub default: Option<Expr>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Cap {
        cap: String,
        arg: Option<String>,
    },
    Use {
        path: String,
        alias: Option<String>,
        grant: Vec<String>,
    },
    Fn {
        name: String,
        params: Vec<Param>,
        ret: Option<Type>,
        body: Vec<Stmt>,
        public: bool,
    },
    Let {
        pat: Pattern,
        ty: Option<Type>,
        init: Expr,
        mutable: bool,
        public: bool,
    },
    Struct {
        name: String,
        fields: Vec<(String, Type)>,
        public: bool,
    },
    Enum {
        name: String,
        variants: Vec<(String, Vec<Type>)>,
        public: bool,
    },
    TypeAlias {
        name: String,
        ty: Type,
        public: bool,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    For {
        pat: Pattern,
        iter: Expr,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    Expr(Expr),
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// Raw string parts produced by the lexer.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Text(String),
    Expr(String),
}

/// Parsed string parts used by the AST.
#[derive(Debug, Clone)]
pub enum StrSeg {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Debug, Clone)]
pub struct Arm {
    pub pat: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Vec<StrSeg>),
    Ident(String),
    List(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    Tuple(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Pipe(Box<Expr>, Box<Expr>),
    Assign(Box<Expr>, AssignOp, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    As(Box<Expr>, Type),
    Lambda(Vec<Param>, Box<Expr>),
    Block(Vec<Stmt>),
    If {
        cond: Box<Expr>,
        then: Vec<Stmt>,
        else_: Option<Box<Expr>>,
    },
    Match {
        subject: Box<Expr>,
        arms: Vec<Arm>,
    },
    Try(Box<Expr>),
    Coalesce(Box<Expr>, Box<Expr>),
    Range {
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        inclusive: bool,
    },
    StructLit {
        name: String,
        fields: Vec<(String, Expr)>,
    },
}

impl Expr {
    pub fn new(kind: ExprKind, pos: Pos) -> Self {
        Expr { kind, pos }
    }
}
