//! Built-in functions: spec table, installation, dispatch, static return types.

use std::collections::BTreeMap;
use std::io::Write;
use std::rc::Rc;

use crate::ast::{Pos, Type};
use crate::interp::{rt, EvalResult, Interp, RErr, Signal};
use crate::value::Env;
use crate::value::*;

pub struct BuiltinSpec {
    pub name: &'static str,
    pub min: usize,
    pub max: usize,
    pub cap: Option<&'static str>,
}

const INF: usize = usize::MAX;

macro_rules! b {
    ($name:expr, $min:expr, $max:expr) => {
        BuiltinSpec { name: $name, min: $min, max: $max, cap: None }
    };
    ($name:expr, $min:expr, $max:expr, $cap:expr) => {
        BuiltinSpec { name: $name, min: $min, max: $max, cap: Some($cap) }
    };
}

pub const BUILTINS: &[BuiltinSpec] = &[
    // core
    b!("print", 0, INF),
    b!("len", 1, 1),
    b!("typeof", 1, 1),
    b!("str", 1, 1),
    b!("int", 1, 1),
    b!("float", 1, 1),
    b!("bool", 1, 1),
    b!("assert", 1, 2),
    b!("panic", 1, 1),
    b!("args", 0, 0),
    b!("range", 1, 2),
    b!("abs", 1, 1),
    b!("min", 2, 2),
    b!("max", 2, 2),
    b!("floor", 1, 1),
    b!("ceil", 1, 1),
    b!("round", 1, 1),
    b!("sqrt", 1, 1),
    b!("pow", 2, 2),
    b!("sin", 1, 1),
    b!("cos", 1, 1),
    b!("log", 1, 1),
    b!("exp", 1, 1),
    b!("sum", 1, 1),
    b!("mean", 1, 1),
    // strings
    b!("upper", 1, 1),
    b!("lower", 1, 1),
    b!("trim", 1, 1),
    b!("split", 2, 2),
    b!("join", 2, 2),
    b!("replace", 3, 3),
    b!("starts_with", 2, 2),
    b!("ends_with", 2, 2),
    b!("contains", 2, 2),
    b!("chars", 1, 1),
    b!("index_of", 2, 2),
    b!("slice", 2, 3),
    b!("repeat", 2, 2),
    // lists
    b!("push", 2, 2),
    b!("append", 2, 2),
    b!("concat", 2, 2),
    b!("map", 2, 2),
    b!("filter", 2, 2),
    b!("reduce", 3, 3),
    b!("each", 2, 2),
    b!("sort", 1, 1),
    b!("sort_by", 2, 2),
    b!("reverse", 1, 1),
    b!("zip", 2, 2),
    b!("enumerate", 1, 1),
    b!("flatten", 1, 1),
    b!("flat_map", 2, 2),
    b!("unique", 1, 1),
    b!("first", 1, 1),
    b!("last", 1, 1),
    b!("take", 2, 2),
    b!("drop", 2, 2),
    b!("any", 2, 2),
    b!("all", 2, 2),
    b!("find", 2, 2),
    // maps
    b!("keys", 1, 1),
    b!("values", 1, 1),
    b!("get", 2, 3),
    b!("set", 3, 3),
    b!("remove", 2, 2),
    b!("has", 2, 2),
    b!("entries", 1, 1),
    // constructors
    b!("Some", 1, 1),
    b!("Ok", 1, 1),
    b!("Err", 1, 1),
    // privacy
    b!("secret", 1, 1),
    b!("reveal", 1, 1, "secret.reveal"),
    b!("is_secret", 1, 1),
    b!("is_ok", 1, 1),
    b!("is_err", 1, 1),
    // capabilities
    b!("fs.read", 1, 1, "fs.read"),
    b!("fs.write", 2, 2, "fs.write"),
    b!("fs.append", 2, 2, "fs.write"),
    b!("fs.exists", 1, 1, "fs.read"),
    b!("fs.list", 1, 1, "fs.read"),
    b!("env.get", 1, 1, "env"),
    b!("time.now", 0, 0, "time"),
    b!("time.now_ms", 0, 0, "time"),
    b!("rand.int", 2, 2, "rand"),
    b!("rand.float", 0, 0, "rand"),
];

pub fn spec(name: &str) -> Option<&'static BuiltinSpec> {
    BUILTINS.iter().find(|s| s.name == name)
}

