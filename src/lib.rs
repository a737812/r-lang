//! R language library: lexer, parser, static checker, interpreter.

pub mod ast;
pub mod builtins;
pub mod caps;
pub mod interp;
pub mod lexer;
pub mod parser;
pub mod typeck;
pub mod value;

use std::path::{Path, PathBuf};

use interp::Interp;
use typeck::CheckError;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A fully loaded program: AST + parsed module directory.
pub struct Program {
    pub stmts: Vec<ast::Stmt>,
    pub dir: PathBuf,
}

#[derive(Debug)]
pub enum RunError {
    Parse(parser::ParseError),
    Check(Vec<CheckError>),
    Runtime(interp::RErr),
    Io(String),
}

pub fn parse_file(path: &str) -> Result<Program, RunError> {
    let src = std::fs::read_to_string(path).map_err(|e| RunError::Io(format!("cannot read `{path}`: {e}")))?;
    let stmts = parser::parse(&src).map_err(RunError::Parse)?;
    let dir = Path::new(path)
        .parent()
        .map(|p| {
            if p.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                p.to_path_buf()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    Ok(Program { stmts, dir })
}

pub fn check_program(prog: &Program) -> Vec<CheckError> {
    typeck::check_program(&prog.stmts, &prog.dir).errors
}

pub fn run_program(prog: &Program, args: Vec<String>, audit: bool) -> Result<value::Value, interp::RErr> {
    let mut interp = Interp::new(args, prog.dir.clone(), audit);
    interp.run_program(&prog.stmts)
}

pub fn run_file(path: &str, args: Vec<String>, audit: bool) -> Result<value::Value, RunError> {
    let prog = parse_file(path)?;
    let errs = check_program(&prog);
    if !errs.is_empty() {
        return Err(RunError::Check(errs));
    }
    run_program(&prog, args, audit).map_err(RunError::Runtime)
}

pub fn format_check_errors(errs: &[CheckError], file: &str) -> String {
    errs.iter()
        .map(|e| format!("error: {}\n  --> {}:{}:{}", e.msg, file, e.pos.line, e.pos.col))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_run_error(e: &RunError, file: &str) -> String {
    match e {
        RunError::Parse(e) => e.render(file),
        RunError::Check(errs) => format_check_errors(errs, file),
        RunError::Runtime(e) => e.render(file),
        RunError::Io(m) => format!("error: {m}"),
    }
}
