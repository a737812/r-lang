//! Command line interface for the R language.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use r_lang::interp::Interp;
use r_lang::parser;
use r_lang::value::Value;
use r_lang::{format_check_errors, format_run_error, RunError, VERSION};

const HELP: &str = r#"R — a language written in Rust: simpler, safer, stronger.

USAGE:
  r <file.r> [args...]            run a program
  r run [--audit] <file.r> [args...]
  r check <file.r>                type-check & capability-check without running
  r eval "<code>"                 evaluate an expression / program
  r repl                          interactive session
  r version                       print version
  r help                          show this help

FLAGS:
  --audit    print an audit log line to stderr every time a capability is used

FILE EXTENSION: .r
"#;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut audit = false;
    args.retain(|a| {
        if a == "--audit" {
            audit = true;
            false
        } else {
            true
        }
    });
    // Run the interpreter on a thread with a large stack so deeply recursive
    // programs do not depend on the process's default stack size.
    let handle = std::thread::Builder::new()
        .name("r-interpreter".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || run_cli(args, audit));
    let code = match handle {
        Ok(h) => h.join().unwrap_or(101),
        Err(_) => run_cli(Vec::new(), audit),
    };
    if code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(code as u8)
    }
}

fn run_cli(args: Vec<String>, audit: bool) -> i32 {
    if args.is_empty() {
        println!("{HELP}");
        return 0;
    }
    let code = match args[0].as_str() {
        "help" | "-h" | "--help" => {
            println!("{HELP}");
            0
        }
        "version" | "-v" | "--version" => {
            println!("R {VERSION} (built with Rust)");
            0
        }
        "check" => {
            if args.len() < 2 {
                eprintln!("usage: r check <file.r>");
                2
            } else {
                check_cmd(&args[1])
            }
        }
        "run" => {
            if args.len() < 2 {
                eprintln!("usage: r run <file.r> [args...]");
                2
            } else {
                run_cmd(&args[1], args[2..].to_vec(), audit)
            }
        }
        "eval" => {
            if args.len() < 2 {
                eprintln!("usage: r eval \"<code>\"");
                2
            } else {
                eval_cmd(&args[1..].join(" "), audit)
            }
        }
        "repl" => repl(audit),
        path => run_cmd(path, args[1..].to_vec(), audit),
    };
    code
}

fn check_cmd(path: &str) -> i32 {
    match r_lang::parse_file(path) {
        Err(RunError::Parse(e)) => {
            eprintln!("{}", e.render(path));
            1
        }
        Err(e) => {
            eprintln!("{}", format_run_error(&e, path));
            1
        }
        Ok(prog) => {
            let errs = r_lang::check_program(&prog);
            if errs.is_empty() {
                println!("ok: {path}");
                0
            } else {
                eprintln!("{}", format_check_errors(&errs, path));
                1
            }
        }
    }
}

fn run_cmd(path: &str, args: Vec<String>, audit: bool) -> i32 {
    match r_lang::run_file(path, args, audit) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("{}", format_run_error(&e, path));
            1
        }
    }
}

fn eval_cmd(code: &str, audit: bool) -> i32 {
    let stmts = match parser::parse(code) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e.render("<eval>"));
            return 1;
        }
    };
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let report = r_lang::typeck::check_program(&stmts, &dir);
    if !report.errors.is_empty() {
        eprintln!("{}", format_check_errors(&report.errors, "<eval>"));
        return 1;
    }
    let mut interp = Interp::new(Vec::new(), dir, audit);
    match interp.run_program(&stmts) {
        Ok(v) => {
            if !matches!(v, Value::Nil) {
                println!("{}", v.display(0));
            }
            0
        }
        Err(e) => {
            eprintln!("{}", e.render("<eval>"));
            1
        }
    }
}

fn repl(audit: bool) -> i32 {
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut interp = Interp::new(Vec::new(), dir, audit);
    let stdin = io::stdin();
    println!("R {VERSION} — 输入 :help 查看帮助，Ctrl-D 退出");
    let mut buf = String::new();
    loop {
        if buf.is_empty() {
            print!("r> ");
        } else {
            print!(".. ");
        }
        let _ = io::stdout().flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => {
                println!();
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
        if buf.is_empty() {
            let t = line.trim();
            if t == ":help" {
                println!("直接输入 R 代码；:quit 退出；多行输入会在块未闭合时自动续行。");
                continue;
            }
            if t == ":quit" || t == ":q" {
                break;
            }
            if t.is_empty() {
                continue;
            }
        }
        buf.push_str(&line);
        match parser::parse(&buf) {
            Ok(stmts) => {
                let code = std::mem::take(&mut buf);
                let _ = code;
                match interp.run_program(&stmts) {
                    Ok(v) => {
                        if !matches!(v, Value::Nil) {
                            println!("{}", v.display(0));
                        }
                    }
                    Err(e) => eprintln!("{}", e.render("<repl>")),
                }
            }
            Err(e) => {
                let msg = e.msg.as_str();
                let incomplete = msg.contains("end of file")
                    || msg.contains("unterminated")
                    || msg.contains("expected `}`");
                if !incomplete {
                    eprintln!("{}", e.render("<repl>"));
                    buf.clear();
                }
            }
        }
    }
    0
}

#[allow(dead_code)]
fn _unused(_: &Path) {}
