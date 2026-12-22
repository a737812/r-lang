//! Tree-walking evaluator with capability enforcement.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ast::*;
use crate::caps::CapSet;
use crate::parser::parse;
use crate::value::*;

#[derive(Debug, Clone)]
pub struct RErr {
    pub msg: String,
    pub pos: Option<Pos>,
    pub trace: Vec<String>,
}

impl RErr {
    pub fn new(msg: impl Into<String>, pos: Option<Pos>) -> Self {
        RErr {
            msg: msg.into(),
            pos,
            trace: Vec::new(),
        }
    }
    pub fn render(&self, file: &str) -> String {
        let mut s = match self.pos {
            Some(p) => format!("runtime error: {}\n  --> {}:{}:{}", self.msg, file, p.line, p.col),
            None => format!("runtime error: {}", self.msg),
        };
        if !self.trace.is_empty() {
            s.push_str("\ntraceback (most recent call last):");
            let frames: Vec<&String> = self.trace.iter().rev().collect();
            let n = frames.len();
            if n <= 16 {
                for t in frames {
                    s.push_str("\n  ");
                    s.push_str(t);
                }
            } else {
                for t in frames.iter().take(8) {
                    s.push_str("\n  ");
                    s.push_str(t);
                }
                s.push_str(&format!("\n  ... {} more frames ...", n - 16));
                for t in frames.iter().skip(n - 8) {
                    s.push_str("\n  ");
                    s.push_str(t);
                }
            }
        }
        s
    }
}

pub enum Signal {
    Err(RErr),
    Return(Value),
    Break,
    Continue,
}

pub type EvalResult = Result<Value, Signal>;

pub fn rt<T>(msg: impl Into<String>, pos: Pos) -> Result<T, Signal> {
    Err(Signal::Err(RErr::new(msg, Some(pos))))
}

pub fn env_get(env: &Env, name: &str) -> Option<Value> {
    let mut cur = Some(env.clone());
    while let Some(e) = cur {
        let b = e.borrow();
        if let Some(bind) = b.vars.get(name) {
            return Some(bind.value.clone());
        }
        cur = b.parent.clone();
    }
    None
}

pub fn env_define(env: &Env, name: &str, value: Value, mutable: bool) {
    env.borrow_mut()
        .vars
        .insert(name.to_string(), Binding { value, mutable });
}

pub fn env_assign(env: &Env, name: &str, value: Value) -> Result<(), String> {
    let mut cur = Some(env.clone());
    while let Some(e) = cur {
        let mut b = e.borrow_mut();
        if let Some(bind) = b.vars.get_mut(name) {
            if !bind.mutable {
                return Err(format!(
                    "cannot assign to immutable variable `{name}` (declare it with `let mut`)"
                ));
            }
            bind.value = value;
            return Ok(());
        }
        let parent = b.parent.clone();
        drop(b);
        cur = parent;
    }
    Err(format!("undefined variable `{name}`"))
}

fn caps_key(grant: &CapSet) -> String {
    format!(
        "{:?}|{:?}|{:?}|{}{}{}",
        grant.fs_read, grant.fs_write, grant.env, grant.time as u8, grant.rand as u8, grant.secret as u8
    )
}

pub struct Interp {
    pub globals: Env,
    pub caps: CapSet,
    pub audit: bool,
    pub dir: PathBuf,
    pub args: Vec<String>,
    pub depth: usize,
    pub max_depth: usize,
    pub rand_state: u64,
    pub module_cache: HashMap<(PathBuf, String), Rc<BTreeMap<String, Value>>>,
}

