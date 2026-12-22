//! Static checker: undefined names, arity, basic type checking, immutability
//! and — most importantly — compile-time capability verification.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::*;
use crate::builtins::{builtin_ret, spec, NAMESPACES};
use crate::caps::CapSet;
use crate::parser::parse;

#[derive(Debug, Clone)]
pub struct CheckError {
    pub msg: String,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct FnSig {
    pub params: Vec<Param>,
    pub ret: Option<Type>,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleInfo {
    pub values: HashMap<String, Option<Type>>,
    pub fns: HashMap<String, FnSig>,
    pub structs: HashMap<String, Vec<(String, Type)>>,
    pub enums: HashMap<String, Vec<(String, Vec<Type>)>>,
    pub types: HashMap<String, Type>,
}

#[derive(Debug, Clone)]
struct VarInfo {
    ty: Option<Type>,
    mutable: bool,
}

#[derive(Debug, Clone)]
struct FnCtx {
    ret: Option<Type>,
    name: String,
}

pub struct CheckReport {
    pub errors: Vec<CheckError>,
    pub caps: CapSet,
    pub module: ModuleInfo,
}

pub struct Checker {
    scopes: Vec<HashMap<String, VarInfo>>,
    globals: HashMap<String, VarInfo>,
    fns: HashMap<String, FnSig>,
    structs: HashMap<String, Vec<(String, Type)>>,
    enums: HashMap<String, Vec<(String, Vec<Type>)>>,
    types: HashMap<String, Type>,
    ns: HashMap<String, ModuleInfo>,
    caps: CapSet,
    errors: Vec<CheckError>,
    in_fn: Vec<FnCtx>,
    dir: PathBuf,
    module_cache: HashMap<(PathBuf, String), ModuleInfo>,
    module_stack: Vec<PathBuf>,
    pub_values: HashMap<String, Option<Type>>,
    pub_fns: HashMap<String, FnSig>,
    pub_structs: HashMap<String, Vec<(String, Type)>>,
    pub_enums: HashMap<String, Vec<(String, Vec<Type>)>>,
    pub_types: HashMap<String, Type>,
}

impl Checker {
    pub fn new(dir: &Path) -> Self {
        Checker {
            scopes: Vec::new(),
            globals: HashMap::new(),
            fns: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            types: HashMap::new(),
            ns: HashMap::new(),
            caps: CapSet::none(),
            errors: Vec::new(),
            in_fn: Vec::new(),
            dir: dir.to_path_buf(),
            module_cache: HashMap::new(),
            module_stack: Vec::new(),
            pub_values: HashMap::new(),
            pub_fns: HashMap::new(),
            pub_structs: HashMap::new(),
            pub_enums: HashMap::new(),
            pub_types: HashMap::new(),
        }
    }

    fn err(&mut self, msg: impl Into<String>, pos: Pos) {
        self.errors.push(CheckError {
            msg: msg.into(),
            pos,
        });
    }

    pub fn check(mut self, stmts: &[Stmt]) -> CheckReport {
        // top-level capabilities
        for s in stmts {
            if let StmtKind::Cap { cap, arg } = &s.kind {
                if let Err(m) = self.caps.allow(cap, arg.as_deref()) {
                    self.err(m, s.pos);
                }
            }
        }
        // pass 1: declarations (so forward references work)
        for s in stmts {
            match &s.kind {
                StmtKind::Fn {
                    name,
                    params,
                    ret,
                    public,
                    ..
                } => {
                    let sig = FnSig {
                        params: params.clone(),
                        ret: ret.clone(),
                    };
                    let fn_ty = Type::Fn(
                        params
                            .iter()
                            .map(|p| p.ty.clone().unwrap_or(Type::Any))
                            .collect(),
                        Box::new(ret.clone().unwrap_or(Type::Any)),
                    );
                    self.fns.insert(name.clone(), sig);
                    self.globals.insert(
                        name.clone(),
                        VarInfo {
                            ty: Some(fn_ty),
                            mutable: false,
                        },
                    );
                    if *public {
                        let sig = self.fns.get(name).cloned().unwrap();
                        self.module_pub_fns().insert(name.clone(), sig);
                    }
                }
                StmtKind::Struct {
                    name, fields, public,
                } => {
                    self.structs.insert(name.clone(), fields.clone());
                    self.globals.insert(
                        name.clone(),
                        VarInfo {
                            ty: Some(Type::Named(name.clone())),
                            mutable: false,
                        },
                    );
                    if *public {
                        self.module_pub_structs().insert(name.clone(), fields.clone());
                    }
                }
                StmtKind::Enum {
                    name, variants, public,
                } => {
                    self.enums.insert(name.clone(), variants.clone());
                    self.globals.insert(
                        name.clone(),
                        VarInfo {
                            ty: Some(Type::Named(name.clone())),
                            mutable: false,
                        },
                    );
                    if *public {
                        self.module_pub_enums().insert(name.clone(), variants.clone());
                    }
                }
                StmtKind::TypeAlias { name, ty, public } => {
                    self.types.insert(name.clone(), ty.clone());
                    self.globals.insert(
                        name.clone(),
                        VarInfo {
                            ty: None,
                            mutable: false,
                        },
                    );
                    if *public {
                        self.module_pub_types().insert(name.clone(), ty.clone());
                    }
                }
                _ => {}
            }
        }
        // pass 2: top-level statements in order; function bodies deferred
        let mut deferred: Vec<(String, Vec<Stmt>, Pos)> = Vec::new();
        for s in stmts {
            match &s.kind {
                StmtKind::Cap { .. } => {}
                StmtKind::Fn { name, body, .. } => deferred.push((name.clone(), body.clone(), s.pos)),
                StmtKind::Struct { .. } | StmtKind::Enum { .. } | StmtKind::TypeAlias { .. } => {}
                StmtKind::Use { .. } => self.check_stmt(s, true),
                _ => self.check_stmt(s, true),
            }
        }
        // pass 3: function bodies
        for (name, body, fn_pos) in deferred {
            let ret = self.fns.get(&name).and_then(|s| s.ret.clone());
            let params = self.fns.get(&name).map(|s| s.params.clone()).unwrap_or_default();
            self.in_fn.push(FnCtx {
                ret,
                name: name.clone(),
            });
            self.scopes.push(HashMap::new());
            for p in &params {
                let ty = p.ty.clone().map(|t| self.resolve(&t));
                self.scopes.last_mut().unwrap().insert(
                    p.name.clone(),
                    VarInfo {
                        ty,
                        mutable: false,
                    },
                );
            }
            let body_ty = self.check_block_value(&body, false);
            self.check_fn_return(body_ty, &name, fn_pos);
            self.scopes.pop();
            self.in_fn.pop();
        }
        let module = ModuleInfo {
            values: self.module_pub_values().clone(),
            fns: self.module_pub_fns().clone(),
            structs: self.module_pub_structs().clone(),
            enums: self.module_pub_enums().clone(),
            types: self.module_pub_types().clone(),
        };
        CheckReport {
            errors: self.errors,
            caps: self.caps.clone(),
            module,
        }
    }

    // Public export accumulators live in a side table keyed by a marker; to
    // keep things simple they are separate HashMaps stored on the checker.
    // (Implemented via the `pub_*` accessors below using dedicated fields.)
    fn module_pub_values(&mut self) -> &mut HashMap<String, Option<Type>> {
        &mut self.pub_values
    }
    fn module_pub_fns(&mut self) -> &mut HashMap<String, FnSig> {
        &mut self.pub_fns
    }
    fn module_pub_structs(&mut self) -> &mut HashMap<String, Vec<(String, Type)>> {
        &mut self.pub_structs
    }
    fn module_pub_enums(&mut self) -> &mut HashMap<String, Vec<(String, Vec<Type>)>> {
        &mut self.pub_enums
    }
    fn module_pub_types(&mut self) -> &mut HashMap<String, Type> {
        &mut self.pub_types
    }

    fn check_fn_return(&mut self, body_ty: Option<Type>, fn_name: &str, fn_pos: Pos) {
        let Some(ctx) = self.in_fn.last().cloned() else {
            return;
        };
        let Some(ret) = &ctx.ret else { return };
        let ret = self.resolve(ret);
        if ret == Type::Any {
            return;
        }
        let Some(bt) = body_ty else { return };
        if bt == Type::Nil || bt == Type::Any {
            // function may end with an explicit `return`
            return;
        }
        if !self.ret_compatible(&bt, &ret) {
            self.err(
                format!(
                    "in `{fn_name}`: declared return type is {}, but the body evaluates to {}",
                    ret.display(),
                    bt.display()
                ),
                fn_pos,
            );
        }
    }

    fn ret_compatible(&self, actual: &Type, expected: &Type) -> bool {
        let expected = self.resolve(expected);
        let actual = self.resolve(actual);
        match (&expected, &actual) {
            (Type::Result(ok, _), Type::Result(a, _)) => self.compatible(&a, ok),
            (Type::Option(inner), Type::Option(a)) => self.compatible(&a, inner),
            _ => self.compatible(&actual, &expected),
        }
    }

    // ------------------------------------------------------------------
    // Scope helpers
    // ------------------------------------------------------------------

    fn lookup(&self, name: &str) -> Option<VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v.clone());
            }
        }
        if let Some(v) = self.globals.get(name) {
            return Some(v.clone());
        }
        None
    }

    fn define(&mut self, name: &str, ty: Option<Type>, mutable: bool) {
        let info = VarInfo { ty, mutable };
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), info);
        } else {
            self.globals.insert(name.to_string(), info);
        }
    }

    fn resolve(&self, t: &Type) -> Type {
        let mut t = t.clone();
        for _ in 0..16 {
            match &t {
                Type::Named(n) => {
                    if let Some(alias) = self.types.get(n) {
                        t = alias.clone();
                    } else {
                        break;
                    }
                }
                Type::List(inner) => {
                    t = Type::List(Box::new(self.resolve(inner)));
                    break;
                }
                Type::Option(inner) => {
                    t = Type::Option(Box::new(self.resolve(inner)));
                    break;
                }
                Type::Secret(inner) => {
                    t = Type::Secret(Box::new(self.resolve(inner)));
                    break;
                }
                Type::Map(k, v) => {
                    t = Type::Map(Box::new(self.resolve(k)), Box::new(self.resolve(v)));
                    break;
                }
                _ => break,
            }
        }
        t
    }

    fn compatible(&self, actual: &Type, expected: &Type) -> bool {
        if matches!(expected, Type::Any) || matches!(actual, Type::Any) {
            return true;
        }
        let a = self.resolve(actual);
        let e = self.resolve(expected);
        if a == e {
            return true;
        }
        match (&a, &e) {
            (Type::Int, Type::Float) => true,
            (Type::Nil, Type::Option(_)) => true,
            (Type::List(x), Type::List(y)) => self.compatible(x, y),
            (Type::Option(x), Type::Option(y)) => self.compatible(x, y),
            (Type::Map(k1, v1), Type::Map(k2, v2)) => {
                self.compatible(k1, k2) && self.compatible(v1, v2)
            }
            (Type::Result(x, _), Type::Result(y, _)) => self.compatible(x, y),
            (Type::Secret(x), Type::Secret(y)) => self.compatible(x, y),
            (Type::Secret(_), _) | (_, Type::Secret(_)) => false,
            (Type::Tuple(xs), Type::Tuple(ys)) => {
                xs.len() == ys.len()
                    && xs.iter().zip(ys.iter()).all(|(x, y)| self.compatible(x, y))
            }
            (Type::Fn(p1, r1), Type::Fn(p2, r2)) => {
                p1.len() == p2.len()
                    && p1
                        .iter()
                        .zip(p2.iter())
                        .all(|(x, y)| self.compatible(x, y) && self.compatible(y, x))
                    && self.compatible(r1, r2)
            }
            _ => false,
        }
    }

    fn is_builtin_ns(&self, name: &str) -> bool {
        NAMESPACES.contains(&name) && self.lookup(name).is_none()
    }

    fn is_known_callable_name(&self, name: &str) -> bool {
        spec(name).is_some()
            || matches!(name, "Some" | "Ok" | "Err")
            || self.lookup(name).is_some()
            || name == "None"
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn check_block_value(&mut self, stmts: &[Stmt], new_scope: bool) -> Option<Type> {
        if new_scope {
            self.scopes.push(HashMap::new());
        }
        let mut last_ty: Option<Type> = Some(Type::Nil);
        for s in stmts {
            if let StmtKind::Expr(e) = &s.kind {
                last_ty = self.infer_expr(e);
            } else {
                self.check_stmt(s, false);
                last_ty = Some(Type::Nil);
            }
        }
        if new_scope {
            self.scopes.pop();
        }
        last_ty
    }

    fn check_stmt(&mut self, s: &Stmt, top_level: bool) {
        let pos = s.pos;
        match &s.kind {
            StmtKind::Cap { .. } => {}
            StmtKind::Use { path, alias, grant } => {
                let mut g = CapSet::none();
                for c in grant {
                    if let Err(m) = g.allow(c, None) {
                        self.err(m, pos);
                    }
                }
                let name = alias.clone().unwrap_or_else(|| default_alias(path));
                let info = self.load_module(path, &g, pos);
                self.ns.insert(name.clone(), info);
                // bind the module name so references resolve
                if top_level || self.scopes.is_empty() {
                    self.globals.insert(
                        name,
                        VarInfo {
                            ty: None,
                            mutable: false,
                        },
                    );
                } else {
                    self.define(&name, None, false);
                }
            }
            StmtKind::Fn { .. } => {
                // body checked in pass 3
            }
            StmtKind::Let {
                pat,
                ty,
                init,
                mutable,
                public,
            } => {
                let init_ty = self.infer_expr(init);
                let declared = ty.as_ref().map(|t| self.resolve(t));
                if let (Some(d), Some(i)) = (&declared, &init_ty) {
                    if !self.compatible(i, d) {
                        self.err(
                            format!(
                                "type mismatch in let binding: declared {}, found {}",
                                d.display(),
                                i.display()
                            ),
                            pos,
                        );
                    }
                }
                let bind_ty = declared.or(init_ty);
                let binds = self.bind_pattern(pat, &bind_ty, *mutable, top_level);
                if *public {
                    for (name, ty, _) in binds.iter() {
                        self.module_pub_values().insert(name.clone(), ty.clone());
                    }
                }
                // `let x = x + 1` style shadowing is allowed; nothing else to do
                let _ = binds;
            }
            StmtKind::Struct { .. } | StmtKind::Enum { .. } | StmtKind::TypeAlias { .. } => {}
            StmtKind::While { cond, body } => {
                let cty = self.infer_expr(cond);
                if let Some(t) = cty {
                    if !self.compatible(&t, &Type::Bool) {
                        self.err(
                            format!("condition of `while` must be bool, found {}", t.display()),
                            pos,
                        );
                    }
                }
                self.scopes.push(HashMap::new());
                for st in body {
                    self.check_stmt(st, false);
                }
                self.scopes.pop();
            }
            StmtKind::For { pat, iter, body } => {
                let ity = self.infer_expr(iter);
                let elem = match &ity {
                    Some(Type::List(t)) => Some((**t).clone()),
                    Some(Type::Map(k, _)) => Some(Type::Tuple(vec![(**k).clone(), Type::Any])),
                    Some(Type::Str) => Some(Type::Str),
                    Some(Type::Tuple(ts)) => Some(Type::Tuple(ts.clone())),
                    Some(Type::Nil) | Some(Type::Any) | None => None,
                    Some(other) => {
                        self.err(
                            format!("cannot iterate over value of type {}", other.display()),
                            pos,
                        );
                        None
                    }
                };
                self.scopes.push(HashMap::new());
                self.bind_pattern(pat, &elem, false, false);
                for st in body {
                    self.check_stmt(st, false);
                }
                self.scopes.pop();
            }
            StmtKind::Return(e) => {
                let vty = e.as_ref().and_then(|e| self.infer_expr(e));
                let ctx = self.in_fn.last().cloned();
                match ctx {
                    None => self.err("`return` used outside of a function", pos),
                    Some(ctx) => {
                        if let (Some(ret), Some(vt)) = (&ctx.ret, &vty) {
                            if !self.ret_compatible(vt, ret) {
                                self.err(
                                    format!(
                                        "in {}: return type mismatch: expected {}, found {}",
                                        ctx.name,
                                        ret.display(),
                                        vt.display()
                                    ),
                                    pos,
                                );
                            }
                        }
                    }
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Expr(e) => {
                self.infer_expr(e);
            }
        }
    }

    /// Bind a pattern into the current scope, returning the created bindings.
    fn bind_pattern(
        &mut self,
        pat: &Pattern,
        ty: &Option<Type>,
        mutable: bool,
        top_level: bool,
    ) -> Vec<(String, Option<Type>, bool)> {
        let mut out = Vec::new();
        self.bind_pattern_inner(pat, ty, mutable, &mut out);
        for (name, t, m) in out.iter() {
            if top_level && self.scopes.is_empty() {
                self.globals.insert(
                    name.clone(),
                    VarInfo {
                        ty: t.clone(),
                        mutable: *m,
                    },
                );
            } else {
                self.define(name, t.clone(), *m);
            }
        }
        out
    }

    fn bind_pattern_inner(
        &mut self,
        pat: &Pattern,
        ty: &Option<Type>,
        mutable: bool,
        out: &mut Vec<(String, Option<Type>, bool)>,
    ) {
        let resolved = ty.as_ref().map(|t| self.resolve(t));
        let elem_of = |t: &Option<Type>| -> Option<Type> {
            match t {
                Some(Type::List(inner)) => Some((**inner).clone()),
                _ => None,
            }
        };
        match pat {
            Pattern::Wild => {}
            Pattern::Bind(name, m) => {
                out.push((name.clone(), resolved.clone(), mutable || *m));
            }
            Pattern::Lit(l) => {
                let lt = match l {
                    LitVal::Int(_) => Type::Int,
                    LitVal::Float(_) => Type::Float,
                    LitVal::Str(_) => Type::Str,
                    LitVal::Bool(_) => Type::Bool,
                    LitVal::Nil => Type::Nil,
                };
                if let Some(t) = &resolved {
                    if !self.compatible(&lt, t) && !matches!(t, Type::Any) {
                        self.err(
                            format!(
                                "literal pattern of type {} cannot match value of type {}",
                                lt.display(),
                                t.display()
                            ),
                            Pos::default(),
                        );
                    }
                }
            }
            Pattern::List(ps, rest) => {
                let et = elem_of(&resolved);
                for p in ps {
                    self.bind_pattern_inner(p, &et, false, out);
                }
                if let Some(r) = rest {
                    self.bind_pattern_inner(r, &resolved, false, out);
                }
            }
            Pattern::Tuple(ps) => {
                for (i, p) in ps.iter().enumerate() {
                    let pt = match &resolved {
                        Some(Type::Tuple(ts)) => ts.get(i).cloned(),
                        _ => None,
                    };
                    self.bind_pattern_inner(p, &pt, false, out);
                }
            }
            Pattern::Some(p) => {
                let inner = match &resolved {
                    Some(Type::Option(t)) => Some((**t).clone()),
                    _ => None,
                };
                self.bind_pattern_inner(p, &inner, false, out);
            }
            Pattern::NonePat => {}
            Pattern::OkPat(p) => {
                let inner = match &resolved {
                    Some(Type::Result(t, _)) => Some((**t).clone()),
                    _ => None,
                };
                self.bind_pattern_inner(p, &inner, false, out);
            }
            Pattern::ErrPat(p) => {
                let inner = match &resolved {
                    Some(Type::Result(_, t)) => Some((**t).clone()),
                    _ => None,
                };
                self.bind_pattern_inner(p, &inner, false, out);
            }
            Pattern::Variant {
                enum_name,
                name,
                args,
            } => {
                let ename = enum_name.clone().or_else(|| match &resolved {
                    Some(Type::Named(n)) => Some(n.clone()),
                    _ => None,
                });
                let arg_tys: Option<Vec<Type>> = ename.and_then(|en| {
                    self.enums
                        .get(&en)
                        .and_then(|vs| vs.iter().find(|(n, _)| n == name))
                        .map(|(_, ts)| ts.clone())
                });
                for (i, p) in args.iter().enumerate() {
                    let pt = arg_tys.as_ref().and_then(|ts| ts.get(i).cloned());
                    self.bind_pattern_inner(p, &pt, false, out);
                }
            }
            Pattern::Struct { name, fields, .. } => {
                let def = self.structs.get(name).cloned();
                for (fname, fpat) in fields {
                    let ft = def
                        .as_ref()
                        .and_then(|fs| fs.iter().find(|(n, _)| n == fname))
                        .map(|(_, t)| self.resolve(t));
                    self.bind_pattern_inner(fpat, &ft, false, out);
                }
            }
            Pattern::Or(alts) => {
                if let Some(first) = alts.first() {
                    self.bind_pattern_inner(first, ty, mutable, out);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn infer_expr(&mut self, e: &Expr) -> Option<Type> {
        let pos = e.pos;
        match &e.kind {
            ExprKind::Nil => Some(Type::Nil),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Int(_) => Some(Type::Int),
            ExprKind::Float(_) => Some(Type::Float),
            ExprKind::Str(parts) => {
                for p in parts {
                    if let StrSeg::Expr(inner) = p {
                        self.infer_expr(inner);
                    }
                }
                Some(Type::Str)
            }
            ExprKind::Ident(name) => {
                if let Some(v) = self.lookup(name) {
                    return v.ty;
                }
                if spec(name).is_some() || self.is_known_callable_name(name) {
                    return None;
                }
                if name == "None" {
                    return Some(Type::Option(Box::new(Type::Any)));
                }
                if name == "PI" || name == "E" {
                    return Some(Type::Float);
                }
                if self.is_builtin_ns(name) {
                    return None;
                }
                self.err(format!("undefined variable `{name}`"), pos);
                None
            }
            ExprKind::List(items) => {
                let mut elem: Option<Type> = None;
                let mut mixed = false;
                for it in items {
                    let t = self.infer_expr(it);
                    match (&elem, t) {
                        (None, Some(t)) => elem = Some(t),
                        (Some(a), Some(b)) => {
                            if !self.compatible(&b, a) && !self.compatible(a, &b) {
                                mixed = true;
                            }
                        }
                        _ => mixed = true,
                    }
                }
                if mixed {
                    Some(Type::List(Box::new(Type::Any)))
                } else {
                    Some(Type::List(Box::new(elem.unwrap_or(Type::Any))))
                }
            }
            ExprKind::Map(entries) => {
                for (k, v) in entries {
                    let kt = self.infer_expr(k);
                    if let Some(t) = kt {
                        if !matches!(self.resolve(&t), Type::Str | Type::Int | Type::Any) {
                            self.err(
                                format!("map keys must be str or int, found {}", t.display()),
                                k.pos,
                            );
                        }
                    }
                    self.infer_expr(v);
                }
                Some(Type::Map(Box::new(Type::Str), Box::new(Type::Any)))
            }
            ExprKind::Tuple(items) => {
                let ts: Vec<Type> = items
                    .iter()
                    .map(|it| self.infer_expr(it).unwrap_or(Type::Any))
                    .collect();
                Some(Type::Tuple(ts))
            }
            ExprKind::Unary(op, inner) => {
                let t = self.infer_expr(inner);
                if let Some(t) = &t {
                    let rt = self.resolve(t);
                    match op {
                        UnOp::Neg => {
                            if !matches!(rt, Type::Int | Type::Float | Type::Any) {
                                self.err(
                                    format!("cannot negate value of type {}", rt.display()),
                                    pos,
                                );
                                return None;
                            }
                        }
                        UnOp::Not => {
                            if !matches!(rt, Type::Bool | Type::Any) {
                                self.err(
                                    format!("`!` expects bool, found {}", rt.display()),
                                    pos,
                                );
                                return None;
                            }
                        }
                    }
                }
                t
            }
            ExprKind::Binary(op, l, r) => self.infer_binary(*op, l, r, pos),
            ExprKind::Pipe(lhs, rhs) => {
                let lt = self.infer_expr(lhs);
                self.infer_call_target(rhs, vec![lt], pos)
            }
            ExprKind::Assign(target, op, value) => {
                let name = match &target.kind {
                    ExprKind::Ident(n) => n.clone(),
                    _ => {
                        self.err("invalid assignment target", pos);
                        return None;
                    }
                };
                let vty = self.infer_expr(value);
                match self.lookup(&name) {
                    None => {
                        self.err(format!("undefined variable `{name}`"), pos);
                        None
                    }
                    Some(info) => {
                        if !info.mutable {
                            self.err(
                                format!(
                                    "cannot assign to immutable variable `{name}` (declare it with `let mut`)"
                                ),
                                pos,
                            );
                        } else if *op != AssignOp::Set {
                            // compound assignment needs a numeric/string-like lhs
                            if let (Some(v), Some(t)) = (&vty, &info.ty) {
                                let a = self.resolve(t);
                                let b = self.resolve(v);
                                let ok = matches!(a, Type::Any) || matches!(b, Type::Any)
                                    || (matches!(a, Type::Int | Type::Float) && matches!(b, Type::Int | Type::Float))
                                    || (a == Type::Str && b == Type::Str)
                                    || (matches!(a, Type::List(_)) && a == b);
                                if !ok {
                                    self.err(
                                        format!(
                                            "cannot apply compound assignment to {} and {}",
                                            a.display(),
                                            b.display()
                                        ),
                                        pos,
                                    );
                                }
                            }
                        } else if let (Some(v), Some(t)) = (&vty, &info.ty) {
                            if !self.compatible(v, t) {
                                self.err(
                                    format!(
                                        "type mismatch in assignment to `{name}`: expected {}, found {}",
                                        t.display(),
                                        v.display()
                                    ),
                                    pos,
                                );
                            }
                        }
                        None
                    }
                }
            }
            ExprKind::Call(callee, args) => {
                let arg_tys: Vec<Option<Type>> = args.iter().map(|a| self.infer_expr(a)).collect();
                if let ExprKind::Member(obj, name) = &callee.kind {
                    return self.infer_member_call(obj, name, arg_tys, pos);
                }
                self.infer_call(callee, arg_tys, pos)
            }
            ExprKind::Member(obj, name) => {
                let ot = self.infer_expr(obj);
                // module member?
                if let ExprKind::Ident(alias) = &obj.kind {
                    if let Some(info) = self.ns.get(alias) {
                        if let Some(sig) = info.fns.get(name) {
                            return Some(Type::Fn(
                                sig.params
                                    .iter()
                                    .map(|p| p.ty.clone().unwrap_or(Type::Any))
                                    .collect(),
                                Box::new(sig.ret.clone().unwrap_or(Type::Any)),
                            ));
                        }
                        if let Some(vt) = info.values.get(name) {
                            return vt.clone();
                        }
                        if info.structs.contains_key(name) || info.enums.contains_key(name) {
                            return None;
                        }
                        self.err(
                            format!("module `{alias}` has no public member `{name}`"),
                            pos,
                        );
                        return None;
                    }
                    if self.is_builtin_ns(alias) {
                        // function value reference, e.g. `let f = fs.read`
                        return None;
                    }
                }
                if let Some(t) = &ot {
                    let rt = self.resolve(t);
                    match &rt {
                        Type::Named(n) => {
                            if let Some(fields) = self.structs.get(n) {
                                if let Some((_, ft)) = fields.iter().find(|(f, _)| f == name) {
                                    return Some(self.resolve(ft));
                                }
                                self.err(
                                    format!("struct `{n}` has no field `{name}`"),
                                    pos,
                                );
                                return None;
                            }
                            if self.enums.contains_key(n) {
                                // variant constructor value
                                return None;
                            }
                        }
                        Type::Any => return None,
                        _ => {}
                    }
                }
                // UFCS function reference
                if self.is_known_callable_name(name) {
                    return None;
                }
                if ot.is_some() {
                    self.err(
                        format!(
                            "no member `{name}` on value of type {}",
                            ot.unwrap().display()
                        ),
                        pos,
                    );
                }
                None
            }
            ExprKind::Index(obj, idx) => {
                let ot = self.infer_expr(obj);
                let it = self.infer_expr(idx);
                let Some(t) = &ot else { return None };
                let rt = self.resolve(t);
                match rt {
                    Type::List(elem) => {
                        if let Some(it) = &it {
                            if !self.compatible(it, &Type::Int) {
                                self.err(
                                    format!("list index must be int, found {}", it.display()),
                                    pos,
                                );
                            }
                        }
                        Some(*elem)
                    }
                    Type::Tuple(ts) => {
                        if let ExprKind::Int(n) = &idx.kind {
                            return ts.get(*n as usize).cloned();
                        }
                        Some(Type::Any)
                    }
                    Type::Str => Some(Type::Str),
                    Type::Map(_, v) => Some(*v),
                    Type::Any | Type::Named(_) => None,
                    Type::Secret(_) => {
                        self.err(
                            "cannot index a Secret; call reveal() first (requires cap secret.reveal)",
                            pos,
                        );
                        None
                    }
                    other => {
                        self.err(
                            format!("cannot index value of type {}", other.display()),
                            pos,
                        );
                        None
                    }
                }
            }
            ExprKind::As(inner, ty) => {
                self.infer_expr(inner);
                Some(self.resolve(ty))
            }
            ExprKind::Lambda(params, body) => {
                self.scopes.push(HashMap::new());
                let mut ptys = Vec::new();
                for p in params {
                    let t = p.ty.clone().map(|t| self.resolve(&t));
                    ptys.push(t.clone().unwrap_or(Type::Any));
                    self.scopes.last_mut().unwrap().insert(
                        p.name.clone(),
                        VarInfo {
                            ty: t,
                            mutable: false,
                        },
                    );
                }
                let bty = self.infer_expr(body);
                self.scopes.pop();
                Some(Type::Fn(ptys, Box::new(bty.unwrap_or(Type::Any))))
            }
            ExprKind::Block(stmts) => self.check_block_value(stmts, true),
            ExprKind::If { cond, then, else_ } => {
                let ct = self.infer_expr(cond);
                if let Some(t) = ct {
                    if !self.compatible(&t, &Type::Bool) {
                        self.err(
                            format!("condition of `if` must be bool, found {}", t.display()),
                            pos,
                        );
                    }
                }
                self.scopes.push(HashMap::new());
                let t = self.infer_if_branch(then);
                self.scopes.pop();
                let e = match else_ {
                    Some(e) => self.infer_expr(e),
                    None => Some(Type::Nil),
                };
                match (t, e) {
                    (Some(a), Some(b)) => {
                        if self.compatible(&b, &a) {
                            Some(a)
                        } else if self.compatible(&a, &b) {
                            Some(b)
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            ExprKind::Match { subject, arms } => {
                let st = self.infer_expr(subject);
                let mut result: Option<Type> = None;
                let mut mixed = false;
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    self.bind_pattern(&arm.pat, &st, false, false);
                    if let Some(g) = &arm.guard {
                        let gt = self.infer_expr(g);
                        if let Some(t) = gt {
                            if !self.compatible(&t, &Type::Bool) {
                                self.err(
                                    format!(
                                        "match guard must be bool, found {}",
                                        t.display()
                                    ),
                                    arm.pos,
                                );
                            }
                        }
                    }
                    let bt = self.infer_expr(&arm.body);
                    self.scopes.pop();
                    match (&result, bt) {
                        (None, Some(b)) => result = Some(b),
                        (Some(a), Some(b)) => {
                            if !self.compatible(&b, a) && !self.compatible(a, &b) {
                                mixed = true;
                            }
                        }
                        _ => mixed = true,
                    }
                }
                if mixed {
                    None
                } else {
                    result
                }
            }
            ExprKind::Try(inner) => {
                let t = self.infer_expr(inner);
                // must be inside a function that can propagate
                match self.in_fn.last().cloned() {
                    None => self.err("`?` can only be used inside a function", pos),
                    Some(ctx) => {
                        if let Some(ret) = &ctx.ret {
                            let rr = self.resolve(ret);
                            if !matches!(rr, Type::Result(..) | Type::Option(_) | Type::Any) {
                                self.err(
                                    format!(
                                        "`?` used in `{}`, which returns {} (must return Result or Option)",
                                        ctx.name,
                                        rr.display()
                                    ),
                                    pos,
                                );
                            }
                        }
                    }
                }
                match t {
                    Some(rt) => match self.resolve(&rt) {
                        Type::Result(ok, _) | Type::Option(ok) => Some(*ok),
                        Type::Any | Type::Nil | Type::Named(_) => None,
                        other => {
                            self.err(
                                format!(
                                    "`?` expects a Result or Option, found {}",
                                    other.display()
                                ),
                                pos,
                            );
                            None
                        }
                    },
                    None => None,
                }
            }
            ExprKind::Coalesce(l, r) => {
                let lt = self.infer_expr(l);
                let rt = self.infer_expr(r);
                match (lt, rt) {
                    (Some(a), Some(b)) => {
                        let a2 = match self.resolve(&a) {
                            Type::Option(t) => *t,
                            Type::Result(t, _) => *t,
                            Type::Nil => b.clone(),
                            other => other,
                        };
                        if self.compatible(&b, &a2) {
                            Some(a2)
                        } else if self.compatible(&a2, &b) {
                            Some(b)
                        } else {
                            None
                        }
                    }
                    (Some(a), None) => Some(match self.resolve(&a) {
                        Type::Option(t) => *t,
                        Type::Result(t, _) => *t,
                        other => other,
                    }),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                }
            }
            ExprKind::Range { start, end, .. } => {
                for e in [start, end].into_iter().flatten() {
                    let t = self.infer_expr(e);
                    if let Some(t) = t {
                        if !self.compatible(&t, &Type::Int) {
                            self.err(
                                format!("range bounds must be int, found {}", t.display()),
                                pos,
                            );
                        }
                    }
                }
                Some(Type::List(Box::new(Type::Int)))
            }
            ExprKind::StructLit { name, fields } => {
                let def = self.structs.get(name).cloned();
                match def {
                    None => {
                        self.err(format!("unknown struct `{name}`"), pos);
                        for (_, e) in fields {
                            self.infer_expr(e);
                        }
                        None
                    }
                    Some(def) => {
                        for (fname, fexpr) in fields {
                            let ft = self.infer_expr(fexpr);
                            match def.iter().find(|(n, _)| n == fname) {
                                None => {
                                    self.err(
                                        format!("struct `{name}` has no field `{fname}`"),
                                        fexpr.pos,
                                    );
                                }
                                Some((_, expected)) => {
                                    let expected = self.resolve(expected);
                                    if let Some(actual) = &ft {
                                        if !self.compatible(actual, &expected) {
                                            self.err(
                                                format!(
                                                    "field `{fname}` of `{name}` expects {}, found {}",
                                                    expected.display(),
                                                    actual.display()
                                                ),
                                                fexpr.pos,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        for (fname, _) in def.iter() {
                            if !fields.iter().any(|(n, _)| n == fname) {
                                self.err(
                                    format!("missing field `{fname}` in `{name}` literal"),
                                    pos,
                                );
                            }
                        }
                        Some(Type::Named(name.clone()))
                    }
                }
            }
        }
    }

    fn infer_if_branch(&mut self, stmts: &[Stmt]) -> Option<Type> {
        let mut last: Option<Type> = Some(Type::Nil);
        for s in stmts {
            if let StmtKind::Expr(e) = &s.kind {
                last = self.infer_expr(e);
            } else {
                self.check_stmt(s, false);
                last = Some(Type::Nil);
            }
        }
        last
    }

    fn infer_binary(&mut self, op: BinOp, l: &Expr, r: &Expr, pos: Pos) -> Option<Type> {
        let lt = self.infer_expr(l);
        let rt = self.infer_expr(r);
        let la = lt.as_ref().map(|t| self.resolve(t));
        let ra = rt.as_ref().map(|t| self.resolve(t));
        let unknown = la.is_none() || ra.is_none();
        let any_side = matches!(la, Some(Type::Any)) || matches!(ra, Some(Type::Any));
        if matches!(op, BinOp::And | BinOp::Or) {
            for t in [&lt, &rt].into_iter().flatten() {
                if !self.compatible(t, &Type::Bool) {
                    self.err(
                        format!("logical operator expects bool, found {}", t.display()),
                        pos,
                    );
                }
            }
            return Some(Type::Bool);
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            if matches!(la, Some(Type::Secret(_))) || matches!(ra, Some(Type::Secret(_))) {
                self.err("cannot compare a Secret; call reveal() first", pos);
            }
            return Some(Type::Bool);
        }
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
            for t in [&la, &ra].into_iter().flatten() {
                if !matches!(t, Type::Int | Type::Float | Type::Str | Type::Bool | Type::Any) {
                    self.err(
                        format!("cannot order values of type {}", t.display()),
                        pos,
                    );
                }
            }
            return Some(Type::Bool);
        }
        if unknown || any_side {
            // still try to catch obvious literal errors
            if let (Some(a), Some(b)) = (&la, &ra) {
                return self.arith_result(op, a, b, pos);
            }
            return None;
        }
        if matches!(la, Some(Type::Secret(_))) || matches!(ra, Some(Type::Secret(_))) {
            self.err(
                "cannot operate on a Secret; call reveal() first (requires cap secret.reveal)",
                pos,
            );
            return None;
        }
        self.arith_result(op, la.as_ref().unwrap(), ra.as_ref().unwrap(), pos)
    }

    fn arith_result(&mut self, op: BinOp, a: &Type, b: &Type, pos: Pos) -> Option<Type> {
        if matches!(a, Type::Any) || matches!(b, Type::Any) {
            return None;
        }
        let a = self.resolve(a);
        let b = self.resolve(b);
        let numeric = |t: &Type| matches!(t, Type::Int | Type::Float);
        match op {
            BinOp::Add => {
                if numeric(&a) && numeric(&b) {
                    if a == Type::Float || b == Type::Float {
                        Some(Type::Float)
                    } else {
                        Some(Type::Int)
                    }
                } else if a == Type::Str && b == Type::Str {
                    Some(Type::Str)
                } else if matches!((&a, &b), (Type::List(_), Type::List(_))) {
                    Some(a)
                } else if matches!((&a, &b), (Type::Map(..), Type::Map(..))) {
                    Some(a)
                } else {
                    self.err(
                        format!("cannot add {} and {}", a.display(), b.display()),
                        pos,
                    );
                    None
                }
            }
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                if op == BinOp::Mul && a == Type::Str && b == Type::Int {
                    return Some(Type::Str);
                }
                if numeric(&a) && numeric(&b) {
                    if a == Type::Float || b == Type::Float || op == BinOp::Pow {
                        Some(Type::Float)
                    } else {
                        Some(Type::Int)
                    }
                } else {
                    self.err(
                        format!(
                            "cannot apply `{}` to {} and {}",
                            crate::interp::op_symbol(op),
                            a.display(),
                            b.display()
                        ),
                        pos,
                    );
                    None
                }
            }
            _ => unreachable!(),
        }
    }

    // ------------------------------------------------------------------
    // Calls
    // ------------------------------------------------------------------

    /// Resolve a pipe target (`x |> f`, `x |> f(a)`, `x |> m.f`) into a call.
    fn infer_call_target(&mut self, target: &Expr, mut arg_tys: Vec<Option<Type>>, pos: Pos) -> Option<Type> {
        match &target.kind {
            ExprKind::Call(callee, args) => {
                for a in args {
                    arg_tys.push(self.infer_expr(a));
                }
                if let ExprKind::Member(obj, name) = &callee.kind {
                    return self.infer_member_call(obj, name, arg_tys, pos);
                }
                self.infer_call(callee, arg_tys, pos)
            }
            ExprKind::Ident(name) => {
                let callee = Expr::new(ExprKind::Ident(name.clone()), target.pos);
                self.infer_call(&callee, arg_tys, pos)
            }
            ExprKind::Member(obj, name) => self.infer_member_call(obj, name, arg_tys, pos),
            _ => {
                let ft = self.infer_expr(target);
                self.call_with_sig(ft, arg_tys, pos)
            }
        }
    }

    fn infer_member_call(
        &mut self,
        obj: &Expr,
        name: &str,
        arg_tys: Vec<Option<Type>>,
        pos: Pos,
    ) -> Option<Type> {
        // module namespace
        if let ExprKind::Ident(alias) = &obj.kind {
            if let Some(info) = self.ns.get(alias).cloned() {
                if let Some(sig) = info.fns.get(name).cloned() {
                    return self.check_sig_call(&sig.params, &sig.ret, &arg_tys, pos, name);
                }
                if let Some(vt) = info.values.get(name).cloned() {
                    if let Some(t) = vt {
                        return self.call_with_sig(Some(t), arg_tys, pos);
                    }
                    return None;
                }
                self.err(
                    format!("module `{alias}` has no public function `{name}`"),
                    pos,
                );
                return None;
            }
            if self.is_builtin_ns(alias) {
                let full = format!("{alias}.{name}");
                return self.check_builtin_call(&full, arg_tys, pos);
            }
        }
        let ot = self.infer_expr(obj);
        let resolved = ot.as_ref().map(|t| self.resolve(t));
        if let Some(t) = &resolved {
            match t {
                Type::Named(n) => {
                    if let Some(fields) = self.structs.get(n).cloned() {
                        if let Some((_, ft)) = fields.iter().find(|(f, _)| f == name) {
                            let ft = self.resolve(ft);
                            return self.call_with_sig(Some(ft), arg_tys, pos);
                        }
                        // method on struct = UFCS fallback
                    }
                    if let Some(variants) = self.enums.get(n).cloned() {
                        match variants.iter().find(|(v, _)| v == name) {
                            Some((_, ts)) => {
                                if ts.len() != arg_tys.len() {
                                    self.err(
                                        format!(
                                            "variant `{n}.{name}` expects {} argument(s), got {}",
                                            ts.len(),
                                            arg_tys.len()
                                        ),
                                        pos,
                                    );
                                } else {
                                    for (i, at) in arg_tys.iter().enumerate() {
                                        if let Some(a) = at {
                                            if !self.compatible(a, &ts[i]) {
                                                self.err(
                                                    format!(
                                                        "variant `{n}.{name}` argument {} expects {}, found {}",
                                                        i + 1,
                                                        ts[i].display(),
                                                        a.display()
                                                    ),
                                                    pos,
                                                );
                                            }
                                        }
                                    }
                                }
                                return Some(Type::Named(n.clone()));
                            }
                            None => {
                                self.err(format!("enum `{n}` has no variant `{name}`"), pos);
                                return None;
                            }
                        }
                    }
                }
                Type::Any => return None,
                _ => {}
            }
        }
        // UFCS: `x.f(a)` == `f(x, a)`
        let mut all = Vec::with_capacity(arg_tys.len() + 1);
        all.push(ot);
        all.extend(arg_tys);
        let callee = Expr::new(ExprKind::Ident(name.to_string()), pos);
        self.infer_call(&callee, all, pos)
    }

    fn call_with_sig(&mut self, ft: Option<Type>, arg_tys: Vec<Option<Type>>, pos: Pos) -> Option<Type> {
        let Some(t) = ft else { return None };
        let rt = self.resolve(&t);
        match rt {
            Type::Fn(params, ret) => {
                if params.len() != arg_tys.len() {
                    self.err(
                        format!(
                            "this function expects {} argument(s), got {}",
                            params.len(),
                            arg_tys.len()
                        ),
                        pos,
                    );
                } else {
                    for (i, (p, a)) in params.iter().zip(arg_tys.iter()).enumerate() {
                        if let Some(a) = a {
                            if !self.compatible(a, p) {
                                self.err(
                                    format!(
                                        "argument {} expects {}, found {}",
                                        i + 1,
                                        p.display(),
                                        a.display()
                                    ),
                                    pos,
                                );
                            }
                        }
                    }
                }
                match *ret {
                    Type::Any => None,
                    other => Some(other),
                }
            }
            Type::Any | Type::Named(_) => None,
            other => {
                self.err(
                    format!("cannot call a value of type {}", other.display()),
                    pos,
                );
                None
            }
        }
    }

    fn check_sig_call(
        &mut self,
        params: &[Param],
        ret: &Option<Type>,
        arg_tys: &[Option<Type>],
        pos: Pos,
        name: &str,
    ) -> Option<Type> {
        let required = params.iter().filter(|p| p.default.is_none()).count();
        if arg_tys.len() < required || arg_tys.len() > params.len() {
            self.err(
                format!(
                    "`{name}` expects {} argument(s), got {}",
                    params.len(),
                    arg_tys.len()
                ),
                pos,
            );
            return None;
        }
        for (idx, (p, a)) in params.iter().zip(arg_tys.iter()).enumerate() {
            if let (Some(pt), Some(at)) = (&p.ty, a) {
                let pt = self.resolve(pt);
                if !self.compatible(at, &pt) {
                    let label = if p.name.is_empty() {
                        format!("{}", idx + 1)
                    } else {
                        format!("`{}`", p.name)
                    };
                    self.err(
                        format!(
                            "argument {label} of `{name}` expects {}, found {}",
                            pt.display(),
                            at.display()
                        ),
                        pos,
                    );
                }
            }
        }
        match ret {
            Some(Type::Any) | None => None,
            Some(t) => Some(self.resolve(t)),
        }
    }

    fn infer_call(&mut self, callee: &Expr, arg_tys: Vec<Option<Type>>, pos: Pos) -> Option<Type> {
        match &callee.kind {
            ExprKind::Ident(name) => {
                // 0. module-level function not shadowed by a local
                let shadowed = self.scopes.iter().rev().any(|sc| sc.contains_key(name));
                if !shadowed {
                    if let Some(sig) = self.fns.get(name).cloned() {
                        return self.check_sig_call(&sig.params, &sig.ret, &arg_tys, pos, name);
                    }
                }
                // 1. local / global variable holding a function
                if let Some(info) = self.lookup(name) {
                    if let Some(t) = &info.ty {
                        let rt = self.resolve(t);
                        if let Type::Fn(..) = rt {
                            let params: Vec<Param> = match &rt {
                                Type::Fn(ps, _) => ps
                                    .iter()
                                    .map(|p| Param {
                                        name: String::new(),
                                        ty: Some(p.clone()),
                                        default: None,
                                        pos,
                                    })
                                    .collect(),
                                _ => vec![],
                            };
                            let ret = match &rt {
                                Type::Fn(_, r) => Some((**r).clone()),
                                _ => None,
                            };
                            return self.check_sig_call(&params, &ret, &arg_tys, pos, name);
                        }
                        return self.call_with_sig(Some(rt), arg_tys, pos);
                    }
                    // unknown-typed variable: still allow, return None
                    return None;
                }
                // 2. builtin
                if spec(name).is_some() || matches!(name.as_str(), "Some" | "Ok" | "Err") {
                    return self.check_builtin_call(name, arg_tys, pos);
                }
                // 3. module-level function
                if let Some(sig) = self.fns.get(name).cloned() {
                    return self.check_sig_call(&sig.params, &sig.ret, &arg_tys, pos, name);
                }
                if self.structs.contains_key(name) {
                    self.err(
                        format!("`{name}` is a struct: construct it with `{name} {{ field: value }}`"),
                        pos,
                    );
                    return None;
                }
                self.err(format!("undefined function `{name}`"), pos);
                None
            }
            ExprKind::Member(obj, name) => {
                let arg_tys2 = arg_tys;
                self.infer_member_call(obj, name, arg_tys2, pos)
            }
            _ => {
                let ft = self.infer_expr(callee);
                self.call_with_sig(ft, arg_tys, pos)
            }
        }
    }

    fn check_builtin_call(&mut self, name: &str, arg_tys: Vec<Option<Type>>, pos: Pos) -> Option<Type> {
        let Some(s) = spec(name) else {
            self.err(format!("unknown function `{name}`"), pos);
            return None;
        };
        if let Some(cap) = s.cap {
            if !self.caps.allows_cap(cap) {
                self.err(
                    format!(
                        "capability `{cap}` is required to use `{name}`, but it is not declared. Add `cap {cap}` at the top of the file"
                    ),
                    pos,
                );
            }
        }
        if arg_tys.len() < s.min || arg_tys.len() > s.max {
            let range = if s.min == s.max {
                format!("{}", s.min)
            } else if s.max == usize::MAX {
                format!("at least {}", s.min)
            } else {
                format!("{}..{}", s.min, s.max)
            };
            self.err(
                format!("`{name}` expects {range} argument(s), got {}", arg_tys.len()),
                pos,
            );
            return None;
        }
        // a few targeted checks
        match name {
            "reveal" => {
                if let Some(Some(t)) = arg_tys.first() {
                    let rt = self.resolve(t);
                    if !matches!(rt, Type::Secret(_) | Type::Any) {
                        self.err(
                            format!("`reveal` expects a Secret, found {}", rt.display()),
                            pos,
                        );
                    }
                }
            }
            "secret" => {
                if let Some(Some(t)) = arg_tys.first() {
                    if matches!(self.resolve(t), Type::Secret(_)) {
                        self.err("value is already a Secret", pos);
                    }
                }
            }
            _ => {}
        }
        let r = builtin_ret(name, &arg_tys)?;
        if matches!(r, Type::Any | Type::Nil) {
            // keep any/nil so callers aren't over-constrained
        }
        Some(r)
    }

    // ------------------------------------------------------------------
    // Module loading (type-level)
    // ------------------------------------------------------------------

    fn load_module(&mut self, rel: &str, grant: &CapSet, pos: Pos) -> ModuleInfo {
        let full = self.dir.join(rel);
        let canon = match std::fs::canonicalize(&full) {
            Ok(p) => p,
            Err(e) => {
                self.err(format!("cannot load module `{rel}`: {e}"), pos);
                return ModuleInfo::default();
            }
        };
        let key = (
            canon.clone(),
            format!(
                "{:?}|{:?}|{:?}|{}{}{}",
                grant.fs_read, grant.fs_write, grant.env, grant.time as u8, grant.rand as u8, grant.secret as u8
            ),
        );
        if let Some(info) = self.module_cache.get(&key) {
            return info.clone();
        }
        if self.module_stack.contains(&canon) {
            self.err(format!("circular module import: `{rel}`"), pos);
            return ModuleInfo::default();
        }
        let src = match std::fs::read_to_string(&canon) {
            Ok(s) => s,
            Err(e) => {
                self.err(format!("cannot read module `{rel}`: {e}"), pos);
                return ModuleInfo::default();
            }
        };
        let stmts = match parse(&src) {
            Ok(s) => s,
            Err(e) => {
                self.err(
                    format!("parse error in module `{rel}`: {}", e.msg),
                    pos,
                );
                return ModuleInfo::default();
            }
        };
        let mut decl = CapSet::none();
        for s in &stmts {
            if let StmtKind::Cap { cap, arg } = &s.kind {
                if let Err(m) = decl.allow(cap, arg.as_deref()) {
                    self.err(format!("in module `{rel}`: {m}"), s.pos);
                }
            }
        }
        for cap in ["fs.read", "fs.write", "env", "time", "rand", "secret.reveal"] {
            if decl.allows_cap(cap) && !grant.allows_cap(cap) {
                self.err(
                    format!(
                        "module `{rel}` declares capability `{cap}` which the host did not grant. Add it to `granting (...)`"
                    ),
                    pos,
                );
            }
        }
        let effective = decl.intersect(grant);
        let mut sub = Checker::new(
            canon.parent().unwrap_or_else(|| Path::new(".")),
        );
        sub.caps = effective;
        sub.module_stack = self.module_stack.clone();
        sub.module_stack.push(canon.clone());
        let mut stmts2 = stmts.clone();
        // sub-checker owns cap processing: strip top-level caps to avoid double-allow
        for s in stmts2.iter_mut() {
            if let StmtKind::Cap { .. } = s.kind {
                s.kind = StmtKind::Expr(Expr::new(ExprKind::Nil, s.pos));
            }
        }
        let report = sub.check(&stmts2);
        for e in report.errors {
            self.errors.push(CheckError {
                msg: format!("in module `{rel}`: {}", e.msg),
                pos,
            });
        }
        self.module_cache.insert(key, report.module.clone());
        report.module
    }
}

fn default_alias(path: &str) -> String {
    let stem = Path::new(path)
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

pub fn check_program(stmts: &[Stmt], dir: &Path) -> CheckReport {
    Checker::new(dir).check(stmts)
}