pub fn install_builtins(globals: &Env) {
    for s in BUILTINS {
        crate::interp::env_define(globals, s.name, Value::Builtin(s.name), false);
    }
    crate::interp::env_define(globals, "None", Value::none(), false);
    crate::interp::env_define(globals, "PI", Value::Float(std::f64::consts::PI), false);
    crate::interp::env_define(globals, "E", Value::Float(std::f64::consts::E), false);

    let ns = |names: &[(&str, &'static str)]| -> Value {
        let mut m = BTreeMap::new();
        for (k, v) in names {
            m.insert(k.to_string(), Value::Builtin(v));
        }
        Value::Namespace(Rc::new(m))
    };
    crate::interp::env_define(
        globals,
        "fs",
        ns(&[
            ("read", "fs.read"),
            ("write", "fs.write"),
            ("append", "fs.append"),
            ("exists", "fs.exists"),
            ("list", "fs.list"),
        ]),
        false,
    );
    crate::interp::env_define(globals, "env", ns(&[("get", "env.get")]), false);
    crate::interp::env_define(
        globals,
        "time",
        ns(&[("now", "time.now"), ("now_ms", "time.now_ms")]),
        false,
    );
    crate::interp::env_define(
        globals,
        "rand",
        ns(&[("int", "rand.int"), ("float", "rand.float")]),
        false,
    );
}

pub const NAMESPACES: &[&str] = &["fs", "env", "time", "rand"];

// ---------------------------------------------------------------------------
// Static return-type hints for the checker
// ---------------------------------------------------------------------------

pub fn builtin_ret(name: &str, args: &[Option<Type>]) -> Option<Type> {
    let arg0 = || args.first().cloned().flatten();
    let t = match name {
        "len" | "index_of" | "time.now" | "time.now_ms" | "rand.int" | "floor" | "ceil"
        | "round" => Type::Int,
        "typeof" | "str" | "upper" | "lower" | "trim" | "join" | "replace" | "repeat" => Type::Str,
        "int" => Type::result(Type::Int),
        "float" => Type::result(Type::Float),
        "rand.float" | "sqrt" | "sin" | "cos" | "log" | "exp" | "pow" => Type::Float,
        "abs" | "min" | "max" | "sum" | "mean" => match arg0() {
            Some(Type::Int) => Type::Int,
            Some(Type::Float) => Type::Float,
            _ => Type::Any,
        },
        "print" | "assert" | "panic" | "each" => Type::Nil,
        "bool" | "starts_with" | "ends_with" | "contains" | "has" | "is_secret" | "is_ok" | "is_err" | "any"
        | "all" | "fs.exists" => Type::Bool,
        "args" | "range" | "split" | "chars" | "keys" => Type::List(Box::new(Type::Str)),
        "map" => match (args.first().cloned().flatten(), args.get(1).cloned().flatten()) {
            (Some(Type::List(elem)), Some(Type::Fn(_, ret))) => {
                Type::List(Box::new(if matches!(*ret, Type::Any) { *elem } else { *ret }))
            }
            (Some(Type::List(elem)), _) => Type::List(elem),
            _ => Type::List(Box::new(Type::Any)),
        },
        "filter" | "sort" | "sort_by" | "unique" | "take" | "drop" | "push" | "append"
        | "concat" | "slice" => match arg0() {
            Some(t @ Type::List(_)) => t,
            Some(Type::Str) if name == "slice" => Type::Str,
            _ => Type::List(Box::new(Type::Any)),
        },
        "reverse" => match arg0() {
            Some(t @ (Type::List(_) | Type::Str)) => t,
            _ => Type::Any,
        },
        "flatten" => match arg0() {
            Some(Type::List(inner)) => match *inner {
                Type::List(x) => Type::List(x),
                _ => Type::List(Box::new(Type::Any)),
            },
            _ => Type::List(Box::new(Type::Any)),
        },
        "flat_map" => Type::List(Box::new(Type::Any)),
        "zip" => {
            let a = match arg0() {
                Some(Type::List(t)) => Some(*t),
                _ => None,
            };
            let b = match args.get(1).cloned().flatten() {
                Some(Type::List(t)) => Some(*t),
                _ => None,
            };
            Type::List(Box::new(Type::Tuple(vec![
                a.unwrap_or(Type::Any),
                b.unwrap_or(Type::Any),
            ])))
        }
        "enumerate" => {
            let a = match arg0() {
                Some(Type::List(t)) => *t,
                _ => Type::Any,
            };
            Type::List(Box::new(Type::Tuple(vec![Type::Int, a])))
        }
        "entries" => match arg0() {
            Some(Type::Map(k, v)) => {
                Type::List(Box::new(Type::Tuple(vec![*k, *v])))
            }
            _ => Type::List(Box::new(Type::Any)),
        },
        "values" => match arg0() {
            Some(Type::Map(_, v)) => Type::List(v),
            _ => Type::List(Box::new(Type::Any)),
        },
        "first" | "last" | "find" | "env.get" => {
            Type::Option(Box::new(Type::Str))
        }
        "get" => {
            if args.len() >= 3 {
                args[2].clone().unwrap_or(Type::Any)
            } else {
                Type::Option(Box::new(Type::Any))
            }
        }
        "set" | "remove" => arg0().filter(|t| matches!(t, Type::Map(..))).unwrap_or(Type::Any),
        "fs.read" | "fs.list" => Type::result(Type::Any),
        "fs.write" | "fs.append" => Type::result(Type::Nil),
        "secret" => Type::Secret(Box::new(arg0().unwrap_or(Type::Any))),
        "reveal" => match arg0() {
            Some(Type::Secret(inner)) => *inner,
            _ => Type::Any,
        },
        _ => return None,
    };
    Some(t)
}

// ---------------------------------------------------------------------------
// Runtime dispatch
// ---------------------------------------------------------------------------

fn err<T>(msg: impl Into<String>, pos: Pos) -> Result<T, Signal> {
    Err(Signal::Err(RErr::new(msg, Some(pos))))
}

fn require_cap(it: &Interp, name: &str, pos: Pos) -> Result<(), Signal> {
    if let Some(s) = spec(name) {
        if let Some(cap) = s.cap {
            if !it.caps.allows_cap(cap) {
                return err(
                    format!(
                        "capability `{cap}` is required to use `{name}`, but it is not declared. Add `cap {cap}` at the top of the file"
                    ),
                    pos,
                );
            }
        }
    }
    Ok(())
}

fn check_fs(it: &Interp, write: bool, path: &str, pos: Pos) -> Result<(), Signal> {
    let (allowed, cap) = if write {
        (&it.caps.fs_write, "fs.write")
    } else {
        (&it.caps.fs_read, "fs.read")
    };
    if allowed.is_none() {
        return err(
            format!(
                "capability `{cap}` is required to access `{path}`. Add `cap {cap}` (optionally with a path prefix) at the top of the file"
            ),
            pos,
        );
    }
    let restricted = !allowed.as_ref().unwrap().is_empty();
    if restricted && path.split(['/', '\\']).any(|c| c == "..") {
        return err(
            format!("path `{path}` is not allowed: `..` traversal is forbidden when `cap {cap}` is scoped"),
            pos,
        );
    }
    if !crate::caps::CapSet::path_allowed(allowed, path) {
        return err(
            format!("path `{path}` is outside the scope granted by `cap {cap}`"),
            pos,
        );
    }
    Ok(())
}

fn secret_err<T>(pos: Pos) -> Result<T, Signal> {
    err(
        "cannot use a Secret as a plain value; call reveal() first (requires cap secret.reveal)",
        pos,
    )
}

fn need_num(v: &Value, pos: Pos) -> Result<f64, Signal> {
    match v {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        Value::Secret(_) => secret_err(pos),
        other => err(
            format!("expected a number, got {}", other.type_name()),
            pos,
        ),
    }
}

fn need_int(v: &Value, pos: Pos) -> Result<i64, Signal> {
    match v {
        Value::Int(n) => Ok(*n),
        Value::Secret(_) => secret_err(pos),
        other => err(format!("expected an int, got {}", other.type_name()), pos),
    }
}

fn need_str(v: &Value, pos: Pos) -> Result<Rc<str>, Signal> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        Value::Secret(_) => secret_err(pos),
        other => err(format!("expected a str, got {}", other.type_name()), pos),
    }
}