impl Interp {
    pub fn new(args: Vec<String>, dir: PathBuf, audit: bool) -> Self {
        let globals = Scope::new(None);
        crate::builtins::install_builtins(&globals);
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e3779b97f4a7c15)
            ^ 0x5deece66d;
        Interp {
            globals,
            caps: CapSet::none(),
            audit,
            dir,
            args,
            depth: 0,
            max_depth: 150,
            rand_state: seed | 1,
            module_cache: HashMap::new(),
        }
    }

    pub fn audit_log(&self, msg: &str) {
        if self.audit {
            eprintln!("[audit] {msg}");
        }
    }

    // ------------------------------------------------------------------
    // Program & statements
    // ------------------------------------------------------------------

    /// Run a top-level program. Capability declarations at the top level of
    /// the main script are trusted (the user chose to run this file).
    pub fn run_program(&mut self, stmts: &[Stmt]) -> Result<Value, RErr> {
        for s in stmts {
            if let StmtKind::Cap { cap, arg } = &s.kind {
                self.caps
                    .allow(cap, arg.as_deref())
                    .map_err(|m| RErr::new(m, Some(s.pos)))?;
            }
        }
        self.caps.audit_note();
        let env = self.globals.clone();
        match self.eval_stmts(stmts, &env) {
            Ok(v) => Ok(v),
            Err(Signal::Err(e)) => Err(e),
            Err(Signal::Return(v)) => Ok(v),
            Err(_) => Err(RErr::new("`break`/`continue` used outside of a loop", None)),
        }
    }

    fn eval_stmts(&mut self, stmts: &[Stmt], env: &Env) -> EvalResult {
        let mut last = Value::Nil;
        for s in stmts {
            last = self.eval_stmt(s, env)?;
        }
        Ok(last)
    }

    fn eval_block(&mut self, stmts: &[Stmt], env: &Env) -> EvalResult {
        let child = Scope::new(Some(env.clone()));
        self.eval_stmts(stmts, &child)
    }

    fn eval_stmt(&mut self, stmt: &Stmt, env: &Env) -> EvalResult {
        match &stmt.kind {
            StmtKind::Cap { .. } => Ok(Value::Nil),
            StmtKind::Use { path, alias, grant } => {
                self.eval_stmt_use(path, alias.as_deref(), grant, env, stmt.pos)
            }
            StmtKind::Fn {
                name, params, body, ..
            } => {
                let closure = Closure {
                    name: name.clone(),
                    params: params.clone(),
                    body: body.clone(),
                    env: env.clone(),
                    caps: self.caps.clone(),
                };
                env_define(env, name, Value::Fn(Rc::new(closure)), false);
                Ok(Value::Nil)
            }
            StmtKind::Let {
                pat, init, mutable, ..
            } => self.eval_stmt_let(pat, init, *mutable, env, stmt.pos),
            StmtKind::Struct { .. } | StmtKind::TypeAlias { .. } => Ok(Value::Nil),
            StmtKind::Enum { name, variants, .. } => {
                let def = EnumDef {
                    name: name.clone(),
                    variants: variants.iter().map(|(n, ts)| (n.clone(), ts.len())).collect(),
                };
                env_define(env, name, Value::EnumType(Rc::new(def)), false);
                Ok(Value::Nil)
            }
            StmtKind::While { cond, body } => self.eval_stmt_while(cond, body, env, stmt.pos),
            StmtKind::For { pat, iter, body } => {
                self.eval_stmt_for(pat, iter, body, env, stmt.pos)
            }
            StmtKind::Return(e) => {
                let v = match e {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                Err(Signal::Return(v))
            }
            StmtKind::Break => Err(Signal::Break),
            StmtKind::Continue => Err(Signal::Continue),
            StmtKind::Expr(e) => self.eval(e, env),
        }
    }

    #[inline(never)]
    fn eval_stmt_use(
        &mut self,
        path: &str,
        alias: Option<&str>,
        grant: &[String],
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let mut g = CapSet::none();
        for c in grant {
            g.allow(c, None)
                .map_err(|m| Signal::Err(RErr::new(m, Some(pos))))?;
        }
        let module = self.load_module(path, &g, pos)?;
        let name = alias
            .map(|a| a.to_string())
            .unwrap_or_else(|| default_alias(path));
        env_define(env, &name, module, false);
        Ok(Value::Nil)
    }

    #[inline(never)]
    fn eval_stmt_let(
        &mut self,
        pat: &Pattern,
        init: &Expr,
        mutable: bool,
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let v = self.eval(init, env)?;
        let mut binds = Vec::new();
        if !self.match_pattern(pat, &v, &mut binds) {
            return rt(
                format!(
                    "pattern does not match value `{}` in let binding",
                    v.display(0)
                ),
                pos,
            );
        }
        for (name, val, m) in binds {
            env_define(env, &name, val, mutable || m);
        }
        Ok(Value::Nil)
    }

    #[inline(never)]
    fn eval_stmt_while(&mut self, cond: &Expr, body: &[Stmt], env: &Env, pos: Pos) -> EvalResult {
        loop {
            let c = self.eval(cond, env)?;
            match c {
                Value::Bool(true) => {}
                Value::Bool(false) => break,
                other => {
                    return rt(
                        format!(
                            "condition of `while` must be bool, got {}",
                            other.type_name()
                        ),
                        pos,
                    )
                }
            }
            match self.eval_block(body, env) {
                Ok(_) => {}
                Err(Signal::Break) => break,
                Err(Signal::Continue) => continue,
                Err(other) => return Err(other),
            }
        }
        Ok(Value::Nil)
    }

    #[inline(never)]
    fn eval_stmt_for(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        body: &[Stmt],
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let it = self.eval(iter, env)?;
        let items = iter_values(&it).ok_or_else(|| {
            Signal::Err(RErr::new(
                format!("cannot iterate over value of type {}", it.type_name()),
                Some(pos),
            ))
        })?;
        for item in items {
            let iter_env = Scope::new(Some(env.clone()));
            let mut binds = Vec::new();
            if !self.match_pattern(pat, &item, &mut binds) {
                return rt(
                    format!("pattern does not match element `{}`", item.display(0)),
                    pos,
                );
            }
            for (name, val, m) in binds {
                env_define(&iter_env, &name, val, m);
            }
            match self.eval_stmts(body, &iter_env) {
                Ok(_) => {}
                Err(Signal::Break) => break,
                Err(Signal::Continue) => continue,
                Err(other) => return Err(other),
            }
        }
        Ok(Value::Nil)
    }

    // ------------------------------------------------------------------
    // Modules
    // ------------------------------------------------------------------

    fn load_module(&mut self, rel_path: &str, grant: &CapSet, pos: Pos) -> Result<Value, Signal> {
        let full = self.dir.join(rel_path);
        let canon = std::fs::canonicalize(&full).map_err(|e| {
            Signal::Err(RErr::new(
                format!("cannot load module `{rel_path}`: {e}"),
                Some(pos),
            ))
        })?;
        let key = (canon.clone(), caps_key(grant));
        if let Some(cached) = self.module_cache.get(&key) {
            return Ok(Value::Namespace(cached.clone()));
        }
        let src = std::fs::read_to_string(&canon).map_err(|e| {
            Signal::Err(RErr::new(
                format!("cannot read module `{rel_path}`: {e}"),
                Some(pos),
            ))
        })?;
        let stmts = parse(&src).map_err(|e| {
            Signal::Err(RErr::new(
                format!("parse error in module `{rel_path}`: {}", e.msg),
                Some(e.pos),
            ))
        })?;

        // 1. Capabilities the module asks for.
        let mut decl = CapSet::none();
        for s in &stmts {
            if let StmtKind::Cap { cap, arg } = &s.kind {
                decl.allow(cap, arg.as_deref())
                    .map_err(|m| Signal::Err(RErr::new(m, Some(s.pos))))?;
            }
        }
        // 2. Least privilege: the module only gets what both it declares and the host grants.
        for cap in ["fs.read", "fs.write", "env", "time", "rand", "secret.reveal"] {
            if decl.allows_cap(cap) && !grant.allows_cap(cap) {
                return Err(Signal::Err(RErr::new(
                    format!(
                        "module `{rel_path}` declares capability `{cap}` which the host did not grant. Add it to `granting (...)` in the `use` statement"
                    ),
                    Some(pos),
                )));
            }
        }
        let effective = decl.intersect(grant);

        // 3. Evaluate module body under the effective capabilities.
        let menv = Scope::new(Some(self.globals.clone()));
        let old_caps = std::mem::replace(&mut self.caps, effective);
        let old_dir = std::mem::replace(
            &mut self.dir,
            canon.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(".")),
        );
        let res = self.eval_stmts(&stmts, &menv);
        self.caps = old_caps;
        self.dir = old_dir;
        match res {
            Ok(_) => {}
            Err(Signal::Err(mut e)) => {
                e.trace.push(format!("while loading module `{rel_path}`"));
                return Err(Signal::Err(e));
            }
            Err(_) => {
                return Err(Signal::Err(RErr::new(
                    format!("`return`/`break`/`continue` used outside of a function in module `{rel_path}`"),
                    Some(pos),
                )))
            }
        }

        // 4. Collect public exports.
        let mut exports = BTreeMap::new();
        for s in &stmts {
            match &s.kind {
                StmtKind::Fn { name, public: true, .. } => {
                    if let Some(v) = env_get(&menv, name) {
                        exports.insert(name.clone(), v);
                    }
                }
                StmtKind::Let {
                    pat,
                    public: true,
                    ..
                } => {
                    for (name, _) in pat.bindings() {
                        if let Some(v) = env_get(&menv, &name) {
                            exports.insert(name, v);
                        }
                    }
                }
                StmtKind::Enum {
                    name, public: true, ..
                } => {
                    if let Some(v) = env_get(&menv, name) {
                        exports.insert(name.clone(), v);
                    }
                }
                _ => {}
            }
        }
        let rc = Rc::new(exports);
        self.module_cache.insert(key, rc.clone());
        Ok(Value::Namespace(rc))
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    /// Thin dispatcher: each group of expression kinds lives in its own
    /// `#[inline(never)]` helper so a single recursion level keeps only a small
    /// stack frame (important for deep recursion in debug builds).
    pub fn eval(&mut self, expr: &Expr, env: &Env) -> EvalResult {
        let pos = expr.pos;
        match &expr.kind {
            ExprKind::Nil => Ok(Value::Nil),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Int(n) => Ok(Value::Int(*n)),
            ExprKind::Float(f) => Ok(Value::Float(*f)),
            ExprKind::Ident(name) => match env_get(env, name) {
                Some(v) => Ok(v),
                None => rt(format!("undefined variable `{name}`"), pos),
            },
            ExprKind::Str(parts) => self.eval_str(parts, env),
            ExprKind::List(_) | ExprKind::Tuple(_) | ExprKind::Map(_) => {
                self.eval_collection(&expr.kind, env, pos)
            }
            ExprKind::Unary(op, inner) => self.eval_unary(*op, inner, env, pos),
            ExprKind::Binary(op, l, r) => self.eval_binary(*op, l, r, env, pos),
            ExprKind::Pipe(lhs, rhs) => {
                let v = self.eval(lhs, env)?;
                self.eval_pipe_target(rhs, v, env)
            }
            ExprKind::Assign(target, op, value) => self.eval_assign(target, *op, value, env, pos),
            ExprKind::Call(callee, args) => self.eval_call(callee, args, env, pos),
            ExprKind::Member(obj, name) => self.eval_member(obj, name, env, pos),
            ExprKind::Index(obj, idx) => self.eval_index(obj, idx, env, pos),
            ExprKind::As(e, ty) => {
                let v = self.eval(e, env)?;
                cast_value(&v, ty, pos)
            }
            ExprKind::Lambda(params, body) => self.eval_lambda(params, body, env, pos),
            ExprKind::Block(stmts) => self.eval_block(stmts, env),
            ExprKind::If { cond, then, else_ } => self.eval_if(cond, then, else_, env, pos),
            ExprKind::Match { subject, arms } => self.eval_match(subject, arms, env, pos),
            ExprKind::Try(e) => self.eval_try(e, env, pos),
            ExprKind::Coalesce(l, r) => self.eval_coalesce(l, r, env),
            ExprKind::Range {
                start,
                end,
                inclusive,
            } => self.eval_range(start.as_deref(), end.as_deref(), *inclusive, env, pos),
            ExprKind::StructLit { name, fields } => self.eval_struct_lit(name, fields, env),
        }
    }

    #[inline(never)]
    fn eval_str(&mut self, parts: &[StrSeg], env: &Env) -> EvalResult {
        let mut s = String::new();
        for p in parts {
            match p {
                StrSeg::Text(t) => s.push_str(t),
                StrSeg::Expr(e) => {
                    let v = self.eval(e, env)?;
                    s.push_str(&v.to_print());
                }
            }
        }
        Ok(Value::str(s))
    }

    #[inline(never)]
    fn eval_collection(&mut self, kind: &ExprKind, env: &Env, pos: Pos) -> EvalResult {
        match kind {
            ExprKind::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval(it, env)?);
                }
                Ok(Value::list(out))
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval(it, env)?);
                }
                Ok(Value::Tuple(Rc::new(out)))
            }
            ExprKind::Map(entries) => {
                let mut m = BTreeMap::new();
                for (k, v) in entries {
                    let kv = self.eval(k, env)?;
                    let vv = self.eval(v, env)?;
                    let key = match kv {
                        Value::Str(s) => s.to_string(),
                        Value::Int(n) => n.to_string(),
                        other => {
                            return rt(
                                format!(
                                    "map keys must be str or int, got {}",
                                    other.type_name()
                                ),
                                pos,
                            )
                        }
                    };
                    m.insert(key, vv);
                }
                Ok(Value::Map(Rc::new(m)))
            }
            _ => unreachable!(),
        }
    }

    #[inline(never)]
    fn eval_unary(&mut self, op: UnOp, inner: &Expr, env: &Env, pos: Pos) -> EvalResult {
        let v = self.eval(inner, env)?;
        match (op, &v) {
            (UnOp::Neg, Value::Int(n)) => Ok(Value::Int(-n)),
            (UnOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnOp::Neg, other) => rt(
                format!("cannot negate value of type {}", other.type_name()),
                pos,
            ),
            (UnOp::Not, other) => rt(
                format!("`!` expects bool, got {}", other.type_name()),
                pos,
            ),
        }
    }

    #[inline(never)]
    fn eval_call(&mut self, callee: &Expr, args: &[Expr], env: &Env, pos: Pos) -> EvalResult {
        if let ExprKind::Member(obj_expr, name) = &callee.kind {
            let obj = self.eval(obj_expr, env)?;
            let mut argv = Vec::with_capacity(args.len());
            for a in args {
                argv.push(self.eval(a, env)?);
            }
            return self.call_method(obj, name, argv, pos);
        }
        let f = self.eval(callee, env)?;
        let mut argv = Vec::with_capacity(args.len());
        for a in args {
            argv.push(self.eval(a, env)?);
        }
        self.call_value(&f, argv, pos)
    }

    #[inline(never)]
    fn eval_member(&mut self, obj_expr: &Expr, name: &str, env: &Env, pos: Pos) -> EvalResult {
        let obj = self.eval(obj_expr, env)?;
        match member_lookup(&obj, name) {
            Some(v) => Ok(v),
            None => {
                // UFCS: `x.f` without call resolves to the global function `f`.
                if let Some(f) = env_get(env, name) {
                    return Ok(f);
                }
                rt(
                    format!("no member `{name}` on value of type {}", obj.type_name()),
                    pos,
                )
            }
        }
    }

    #[inline(never)]
    fn eval_index(&mut self, obj_expr: &Expr, idx_expr: &Expr, env: &Env, pos: Pos) -> EvalResult {
        let obj = self.eval(obj_expr, env)?;
        let idx = self.eval(idx_expr, env)?;
        index_value(&obj, &idx, pos)
    }

    #[inline(never)]
    fn eval_lambda(&mut self, params: &[Param], body: &Expr, env: &Env, pos: Pos) -> EvalResult {
        let closure = Closure {
            name: "<lambda>".into(),
            params: params.to_vec(),
            body: vec![Stmt {
                kind: StmtKind::Expr(body.clone()),
                pos,
            }],
            env: env.clone(),
            caps: self.caps.clone(),
        };
        Ok(Value::Fn(Rc::new(closure)))
    }

    #[inline(never)]
    fn eval_if(
        &mut self,
        cond: &Expr,
        then: &[Stmt],
        else_: &Option<Box<Expr>>,
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let c = self.eval(cond, env)?;
        match c {
            Value::Bool(true) => self.eval_block(then, env),
            Value::Bool(false) => match else_ {
                Some(e) => self.eval(e, env),
                None => Ok(Value::Nil),
            },
            other => rt(
                format!("condition of `if` must be bool, got {}", other.type_name()),
                pos,
            ),
        }
    }

    #[inline(never)]
    fn eval_try(&mut self, e: &Expr, env: &Env, pos: Pos) -> EvalResult {
        let v = self.eval(e, env)?;
        match v {
            Value::Res(Ok(inner)) => Ok((*inner).clone()),
            Value::Res(Err(err)) => Err(Signal::Return(Value::Res(Err(err)))),
            Value::Option(Some(inner)) => Ok((*inner).clone()),
            Value::Option(None) => Err(Signal::Return(Value::Option(None))),
            other => rt(
                format!("`?` expects a Result or Option, got {}", other.type_name()),
                pos,
            ),
        }
    }

    #[inline(never)]
    fn eval_coalesce(&mut self, l: &Expr, r: &Expr, env: &Env) -> EvalResult {
        let lv = self.eval(l, env)?;
        match lv {
            Value::Nil | Value::Option(None) | Value::Res(Err(_)) => self.eval(r, env),
            Value::Option(Some(v)) => Ok((*v).clone()),
            Value::Res(Ok(v)) => Ok((*v).clone()),
            other => Ok(other),
        }
    }

    #[inline(never)]
    fn eval_assign(
        &mut self,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let name = match &target.kind {
            ExprKind::Ident(n) => n.clone(),
            _ => return rt("invalid assignment target", pos),
        };
        let newv = if op == AssignOp::Set {
            self.eval(value, env)?
        } else {
            let cur = match env_get(env, &name) {
                Some(v) => v,
                None => return rt(format!("undefined variable `{name}`"), pos),
            };
            let rhs = self.eval(value, env)?;
            let bop = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Mod => BinOp::Mod,
                AssignOp::Set => unreachable!(),
            };
            apply_binop(bop, cur, rhs, pos)?
        };
        env_assign(env, &name, newv).map_err(|m| Signal::Err(RErr::new(m, Some(pos))))?;
        Ok(Value::Nil)
    }

    #[inline(never)]
    fn eval_match(
        &mut self,
        subject: &Expr,
        arms: &[Arm],
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let v = self.eval(subject, env)?;
        for arm in arms {
            let arm_env = Scope::new(Some(env.clone()));
            let mut binds = Vec::new();
            if !self.match_pattern(&arm.pat, &v, &mut binds) {
                continue;
            }
            for (name, val, m) in binds {
                env_define(&arm_env, &name, val, m);
            }
            if let Some(g) = &arm.guard {
                let gv = self.eval(g, &arm_env)?;
                match gv {
                    Value::Bool(true) => {}
                    Value::Bool(false) => continue,
                    other => {
                        return rt(
                            format!("match guard must be bool, got {}", other.type_name()),
                            arm.pos,
                        )
                    }
                }
            }
            return self.eval(&arm.body, &arm_env);
        }
        rt(
            format!("no match arm matched value `{}`", v.display(0)),
            pos,
        )
    }

    #[inline(never)]
    fn eval_range(
        &mut self,
        start: Option<&Expr>,
        end: Option<&Expr>,
        inclusive: bool,
        env: &Env,
        pos: Pos,
    ) -> EvalResult {
        let s = match start {
            Some(e) => self.eval(e, env)?,
            None => Value::Int(0),
        };
        let e = match end {
            Some(e) => self.eval(e, env)?,
            None => return rt("open-ended ranges are not supported", pos),
        };
        let (a, b) = match (s, e) {
            (Value::Int(a), Value::Int(b)) => (a, b),
            (sa, sb) => {
                return rt(
                    format!(
                        "range bounds must be int, got {} and {}",
                        sa.type_name(),
                        sb.type_name()
                    ),
                    pos,
                )
            }
        };
        let stop = if inclusive { b + 1 } else { b };
        if stop - a > 10_000_000 {
            return rt("range is too large (limit 10,000,000 elements)", pos);
        }
        let mut out = Vec::new();
        let mut i = a;
        while i < stop {
            out.push(Value::Int(i));
            i += 1;
        }
        Ok(Value::list(out))
    }

    #[inline(never)]
    fn eval_struct_lit(&mut self, name: &str, fields: &[(String, Expr)], env: &Env) -> EvalResult {
        let mut f = BTreeMap::new();
        for (k, e) in fields {
            let v = self.eval(e, env)?;
            f.insert(k.clone(), v);
        }
        Ok(Value::Struct(Rc::new(StructObj {
            name: name.to_string(),
            fields: f,
        })))
    }

    #[inline(never)]
    fn eval_pipe_target(&mut self, rhs: &Expr, piped: Value, env: &Env) -> EvalResult {
        let pos = rhs.pos;
        match &rhs.kind {
            ExprKind::Call(callee, args) => {
                let mut argv = Vec::with_capacity(args.len() + 1);
                argv.push(piped);
                for a in args {
                    argv.push(self.eval(a, env)?);
                }
                if let ExprKind::Member(obj_expr, name) = &callee.kind {
                    let obj = self.eval(obj_expr, env)?;
                    return self.call_method(obj, name, argv, pos);
                }
                let f = self.eval(callee, env)?;
                self.call_value(&f, argv, pos)
            }
            ExprKind::Ident(name) => {
                let f = match env_get(env, name) {
                    Some(v) => v,
                    None => return rt(format!("undefined function `{name}`"), pos),
                };
                self.call_value(&f, vec![piped], pos)
            }
            ExprKind::Member(obj_expr, name) => {
                let obj = self.eval(obj_expr, env)?;
                self.call_method(obj, name, vec![piped], pos)
            }
            _ => {
                let f = self.eval(rhs, env)?;
                self.call_value(&f, vec![piped], pos)
            }
        }
    }

    fn eval_binary(&mut self, op: BinOp, l: &Expr, r: &Expr, env: &Env, pos: Pos) -> EvalResult {
        // short-circuit logical operators
        if op == BinOp::And || op == BinOp::Or {
            let lv = self.eval(l, env)?;
            let lb = match lv {
                Value::Bool(b) => b,
                other => {
                    return rt(
                        format!(
                            "logical operator expects bool, got {}",
                            other.type_name()
                        ),
                        pos,
                    )
                }
            };
            if op == BinOp::And && !lb {
                return Ok(Value::Bool(false));
            }
            if op == BinOp::Or && lb {
                return Ok(Value::Bool(true));
            }
            let rv = self.eval(r, env)?;
            return match rv {
                Value::Bool(b) => Ok(Value::Bool(b)),
                other => rt(
                    format!(
                        "logical operator expects bool, got {}",
                        other.type_name()
                    ),
                    pos,
                ),
            };
        }
        let lv = self.eval(l, env)?;
        let rv = self.eval(r, env)?;
        apply_binop(op, lv, rv, pos)
    }

    // ------------------------------------------------------------------
    // Calls
    // ------------------------------------------------------------------

    pub fn call_method(&mut self, obj: Value, name: &str, args: Vec<Value>, pos: Pos) -> EvalResult {
        // 1. Built-in containers / modules provide members.
        match &obj {
            Value::Map(m) => {
                if let Some(v) = m.get(name) {
                    if is_callable(v) {
                        return self.call_value(&v.clone(), args, pos);
                    }
                    if args.is_empty() {
                        return Ok(v.clone());
                    }
                    return rt(format!("`{name}` is not a function"), pos);
                }
            }
            Value::Struct(s) => {
                if let Some(v) = s.fields.get(name) {
                    if is_callable(v) {
                        return self.call_value(&v.clone(), args, pos);
                    }
                    if args.is_empty() {
                        return Ok(v.clone());
                    }
                    return rt(format!("field `{name}` is not a function"), pos);
                }
            }
            Value::Namespace(ns) => {
                if let Some(v) = ns.get(name) {
                    if is_callable(v) {
                        return self.call_value(&v.clone(), args, pos);
                    }
                    if args.is_empty() {
                        return Ok(v.clone());
                    }
                    return rt(format!("`{name}` is not a function"), pos);
                }
                return rt(format!("module has no member `{name}`"), pos);
            }
            Value::EnumType(def) => {
                if let Some((_, arity)) = def.variants.iter().find(|(n, _)| n == name) {
                    if args.len() != *arity {
                        return rt(
                            format!(
                                "variant `{}::{name}` expects {arity} argument(s), got {}",
                                def.name,
                                args.len()
                            ),
                            pos,
                        );
                    }
                    return Ok(Value::Enum(Rc::new(EnumObj {
                        enum_name: def.name.clone(),
                        variant: name.to_string(),
                        args,
                    })));
                }
                return rt(
                    format!("enum `{}` has no variant `{name}`", def.name),
                    pos,
                );
            }
            _ => {}
        }
        // 2. UFCS: `x.f(a, b)` == `f(x, a, b)`
        if let Some(f) = env_get(&self.globals, name) {
            let mut full = Vec::with_capacity(args.len() + 1);
            full.push(obj);
            full.extend(args);
            return self.call_value(&f, full, pos);
        }
        rt(
            format!(
                "no method `{name}` on value of type {}",
                obj.type_name()
            ),
            pos,
        )
    }

    pub fn call_value(&mut self, callee: &Value, args: Vec<Value>, pos: Pos) -> EvalResult {
        match callee {
            Value::Fn(c) => self.call_closure(&c.clone(), args, pos),
            Value::Builtin(name) => {
                crate::builtins::call_builtin(self, name, args, pos)
            }
            Value::EnumCtor(def, variant) => {
                let arity = def
                    .variants
                    .iter()
                    .find(|(n, _)| n == variant)
                    .map(|(_, a)| *a)
                    .unwrap_or(0);
                if args.len() != arity {
                    return rt(
                        format!(
                            "variant `{}::{variant}` expects {arity} argument(s), got {}",
                            def.name,
                            args.len()
                        ),
                        pos,
                    );
                }
                Ok(Value::Enum(Rc::new(EnumObj {
                    enum_name: def.name.clone(),
                    variant: variant.clone(),
                    args,
                })))
            }
            other => rt(
                format!("cannot call a value of type {}", other.type_name()),
                pos,
            ),
        }
    }

    pub fn call_closure(&mut self, c: &Closure, args: Vec<Value>, pos: Pos) -> EvalResult {
        if self.depth >= self.max_depth {
            return rt(
                format!(
                    "stack overflow: recursion is too deep (limit {} calls)",
                    self.max_depth
                ),
                pos,
            );
        }
        self.depth += 1;
        let result = self.call_closure_inner(c, args, pos);
        self.depth -= 1;
        match result {
            Err(Signal::Err(mut e)) => {
                e.trace.push(format!("in {} ({}:{})", c.name, pos.line, pos.col));
                Err(Signal::Err(e))
            }
            other => other,
        }
    }

    fn call_closure_inner(&mut self, c: &Closure, args: Vec<Value>, pos: Pos) -> EvalResult {
        let call_env = Scope::new(Some(c.env.clone()));
        let total = c.params.len();
        if args.len() > total {
            return rt(
                format!(
                    "{} expects at most {total} argument(s), got {}",
                    c.name,
                    args.len()
                ),
                pos,
            );
        }
        let old_caps = std::mem::replace(&mut self.caps, c.caps.clone());
        let mut argv = args;
        // fill defaults (evaluated in the closure's captured environment)
        let needed = c
            .params
            .iter()
            .filter(|p| p.default.is_none())
            .count();
        if argv.len() < needed {
            self.caps = old_caps;
            return rt(
                format!(
                    "{} expects at least {needed} argument(s), got {}",
                    c.name,
                    argv.len()
                ),
                pos,
            );
        }
        for (i, p) in c.params.iter().enumerate() {
            let v = if i < argv.len() {
                argv[i].clone()
            } else {
                match &p.default {
                    Some(d) => match self.eval(d, &c.env) {
                        Ok(v) => v,
                        Err(e) => {
                            self.caps = old_caps;
                            return Err(e);
                        }
                    },
                    None => {
                        self.caps = old_caps;
                        return rt(format!("missing argument `{}`", p.name), pos);
                    }
                }
            };
            env_define(&call_env, &p.name, v, false);
        }
        argv.clear();
        let res = self.eval_stmts(&c.body, &call_env);
        self.caps = old_caps;
        match res {
            Ok(v) => Ok(v),
            Err(Signal::Return(v)) => Ok(v),
            Err(Signal::Break) | Err(Signal::Continue) => {
                rt("`break`/`continue` used outside of a loop", pos)
            }
            Err(e) => Err(e),
        }
    }

    // ------------------------------------------------------------------
    // Pattern matching
    // ------------------------------------------------------------------

    pub fn match_pattern(&self, pat: &Pattern, val: &Value, out: &mut Vec<(String, Value, bool)>) -> bool {
        match pat {
            Pattern::Wild => true,
            Pattern::Bind(name, m) => {
                out.push((name.clone(), val.clone(), *m));
                true
            }
            Pattern::Lit(l) => match (l, val) {
                (LitVal::Int(a), Value::Int(b)) => a == b,
                (LitVal::Float(a), Value::Float(b)) => a == b,
                (LitVal::Int(a), Value::Float(b)) => *a as f64 == *b,
                (LitVal::Str(a), Value::Str(b)) => a.as_str() == &**b,
                (LitVal::Bool(a), Value::Bool(b)) => a == b,
                (LitVal::Nil, Value::Nil) => true,
                _ => false,
            },
            Pattern::List(ps, rest) => {
                let Value::List(items) = val else {
                    return false;
                };
                if rest.is_none() && items.len() != ps.len() {
                    return false;
                }
                if items.len() < ps.len() {
                    return false;
                }
                for (p, v) in ps.iter().zip(items.iter()) {
                    if !self.match_pattern(p, v, out) {
                        return false;
                    }
                }
                if let Some(r) = rest {
                    let tail = items[ps.len()..].to_vec();
                    if !self.match_pattern(r, &Value::list(tail), out) {
                        return false;
                    }
                }
                true
            }
            Pattern::Tuple(ps) => {
                let Value::Tuple(items) = val else {
                    return false;
                };
                if items.len() != ps.len() {
                    return false;
                }
                for (p, v) in ps.iter().zip(items.iter()) {
                    if !self.match_pattern(p, v, out) {
                        return false;
                    }
                }
                true
            }
            Pattern::Some(p) => match val {
                Value::Option(Some(v)) => self.match_pattern(p, v, out),
                _ => false,
            },
            Pattern::NonePat => matches!(val, Value::Option(None)),
            Pattern::OkPat(p) => match val {
                Value::Res(Ok(v)) => self.match_pattern(p, v, out),
                _ => false,
            },
            Pattern::ErrPat(p) => match val {
                Value::Res(Err(v)) => self.match_pattern(p, v, out),
                _ => false,
            },
            Pattern::Variant {
                enum_name,
                name,
                args,
            } => {
                let Value::Enum(e) = val else {
                    return false;
                };
                if let Some(en) = enum_name {
                    if &e.enum_name != en {
                        return false;
                    }
                }
                if &e.variant != name || e.args.len() != args.len() {
                    return false;
                }
                for (p, v) in args.iter().zip(e.args.iter()) {
                    if !self.match_pattern(p, v, out) {
                        return false;
                    }
                }
                true
            }
            Pattern::Struct { name, fields, rest } => {
                let Value::Struct(s) = val else {
                    return false;
                };
                if &s.name != name {
                    return false;
                }
                if !rest && s.fields.len() != fields.len() {
                    // allow matching a subset only when `..` is given
                    if fields.iter().any(|(f, _)| !s.fields.contains_key(f)) {
                        return false;
                    }
                }
                for (fname, fpat) in fields {
                    let Some(fv) = s.fields.get(fname) else {
                        return false;
                    };
                    if !self.match_pattern(fpat, fv, out) {
                        return false;
                    }
                }
                true
            }
            Pattern::Or(alts) => {
                for alt in alts {
                    let mut tmp = Vec::new();
                    if self.match_pattern(alt, val, &mut tmp) {
                        out.extend(tmp);
                        return true;
                    }
                }
                false
            }
        }
    }
}

