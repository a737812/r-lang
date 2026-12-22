//! Runtime values for R.
//!
//! All compound values are immutable and shared via `Rc`, giving value semantics
//! with structural sharing: a function cannot mutate what you gave it, and
//! "updates" produce a new value. `Secret` wraps a value so that it can never
//! be printed, formatted or serialised by accident.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

use crate::ast::{Param, Stmt};
use crate::caps::CapSet;

pub type Env = Rc<RefCell<Scope>>;

#[derive(Debug, Default)]
pub struct Scope {
    pub vars: HashMap<String, Binding>,
    pub parent: Option<Env>,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub value: Value,
    pub mutable: bool,
}

impl Scope {
    pub fn new(parent: Option<Env>) -> Env {
        Rc::new(RefCell::new(Scope {
            vars: HashMap::new(),
            parent,
        }))
    }
}

#[derive(Debug, Clone)]
pub struct Closure {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    pub env: Env,
    pub caps: CapSet,
}

#[derive(Debug, Clone)]
pub struct StructObj {
    pub name: String,
    pub fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct EnumObj {
    pub enum_name: String,
    pub variant: String,
    pub args: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct EnumDef {
    pub name: String,
    /// (variant, arity)
    pub variants: Vec<(String, usize)>,
}

#[derive(Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Map(Rc<BTreeMap<String, Value>>),
    Tuple(Rc<Vec<Value>>),
    Fn(Rc<Closure>),
    Builtin(&'static str),
    Struct(Rc<StructObj>),
    Enum(Rc<EnumObj>),
    Option(Option<Rc<Value>>),
    Res(Result<Rc<Value>, Rc<Value>>),
    Secret(Rc<Value>),
    Namespace(Rc<BTreeMap<String, Value>>),
    EnumType(Rc<EnumDef>),
    EnumCtor(Rc<EnumDef>, String),
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display(0))
    }
}

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(Rc::from(s.into().as_str()))
    }
    pub fn list(v: Vec<Value>) -> Value {
        Value::List(Rc::new(v))
    }
    pub fn some(v: Value) -> Value {
        Value::Option(Some(Rc::new(v)))
    }
    pub fn none() -> Value {
        Value::Option(None)
    }
    pub fn ok(v: Value) -> Value {
        Value::Res(Ok(Rc::new(v)))
    }
    pub fn err(msg: impl Into<String>) -> Value {
        Value::Res(Err(Rc::new(Value::str(msg.into()))))
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nil => "nil",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::List(_) => "list",
            Value::Map(_) => "map",
            Value::Tuple(_) => "tuple",
            Value::Fn(_) | Value::Builtin(_) => "fn",
            Value::Struct(_) => "struct",
            Value::Enum(_) => "enum",
            Value::Option(_) => "Option",
            Value::Res(_) => "Result",
            Value::Secret(_) => "Secret",
            Value::Namespace(_) => "module",
            Value::EnumType(_) | Value::EnumCtor(..) => "enum",
        }
    }

    /// Display nested inside other values (strings are quoted).
    pub fn display(&self, indent: usize) -> String {
        match self {
            Value::Nil => "nil".into(),
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(f) => fmt_float(*f),
            Value::Str(s) => format!("{s:?}"),
            Value::List(items) => {
                let inner: Vec<String> = items.iter().map(|v| v.display(indent)).collect();
                format!("[{}]", inner.join(", "))
            }
            Value::Map(m) => {
                let inner: Vec<String> = m
                    .iter()
                    .map(|(k, v)| format!("{k:?}: {}", v.display(indent)))
                    .collect();
                format!("{{{}}}", inner.join(", "))
            }
            Value::Tuple(items) => {
                let inner: Vec<String> = items.iter().map(|v| v.display(indent)).collect();
                format!("({})", inner.join(", "))
            }
            Value::Fn(c) => format!("<fn {}>", c.name),
            Value::Builtin(n) => format!("<builtin {n}>"),
            Value::Struct(s) => {
                let inner: Vec<String> = s
                    .fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.display(indent)))
                    .collect();
                format!("{} {{ {} }}", s.name, inner.join(", "))
            }
            Value::Enum(e) => {
                if e.args.is_empty() {
                    format!("{}.{}", e.enum_name, e.variant)
                } else {
                    let inner: Vec<String> = e.args.iter().map(|v| v.display(indent)).collect();
                    format!("{}.{}({})", e.enum_name, e.variant, inner.join(", "))
                }
            }
            Value::Option(None) => "None".into(),
            Value::Option(Some(v)) => format!("Some({})", v.display(indent)),
            Value::Res(Ok(v)) => format!("Ok({})", v.display(indent)),
            Value::Res(Err(e)) => format!("Err({})", e.display(indent)),
            Value::Secret(_) => "***".into(),
            Value::Namespace(_) => "<module>".into(),
            Value::EnumType(d) => format!("<enum {}>", d.name),
            Value::EnumCtor(d, v) => format!("<enum {}::{}>", d.name, v),
        }
    }

    /// Display at top level for `print` (plain strings are shown raw).
    pub fn to_print(&self) -> String {
        match self {
            Value::Str(s) => s.to_string(),
            Value::Secret(_) => "***".into(),
            other => other.display(0),
        }
    }

    /// Structural equality. Returns `None` when the values are not comparable
    /// (e.g. secrets, functions).
    pub fn deep_eq(&self, other: &Value) -> Option<bool> {
        match (self, other) {
            (Value::Nil, Value::Nil) => Some(true),
            (Value::Nil, _) | (_, Value::Nil) => Some(false),
            (Value::Bool(a), Value::Bool(b)) => Some(a == b),
            (Value::Int(a), Value::Int(b)) => Some(a == b),
            (Value::Float(a), Value::Float(b)) => Some(a == b),
            (Value::Int(a), Value::Float(b)) => Some(*a as f64 == *b),
            (Value::Float(a), Value::Int(b)) => Some(*a == *b as f64),
            (Value::Str(a), Value::Str(b)) => Some(a == b),
            (Value::List(a), Value::List(b)) => {
                if a.len() != b.len() {
                    return Some(false);
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.deep_eq(y) {
                        Some(true) => {}
                        Some(false) => return Some(false),
                        None => return None,
                    }
                }
                Some(true)
            }
            (Value::Tuple(a), Value::Tuple(b)) => {
                if a.len() != b.len() {
                    return Some(false);
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.deep_eq(y) {
                        Some(true) => {}
                        Some(false) => return Some(false),
                        None => return None,
                    }
                }
                Some(true)
            }
            (Value::Map(a), Value::Map(b)) => {
                if a.len() != b.len() {
                    return Some(false);
                }
                for (k, v) in a.iter() {
                    let ov = b.get(k)?;
                    if v.deep_eq(ov)? != true {
                        return Some(false);
                    }
                }
                Some(true)
            }
            (Value::Option(None), Value::Option(None)) => Some(true),
            (Value::Option(Some(a)), Value::Option(Some(b))) => a.deep_eq(b),
            (Value::Option(_), _) | (_, Value::Option(_)) => Some(false),
            (Value::Res(Ok(a)), Value::Res(Ok(b))) => a.deep_eq(b),
            (Value::Res(Err(a)), Value::Res(Err(b))) => a.deep_eq(b),
            (Value::Res(_), _) | (_, Value::Res(_)) => Some(false),
            (Value::Struct(a), Value::Struct(b)) => {
                if a.name != b.name || a.fields.len() != b.fields.len() {
                    return Some(false);
                }
                for (k, v) in a.fields.iter() {
                    let ov = b.fields.get(k)?;
                    if v.deep_eq(ov)? != true {
                        return Some(false);
                    }
                }
                Some(true)
            }
            (Value::Enum(a), Value::Enum(b)) => {
                if a.enum_name != b.enum_name || a.variant != b.variant || a.args.len() != b.args.len() {
                    return Some(false);
                }
                for (x, y) in a.args.iter().zip(b.args.iter()) {
                    if x.deep_eq(y)? != true {
                        return Some(false);
                    }
                }
                Some(true)
            }
            (Value::Secret(_), _) | (_, Value::Secret(_)) => None,
            (Value::Fn(_), _) | (Value::Builtin(_), _) => None,
            _ => Some(false),
        }
    }

    /// Compare for ordering; only numbers/strings/bools.
    pub fn partial_cmp_val(&self, other: &Value) -> Option<std::cmp::Ordering> {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
            (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
            (Value::Int(a), Value::Float(b)) => (*a as f64).partial_cmp(b),
            (Value::Float(a), Value::Int(b)) => a.partial_cmp(&(*b as f64)),
            (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}

pub fn fmt_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if f == f.trunc() && f.abs() < 1e15 {
        format!("{:.1}", f)
    } else {
        format!("{}", f)
    }
}