fn need_list(v: &Value, pos: Pos) -> Result<Rc<Vec<Value>>, Signal> {
    match v {
        Value::List(l) => Ok(l.clone()),
        Value::Secret(_) => secret_err(pos),
        other => err(format!("expected a list, got {}", other.type_name()), pos),
    }
}

fn need_map(v: &Value, pos: Pos) -> Result<Rc<BTreeMap<String, Value>>, Signal> {
    match v {
        Value::Map(m) => Ok(m.clone()),
        Value::Secret(_) => secret_err(pos),
        other => err(format!("expected a map, got {}", other.type_name()), pos),
    }
}

fn need_callable(v: &Value, pos: Pos) -> Result<Value, Signal> {
    if matches!(v, Value::Fn(_) | Value::Builtin(_) | Value::EnumCtor(..)) {
        Ok(v.clone())
    } else {
        err(
            format!("expected a function, got {}", v.type_name()),
            pos,
        )
    }
}

fn map_key(v: &Value, pos: Pos) -> Result<String, Signal> {
    match v {
        Value::Str(s) => Ok(s.to_string()),
        Value::Int(n) => Ok(n.to_string()),
        Value::Secret(_) => secret_err(pos),
        other => err(
            format!("map keys must be str or int, got {}", other.type_name()),
            pos,
        ),
    }
}

impl Interp {
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rand_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rand_state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
}