// ------------------------------------------------------------------
// free helpers
// ------------------------------------------------------------------

fn is_callable(v: &Value) -> bool {
    matches!(v, Value::Fn(_) | Value::Builtin(_) | Value::EnumCtor(..))
}

pub fn member_lookup(obj: &Value, name: &str) -> Option<Value> {
    match obj {
        Value::Map(m) => m.get(name).cloned(),
        Value::Struct(s) => s.fields.get(name).cloned(),
        Value::Namespace(ns) => ns.get(name).cloned(),
        Value::EnumType(def) => def.variants.iter().find(|(n, _)| n == name).map(|(n, arity)| {
            if *arity == 0 {
                Value::Enum(Rc::new(EnumObj {
                    enum_name: def.name.clone(),
                    variant: n.clone(),
                    args: Vec::new(),
                }))
            } else {
                Value::EnumCtor(def.clone(), n.clone())
            }
        }),
        _ => None,
    }
}

fn iter_values(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(items) => Some((**items).clone()),
        Value::Tuple(items) => Some((**items).clone()),
        Value::Str(s) => Some(s.chars().map(|c| Value::str(c.to_string())).collect()),
        Value::Map(m) => Some(
            m.iter()
                .map(|(k, v)| Value::Tuple(Rc::new(vec![Value::str(k.clone()), v.clone()])))
                .collect(),
        ),
        _ => None,
    }
}

pub fn index_value(obj: &Value, idx: &Value, pos: Pos) -> EvalResult {
    match (obj, idx) {
        (Value::List(items), Value::Int(i)) => {
            let n = items.len() as i64;
            let k = if *i < 0 { n + i } else { *i };
            if k < 0 || k >= n {
                return rt(
                    format!("index {i} out of bounds (length {n})"),
                    pos,
                );
            }
            Ok(items[k as usize].clone())
        }
        (Value::Tuple(items), Value::Int(i)) => {
            let n = items.len() as i64;
            let k = if *i < 0 { n + i } else { *i };
            if k < 0 || k >= n {
                return rt(format!("index {i} out of bounds (length {n})"), pos);
            }
            Ok(items[k as usize].clone())
        }
        (Value::Str(s), Value::Int(i)) => {
            let chars: Vec<char> = s.chars().collect();
            let n = chars.len() as i64;
            let k = if *i < 0 { n + i } else { *i };
            if k < 0 || k >= n {
                return rt(format!("index {i} out of bounds (length {n})"), pos);
            }
            Ok(Value::str(chars[k as usize].to_string()))
        }
        (Value::Map(m), Value::Str(k)) => match m.get(k.as_ref()) {
            Some(v) => Ok(v.clone()),
            None => rt(format!("key `{k}` not found in map"), pos),
        },
        (Value::Map(m), Value::Int(k)) => {
            let ks = k.to_string();
            match m.get(&ks) {
                Some(v) => Ok(v.clone()),
                None => rt(format!("key `{ks}` not found in map"), pos),
            }
        }
        (Value::Secret(_), _) | (_, Value::Secret(_)) => rt(
            "cannot index or use a Secret as an index; call reveal() first (requires cap secret.reveal)",
            pos,
        ),
        (o, i) => rt(
            format!(
                "cannot index {} with {}",
                o.type_name(),
                i.type_name()
            ),
            pos,
        ),
    }
}