pub fn call_builtin(it: &mut Interp, name: &str, args: Vec<Value>, pos: Pos) -> EvalResult {
    // arity check (dynamic, e.g. when a builtin is passed as a value)
    if let Some(s) = spec(name) {
        if args.len() < s.min || args.len() > s.max {
            let range = if s.min == s.max {
                format!("{}", s.min)
            } else if s.max == INF {
                format!("at least {}", s.min)
            } else {
                format!("{}..{}", s.min, s.max)
            };
            return err(
                format!("`{name}` expects {range} argument(s), got {}", args.len()),
                pos,
            );
        }
    }
    require_cap(it, name, pos)?;

    match name {
        // ---------------- core ----------------
        "print" => {
            let line: Vec<String> = args.iter().map(|v| v.to_print()).collect();
            println!("{}", line.join(" "));
            Ok(Value::Nil)
        }
        "len" => match &args[0] {
            Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
            Value::List(l) => Ok(Value::Int(l.len() as i64)),
            Value::Tuple(t) => Ok(Value::Int(t.len() as i64)),
            Value::Map(m) => Ok(Value::Int(m.len() as i64)),
            Value::Secret(_) => secret_err(pos),
            other => err(
                format!("`len` is not defined for {}", other.type_name()),
                pos,
            ),
        },
        "typeof" => Ok(Value::str(args[0].type_name())),
        "str" => Ok(Value::str(args[0].to_print())),
        "int" => {
            let r = match &args[0] {
                Value::Int(n) => Ok(Value::Int(*n)),
                Value::Float(f) => Ok(Value::Int(*f as i64)),
                Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
                Value::Str(s) => match s.trim().parse::<i64>() {
                    Ok(n) => Ok(Value::Int(n)),
                    Err(_) => Ok(Value::err(format!("cannot parse `{s}` as int"))),
                },
                Value::Secret(_) => secret_err(pos),
                other => Ok(Value::err(format!(
                    "cannot convert {} to int",
                    other.type_name()
                ))),
            };
            r.map(|v| match v {
                Value::Res(Err(_)) => v,
                other => Value::ok(other),
            })
        }
        "float" => {
            let r = match &args[0] {
                Value::Int(n) => Ok(Value::Float(*n as f64)),
                Value::Float(f) => Ok(Value::Float(*f)),
                Value::Str(s) => match s.trim().parse::<f64>() {
                    Ok(f) => Ok(Value::Float(f)),
                    Err(_) => Ok(Value::err(format!("cannot parse `{s}` as float"))),
                },
                Value::Secret(_) => secret_err(pos),
                other => Ok(Value::err(format!(
                    "cannot convert {} to float",
                    other.type_name()
                ))),
            };
            r.map(|v| match v {
                Value::Res(Err(_)) => v,
                other => Value::ok(other),
            })
        }
        "bool" => match &args[0] {
            Value::Bool(b) => Ok(Value::Bool(*b)),
            Value::Int(n) => Ok(Value::Bool(*n != 0)),
            Value::Nil => Ok(Value::Bool(false)),
            Value::Secret(_) => secret_err(pos),
            other => err(
                format!("cannot convert {} to bool", other.type_name()),
                pos,
            ),
        },
        "assert" => {
            let ok = match &args[0] {
                Value::Bool(b) => *b,
                other => {
                    return err(
                        format!("`assert` expects bool, got {}", other.type_name()),
                        pos,
                    )
                }
            };
            if ok {
                Ok(Value::Nil)
            } else {
                let msg = if args.len() > 1 {
                    args[1].to_print()
                } else {
                    "assertion failed".to_string()
                };
                err(msg, pos)
            }
        }
        "panic" => err(args[0].to_print(), pos),
        "args" => Ok(Value::list(
            it.args.iter().map(|s| Value::str(s.clone())).collect(),
        )),
        "range" => {
            let (a, b) = if args.len() == 1 {
                (0, need_int(&args[0], pos)?)
            } else {
                (need_int(&args[0], pos)?, need_int(&args[1], pos)?)
            };
            if b - a > 10_000_000 {
                return err("range is too large (limit 10,000,000 elements)", pos);
            }
            let mut out = Vec::new();
            let mut i = a;
            while i < b {
                out.push(Value::Int(i));
                i += 1;
            }
            Ok(Value::list(out))
        }
        "abs" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(n.wrapping_abs())),
            Value::Float(f) => Ok(Value::Float(f.abs())),
            other => err(format!("`abs` expects a number, got {}", other.type_name()), pos),
        },
        "min" | "max" => {
            let a = need_num(&args[0], pos)?;
            let b = need_num(&args[1], pos)?;
            let pick_a = if name == "min" { a <= b } else { a >= b };
            match (&args[0], &args[1]) {
                (Value::Int(x), Value::Int(y)) => {
                    Ok(Value::Int(if pick_a { *x } else { *y }))
                }
                _ => Ok(Value::Float(if pick_a { a } else { b })),
            }
        }
        "floor" | "ceil" | "round" => {
            let x = need_num(&args[0], pos)?;
            let r = match name {
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                _ => x.round(),
            };
            Ok(Value::Int(r as i64))
        }
        "sqrt" => Ok(Value::Float(need_num(&args[0], pos)?.sqrt())),
        "pow" => Ok(Value::Float(
            need_num(&args[0], pos)?.powf(need_num(&args[1], pos)?),
        )),
        "sin" | "cos" | "log" | "exp" => {
            let x = need_num(&args[0], pos)?;
            let r = match name {
                "sin" => x.sin(),
                "cos" => x.cos(),
                "log" => x.ln(),
                _ => x.exp(),
            };
            Ok(Value::Float(r))
        }
        "sum" => {
            let l = need_list(&args[0], pos)?;
            let mut is_float = false;
            let mut acc_i = 0i64;
            let mut acc_f = 0.0f64;
            for v in l.iter() {
                match v {
                    Value::Int(n) => {
                        acc_i += n;
                        acc_f += *n as f64;
                    }
                    Value::Float(f) => {
                        is_float = true;
                        acc_f += f;
                    }
                    Value::Secret(_) => return secret_err(pos),
                    other => {
                        return err(
                            format!("`sum` expects a list of numbers, found {}", other.type_name()),
                            pos,
                        )
                    }
                }
            }
            if is_float {
                Ok(Value::Float(acc_f))
            } else {
                Ok(Value::Int(acc_i))
            }
        }
        "mean" => {
            let l = need_list(&args[0], pos)?;
            if l.is_empty() {
                return err("`mean` of an empty list is undefined", pos);
            }
            let mut total = 0.0;
            for v in l.iter() {
                total += need_num(v, pos)?;
            }
            Ok(Value::Float(total / l.len() as f64))
        }

        // ---------------- strings ----------------
        "upper" => Ok(Value::str(need_str(&args[0], pos)?.to_uppercase())),
        "lower" => Ok(Value::str(need_str(&args[0], pos)?.to_lowercase())),
        "trim" => Ok(Value::str(need_str(&args[0], pos)?.trim().to_string())),
        "split" => {
            let s = need_str(&args[0], pos)?;
            let sep = need_str(&args[1], pos)?;
            let parts: Vec<Value> = if sep.is_empty() {
                s.chars().map(|c| Value::str(c.to_string())).collect()
            } else {
                s.split(sep.as_ref()).map(|p| Value::str(p.to_string())).collect()
            };
            Ok(Value::list(parts))
        }
        "join" => {
            let l = need_list(&args[0], pos)?;
            let sep = need_str(&args[1], pos)?;
            let parts: Vec<String> = l.iter().map(|v| v.to_print()).collect();
            Ok(Value::str(parts.join(&sep)))
        }
        "replace" => {
            let s = need_str(&args[0], pos)?;
            let from = need_str(&args[1], pos)?;
            let to = need_str(&args[2], pos)?;
            Ok(Value::str(s.replace(from.as_ref(), &to)))
        }
        "starts_with" => {
            let s = need_str(&args[0], pos)?;
            let p = need_str(&args[1], pos)?;
            Ok(Value::Bool(s.starts_with(p.as_ref())))
        }
        "ends_with" => {
            let s = need_str(&args[0], pos)?;
            let p = need_str(&args[1], pos)?;
            Ok(Value::Bool(s.ends_with(p.as_ref())))
        }
        "contains" => match (&args[0], &args[1]) {
            (Value::Str(s), Value::Str(sub)) => Ok(Value::Bool(s.contains(&**sub))),
            (Value::List(l), item) => {
                if matches!(item, Value::Secret(_)) {
                    return secret_err(pos);
                }
                for v in l.iter() {
                    if v.deep_eq(item) == Some(true) {
                        return Ok(Value::Bool(true));
                    }
                }
                Ok(Value::Bool(false))
            }
            (Value::Map(m), k) => {
                let key = map_key(k, pos)?;
                Ok(Value::Bool(m.contains_key(&key)))
            }
            (a, _) => err(
                format!("`contains` is not defined for {}", a.type_name()),
                pos,
            ),
        },
        "chars" => {
            let s = need_str(&args[0], pos)?;
            Ok(Value::list(
                s.chars().map(|c| Value::str(c.to_string())).collect(),
            ))
        }
        "index_of" => {
            let s = need_str(&args[0], pos)?;
            let sub = need_str(&args[1], pos)?;
            match s.find(sub.as_ref()) {
                Some(byte_idx) => Ok(Value::Int(s[..byte_idx].chars().count() as i64)),
                None => Ok(Value::Int(-1)),
            }
        }
        "slice" => {
            let start = need_int(&args[1], pos)?;
            match &args[0] {
                Value::Str(s) => {
                    let chars: Vec<char> = s.chars().collect();
                    let n = chars.len() as i64;
                    let end = if args.len() > 2 {
                        need_int(&args[2], pos)?
                    } else {
                        n
                    };
                    let (a, b) = clamp_range(start, end, n);
                    Ok(Value::str(chars[a..b].iter().collect::<String>()))
                }
                Value::List(l) => {
                    let n = l.len() as i64;
                    let end = if args.len() > 2 {
                        need_int(&args[2], pos)?
                    } else {
                        n
                    };
                    let (a, b) = clamp_range(start, end, n);
                    Ok(Value::list(l[a..b].to_vec()))
                }
                Value::Secret(_) => secret_err(pos),
                other => err(
                    format!("`slice` expects a str or list, got {}", other.type_name()),
                    pos,
                ),
            }
        }
        "repeat" => {
            let s = need_str(&args[0], pos)?;
            let n = need_int(&args[1], pos)?;
            if n < 0 {
                return err("`repeat` count must be non-negative", pos);
            }
            Ok(Value::str(s.repeat(n as usize)))
        }

        // ---------------- lists ----------------
        "push" | "append" => {
            let l = need_list(&args[0], pos)?;
            let mut out = (*l).clone();
            out.push(args[1].clone());
            Ok(Value::list(out))
        }
        "concat" => match (&args[0], &args[1]) {
            (Value::List(a), Value::List(b)) => {
                let mut out = (**a).clone();
                out.extend(b.iter().cloned());
                Ok(Value::list(out))
            }
            (Value::Str(a), Value::Str(b)) => Ok(Value::str(format!("{a}{b}"))),
            (Value::Map(a), Value::Map(b)) => {
                let mut m = (**a).clone();
                for (k, v) in b.iter() {
                    m.insert(k.clone(), v.clone());
                }
                Ok(Value::Map(Rc::new(m)))
            }
            (a, b) => err(
                format!("cannot concat {} and {}", a.type_name(), b.type_name()),
                pos,
            ),
        },
        "map" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            let mut out = Vec::with_capacity(l.len());
            for v in l.iter() {
                out.push(it.call_value(&f, vec![v.clone()], pos)?);
            }
            Ok(Value::list(out))
        }
        "filter" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            let mut out = Vec::new();
            for v in l.iter() {
                match it.call_value(&f, vec![v.clone()], pos)? {
                    Value::Bool(true) => out.push(v.clone()),
                    Value::Bool(false) => {}
                    other => {
                        return err(
                            format!(
                                "`filter` predicate must return bool, got {}",
                                other.type_name()
                            ),
                            pos,
                        )
                    }
                }
            }
            Ok(Value::list(out))
        }
        "reduce" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[2], pos)?;
            let mut acc = args[1].clone();
            for v in l.iter() {
                acc = it.call_value(&f, vec![acc, v.clone()], pos)?;
            }
            Ok(acc)
        }
        "each" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            for v in l.iter() {
                it.call_value(&f, vec![v.clone()], pos)?;
            }
            Ok(Value::Nil)
        }
        "sort" => {
            let l = need_list(&args[0], pos)?;
            let mut out = (*l).clone();
            let mut failed = false;
            out.sort_by(|a, b| match a.partial_cmp_val(b) {
                Some(o) => o,
                None => {
                    failed = true;
                    std::cmp::Ordering::Equal
                }
            });
            if failed {
                return err("`sort` requires elements of comparable types", pos);
            }
            Ok(Value::list(out))
        }
        "sort_by" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            let mut keyed = Vec::with_capacity(l.len());
            for (i, v) in l.iter().enumerate() {
                let k = it.call_value(&f, vec![v.clone()], pos)?;
                let kn = need_num(&k, pos)?;
                keyed.push((kn, i, v.clone()));
            }
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.1.cmp(&b.1))
            });
            Ok(Value::list(keyed.into_iter().map(|(_, _, v)| v).collect()))
        }
        "reverse" => match &args[0] {
            Value::List(l) => {
                let mut out = (**l).clone();
                out.reverse();
                Ok(Value::list(out))
            }
            Value::Str(s) => Ok(Value::str(s.chars().rev().collect::<String>())),
            other => err(
                format!("`reverse` expects a list or str, got {}", other.type_name()),
                pos,
            ),
        },
        "zip" => {
            let a = need_list(&args[0], pos)?;
            let b = need_list(&args[1], pos)?;
            let out: Vec<Value> = a
                .iter()
                .zip(b.iter())
                .map(|(x, y)| Value::Tuple(Rc::new(vec![x.clone(), y.clone()])))
                .collect();
            Ok(Value::list(out))
        }
        "enumerate" => {
            let l = need_list(&args[0], pos)?;
            let out: Vec<Value> = l
                .iter()
                .enumerate()
                .map(|(i, v)| Value::Tuple(Rc::new(vec![Value::Int(i as i64), v.clone()])))
                .collect();
            Ok(Value::list(out))
        }
        "flatten" => {
            let l = need_list(&args[0], pos)?;
            let mut out = Vec::new();
            for v in l.iter() {
                match v {
                    Value::List(inner) => out.extend(inner.iter().cloned()),
                    other => out.push(other.clone()),
                }
            }
            Ok(Value::list(out))
        }
        "flat_map" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            let mut out = Vec::new();
            for v in l.iter() {
                let r = it.call_value(&f, vec![v.clone()], pos)?;
                match r {
                    Value::List(inner) => out.extend(inner.iter().cloned()),
                    other => {
                        return err(
                            format!(
                                "`flat_map` callback must return a list, got {}",
                                other.type_name()
                            ),
                            pos,
                        )
                    }
                }
            }
            Ok(Value::list(out))
        }
        "unique" => {
            let l = need_list(&args[0], pos)?;
            let mut out: Vec<Value> = Vec::new();
            for v in l.iter() {
                if matches!(v, Value::Secret(_)) {
                    return secret_err(pos);
                }
                if !out.iter().any(|x| x.deep_eq(v) == Some(true)) {
                    out.push(v.clone());
                }
            }
            Ok(Value::list(out))
        }
        "first" => {
            let l = need_list(&args[0], pos)?;
            Ok(match l.first() {
                Some(v) => Value::some(v.clone()),
                None => Value::none(),
            })
        }
        "last" => {
            let l = need_list(&args[0], pos)?;
            Ok(match l.last() {
                Some(v) => Value::some(v.clone()),
                None => Value::none(),
            })
        }
        "take" => {
            let l = need_list(&args[0], pos)?;
            let n = need_int(&args[1], pos)?.max(0) as usize;
            Ok(Value::list(l.iter().take(n).cloned().collect()))
        }
        "drop" => {
            let l = need_list(&args[0], pos)?;
            let n = need_int(&args[1], pos)?.max(0) as usize;
            Ok(Value::list(l.iter().skip(n).cloned().collect()))
        }
        "any" | "all" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            let want = name == "any";
            for v in l.iter() {
                match it.call_value(&f, vec![v.clone()], pos)? {
                    Value::Bool(b) => {
                        if b == want {
                            return Ok(Value::Bool(want));
                        }
                    }
                    other => {
                        return err(
                            format!(
                                "`{name}` predicate must return bool, got {}",
                                other.type_name()
                            ),
                            pos,
                        )
                    }
                }
            }
            Ok(Value::Bool(!want))
        }
        "find" => {
            let l = need_list(&args[0], pos)?;
            let f = need_callable(&args[1], pos)?;
            for v in l.iter() {
                match it.call_value(&f, vec![v.clone()], pos)? {
                    Value::Bool(true) => return Ok(Value::some(v.clone())),
                    Value::Bool(false) => {}
                    other => {
                        return err(
                            format!(
                                "`find` predicate must return bool, got {}",
                                other.type_name()
                            ),
                            pos,
                        )
                    }
                }
            }
            Ok(Value::none())
        }

        // ---------------- maps ----------------
        "keys" => {
            let m = need_map(&args[0], pos)?;
            Ok(Value::list(m.keys().map(|k| Value::str(k.clone())).collect()))
        }
        "values" => {
            let m = need_map(&args[0], pos)?;
            Ok(Value::list(m.values().cloned().collect()))
        }
        "get" => {
            let m = need_map(&args[0], pos)?;
            let k = map_key(&args[1], pos)?;
            match m.get(&k) {
                Some(v) => {
                    if args.len() > 2 {
                        Ok(v.clone())
                    } else {
                        Ok(Value::some(v.clone()))
                    }
                }
                None => {
                    if args.len() > 2 {
                        Ok(args[2].clone())
                    } else {
                        Ok(Value::none())
                    }
                }
            }
        }
        "set" => {
            let m = need_map(&args[0], pos)?;
            let k = map_key(&args[1], pos)?;
            let mut out = (*m).clone();
            out.insert(k, args[2].clone());
            Ok(Value::Map(Rc::new(out)))
        }
        "remove" => {
            let m = need_map(&args[0], pos)?;
            let k = map_key(&args[1], pos)?;
            let mut out = (*m).clone();
            out.remove(&k);
            Ok(Value::Map(Rc::new(out)))
        }
        "has" => {
            let m = need_map(&args[0], pos)?;
            let k = map_key(&args[1], pos)?;
            Ok(Value::Bool(m.contains_key(&k)))
        }
        "entries" => {
            let m = need_map(&args[0], pos)?;
            Ok(Value::list(
                m.iter()
                    .map(|(k, v)| {
                        Value::Tuple(Rc::new(vec![Value::str(k.clone()), v.clone()]))
                    })
                    .collect(),
            ))
        }

        // ---------------- constructors ----------------
        "Some" => Ok(Value::some(args[0].clone())),
        "Ok" => Ok(Value::ok(args[0].clone())),
        "Err" => match &args[0] {
            Value::Str(s) => Ok(Value::err(s.to_string())),
            other => Ok(Value::Res(Err(Rc::new(other.clone())))),
        },

        // ---------------- privacy ----------------
        "secret" => Ok(Value::Secret(Rc::new(args[0].clone()))),
        "reveal" => {
            it.audit_log("secret.reveal");
            match &args[0] {
                Value::Secret(inner) => Ok((**inner).clone()),
                other => err(
                    format!("`reveal` expects a Secret, got {}", other.type_name()),
                    pos,
                ),
            }
        }
        "is_secret" => Ok(Value::Bool(matches!(args[0], Value::Secret(_)))),
        "is_ok" => Ok(Value::Bool(matches!(args[0], Value::Res(Ok(_)) | Value::Option(Some(_))))),
        "is_err" => Ok(Value::Bool(matches!(args[0], Value::Res(Err(_)) | Value::Option(None)))),

        // ---------------- capability-gated IO ----------------
        "fs.read" => {
            let path = need_str(&args[0], pos)?;
            check_fs(it, false, &path, pos)?;
            it.audit_log(&format!("fs.read {path}"));
            match std::fs::read_to_string(path.as_ref()) {
                Ok(s) => Ok(Value::ok(Value::str(s))),
                Err(e) => Ok(Value::err(format!("cannot read `{path}`: {e}"))),
            }
        }
        "fs.write" => {
            let path = need_str(&args[0], pos)?;
            check_fs(it, true, &path, pos)?;
            it.audit_log(&format!("fs.write {path}"));
            let content = args[1].to_print();
            match std::fs::write(path.as_ref(), content.as_bytes()) {
                Ok(_) => Ok(Value::ok(Value::Nil)),
                Err(e) => Ok(Value::err(format!("cannot write `{path}`: {e}"))),
            }
        }
        "fs.append" => {
            let path = need_str(&args[0], pos)?;
            check_fs(it, true, &path, pos)?;
            it.audit_log(&format!("fs.append {path}"));
            let content = args[1].to_print();
            let res = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path.as_ref())
                .and_then(|mut f| f.write_all(content.as_bytes()));
            match res {
                Ok(_) => Ok(Value::ok(Value::Nil)),
                Err(e) => Ok(Value::err(format!("cannot append to `{path}`: {e}"))),
            }
        }
        "fs.exists" => {
            let path = need_str(&args[0], pos)?;
            check_fs(it, false, &path, pos)?;
            it.audit_log(&format!("fs.exists {path}"));
            Ok(Value::Bool(std::path::Path::new(path.as_ref()).exists()))
        }
        "fs.list" => {
            let path = need_str(&args[0], pos)?;
            check_fs(it, false, &path, pos)?;
            it.audit_log(&format!("fs.list {path}"));
            match std::fs::read_dir(path.as_ref()) {
                Ok(rd) => {
                    let mut names: Vec<String> = Vec::new();
                    for entry in rd.flatten() {
                        names.push(entry.file_name().to_string_lossy().to_string());
                    }
                    names.sort();
                    Ok(Value::ok(Value::list(
                        names.into_iter().map(Value::str).collect(),
                    )))
                }
                Err(e) => Ok(Value::err(format!("cannot list `{path}`: {e}"))),
            }
        }
        "env.get" => {
            let name = need_str(&args[0], pos)?;
            if !it.caps.env_allowed(&name) {
                return err(
                    format!(
                        "environment variable `{name}` is not covered by `cap env` (declare `cap env \"{name}\"` or `cap env`)"
                    ),
                    pos,
                );
            }
            it.audit_log(&format!("env.get {name}"));
            match std::env::var(name.as_ref()) {
                Ok(v) => Ok(Value::some(Value::str(v))),
                Err(_) => Ok(Value::none()),
            }
        }
        "time.now" => {
            it.audit_log("time.now");
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            Ok(Value::Int(secs))
        }
        "time.now_ms" => {
            it.audit_log("time.now_ms");
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            Ok(Value::Int(ms))
        }
        "rand.int" => {
            let a = need_int(&args[0], pos)?;
            let b = need_int(&args[1], pos)?;
            if b <= a {
                return err(
                    format!("`rand.int(a, b)` requires a < b (got {a}, {b})"),
                    pos,
                );
            }
            let span = (b - a) as u64;
            Ok(Value::Int(a + (it.next_rand() % span) as i64))
        }
        "rand.float" => {
            let r = it.next_rand() >> 11;
            Ok(Value::Float(r as f64 / (1u64 << 53) as f64))
        }
        other => rt(format!("internal error: unimplemented builtin `{other}`"), pos),
    }
}

fn clamp_range(start: i64, end: i64, n: i64) -> (usize, usize) {
    let a = if start < 0 { (n + start).max(0) } else { start.min(n) };
    let b = if end < 0 { (n + end).max(0) } else { end.min(n) };
    if b < a {
        (a as usize, a as usize)
    } else {
        (a as usize, b as usize)
    }
}