fn cast_value(v: &Value, ty: &Type, pos: Pos) -> EvalResult {
    match (ty, v) {
        (Type::Int, Value::Int(n)) => Ok(Value::Int(*n)),
        (Type::Int, Value::Float(f)) => Ok(Value::Int(*f as i64)),
        (Type::Int, Value::Bool(b)) => Ok(Value::Int(if *b { 1 } else { 0 })),
        (Type::Int, Value::Str(s)) => match s.trim().parse::<i64>() {
            Ok(n) => Ok(Value::Int(n)),
            Err(_) => rt(format!("cannot cast `{s}` to int"), pos),
        },
        (Type::Float, Value::Float(f)) => Ok(Value::Float(*f)),
        (Type::Float, Value::Int(n)) => Ok(Value::Float(*n as f64)),
        (Type::Float, Value::Str(s)) => match s.trim().parse::<f64>() {
            Ok(f) => Ok(Value::Float(f)),
            Err(_) => rt(format!("cannot cast `{s}` to float"), pos),
        },
        (Type::Str, other) => Ok(Value::str(other.to_print())),
        (Type::Bool, Value::Bool(b)) => Ok(Value::Bool(*b)),
        (Type::Bool, Value::Int(n)) => Ok(Value::Bool(*n != 0)),
        _ => rt(
            format!("cannot cast {} to {}", v.type_name(), ty.display()),
            pos,
        ),
    }
}

pub fn apply_binop(op: BinOp, l: Value, r: Value, pos: Pos) -> EvalResult {
    if matches!(l, Value::Secret(_)) || matches!(r, Value::Secret(_)) {
        return rt(
            "cannot operate on a Secret; call reveal() first (requires cap secret.reveal)",
            pos,
        );
    }
    match op {
        BinOp::Add => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_add(b))),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f64 + b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + b as f64)),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
            (Value::Str(a), Value::Str(b)) => {
                let mut s = String::with_capacity(a.len() + b.len());
                s.push_str(&a);
                s.push_str(&b);
                Ok(Value::str(s))
            }
            (Value::List(a), Value::List(b)) => {
                let mut out = (*a).clone();
                out.extend(b.iter().cloned());
                Ok(Value::list(out))
            }
            (Value::Map(a), Value::Map(b)) => {
                let mut m = (*a).clone();
                for (k, v) in b.iter() {
                    m.insert(k.clone(), v.clone());
                }
                Ok(Value::Map(Rc::new(m)))
            }
            (a, b) => rt(
                format!("cannot add {} and {}", a.type_name(), b.type_name()),
                pos,
            ),
        },
        BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
            match (l, r) {
                (Value::Int(a), Value::Int(b)) => match op {
                    BinOp::Sub => Ok(Value::Int(a.wrapping_sub(b))),
                    BinOp::Mul => Ok(Value::Int(a.wrapping_mul(b))),
                    BinOp::Div => {
                        if b == 0 {
                            rt("division by zero", pos)
                        } else {
                            Ok(Value::Int(a / b))
                        }
                    }
                    BinOp::Mod => {
                        if b == 0 {
                            rt("modulo by zero", pos)
                        } else {
                            Ok(Value::Int(a % b))
                        }
                    }
                    BinOp::Pow => {
                        if b < 0 {
                            Ok(Value::Float((a as f64).powf(b as f64)))
                        } else if b > 63 {
                            rt("integer exponent too large (use float)", pos)
                        } else {
                            Ok(Value::Int(a.pow(b as u32)))
                        }
                    }
                    _ => unreachable!(),
                },
                (Value::Str(s), Value::Int(n)) if op == BinOp::Mul => {
                    if n < 0 {
                        return rt("cannot repeat a string a negative number of times", pos);
                    }
                    Ok(Value::str(s.repeat(n as usize)))
                }
                (a, b) => {
                    let (x, y) = match (num_pair(&a), num_pair(&b)) {
                        (Some(x), Some(y)) => (x, y),
                        _ => {
                            return rt(
                                format!(
                                    "cannot apply `{}` to {} and {}",
                                    op_symbol(op),
                                    a.type_name(),
                                    b.type_name()
                                ),
                                pos,
                            )
                        }
                    };
                    match op {
                        BinOp::Sub => Ok(Value::Float(x - y)),
                        BinOp::Mul => Ok(Value::Float(x * y)),
                        BinOp::Div => {
                            if y == 0.0 {
                                rt("division by zero", pos)
                            } else {
                                Ok(Value::Float(x / y))
                            }
                        }
                        BinOp::Mod => {
                            if y == 0.0 {
                                rt("modulo by zero", pos)
                            } else {
                                Ok(Value::Float(x % y))
                            }
                        }
                        BinOp::Pow => Ok(Value::Float(x.powf(y))),
                        _ => unreachable!(),
                    }
                }
            }
        }
        BinOp::Eq | BinOp::Ne => match l.deep_eq(&r) {
            Some(b) => Ok(Value::Bool(if op == BinOp::Eq { b } else { !b })),
            None => rt(
                format!(
                    "values of type {} cannot be compared for equality",
                    l.type_name()
                ),
                pos,
            ),
        },
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => match l.partial_cmp_val(&r) {
            Some(ord) => {
                let b = match op {
                    BinOp::Lt => ord.is_lt(),
                    BinOp::Le => ord.is_le(),
                    BinOp::Gt => ord.is_gt(),
                    BinOp::Ge => ord.is_ge(),
                    _ => unreachable!(),
                };
                Ok(Value::Bool(b))
            }
            None => rt(
                format!(
                    "cannot order {} and {}",
                    l.type_name(),
                    r.type_name()
                ),
                pos,
            ),
        },
        BinOp::And | BinOp::Or => rt("internal error: logical op not short-circuited", pos),
    }
}

fn num_pair(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

pub fn op_symbol(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Pow => "**",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
    }
}

fn default_alias(path: &str) -> String {
    let stem = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module");
    let mut out: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if out.is_empty() || out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        out.insert(0, '_');
    }
    out
}

impl CapSet {
    pub fn audit_note(&self) {}
}
