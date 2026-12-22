//! End-to-end tests for the R language.

use std::path::{Path, PathBuf};
use std::process::Command;

use r_lang::interp::Interp;
use r_lang::parser;
use r_lang::typeck;
use r_lang::value::Value;

fn eval_in(code: &str, dir: &Path) -> Result<Value, String> {
    let stmts = parser::parse(code).map_err(|e| format!("parse error: {} ({}:{})", e.msg, e.pos.line, e.pos.col))?;
    let report = typeck::check_program(&stmts, dir);
    if !report.errors.is_empty() {
        return Err(report
            .errors
            .iter()
            .map(|e| e.msg.clone())
            .collect::<Vec<_>>()
            .join("; "));
    }
    let mut it = Interp::new(vec![], dir.to_path_buf(), false);
    it.run_program(&stmts)
        .map_err(|e| format!("runtime error: {}", e.msg))
}

fn eval(code: &str) -> Result<Value, String> {
    eval_in(code, &std::env::current_dir().unwrap())
}

/// Evaluate code and return the printed form of the last expression.
fn ok(code: &str) -> String {
    match eval(code) {
        Ok(v) => v.to_print(),
        Err(e) => panic!("expected `{code}` to succeed, got: {e}"),
    }
}

fn err(code: &str) -> String {
    match eval(code) {
        Ok(v) => panic!("expected error, got value `{}`", v.display(0)),
        Err(e) => e,
    }
}


/// Escape a filesystem path so it can be embedded in an R double-quoted string.
fn r_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("r_lang_test_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(ok("1 + 2 * 3"), "7");
    assert_eq!(ok("(1 + 2) * 3"), "9");
    assert_eq!(ok("2 ** 10"), "1024");
    assert_eq!(ok("-2 ** 2"), "-4"); // -(2 ** 2), unary minus binds looser than `**`
    assert_eq!(ok("7 / 2"), "3");
    assert_eq!(ok("7.0 / 2"), "3.5");
    assert_eq!(ok("7 % 3"), "1");
    assert_eq!(ok("true && !false"), "true");
    assert_eq!(ok("1 < 2 && 2 <= 2 && 3 > 2 && 3 >= 3"), "true");
    assert_eq!(ok(r#"if 1 == 1 { "y" } else { "n" }"#), "y");
    assert_eq!(ok("1 + 2 == 3"), "true");
}

#[test]
fn strings_and_templates() {
    assert_eq!(ok(r#""a" + "b""#), "ab");
    assert_eq!(ok(r#"let x = 5
"x = {x}, x+1 = {x + 1}""#), "x = 5, x+1 = 6");
    assert_eq!(ok(r#""{ {"k": 1}["k"] }""#), "1");
    assert_eq!(ok(r#""\{not interpolated\}""#), "{not interpolated}");
    assert_eq!(ok(r#""hello".upper()"#), "HELLO");
    assert_eq!(ok(r#""  hi  ".trim()"#), "hi");
    assert_eq!(ok(r#""a,b,c" |> split(",") |> join("-")"#), "a-b-c");
    assert_eq!(ok(r#""abc" |> chars() |> reverse() |> join("")"#), "cba");
    assert_eq!(ok(r#""hello world" |> replace("world", "R")"#), "hello R");
    assert_eq!(ok(r#""abc" * 3"#), "abcabcabc");
    assert_eq!(ok(r#""abcdef" |> slice(1, 4)"#), "bcd");
    assert_eq!(ok(r#""R is great" |> index_of("great")"#), "5");
    assert_eq!(ok(r#""R is great" |> index_of("nope")"#), "-1");
}

#[test]
fn lists_maps_pipes() {
    assert_eq!(ok("[1, 2, 3] |> map(|x| x * x)"), "[1, 4, 9]");
    assert_eq!(ok("[1, 2, 3, 4] |> filter(|x| x % 2 == 0)"), "[2, 4]");
    assert_eq!(ok("[1, 2, 3] |> reduce(0, |a, b| a + b)"), "6");
    assert_eq!(ok("[3, 1, 2] |> sort()"), "[1, 2, 3]");
    assert_eq!(ok("[1, 2, 3, 4] |> sort_by(|v| -v)"), "[4, 3, 2, 1]");
    assert_eq!(ok("[5, 1, 3] |> reverse()"), "[3, 1, 5]");
    assert_eq!(ok("0..4"), "[0, 1, 2, 3]");
    assert_eq!(ok("0..=3"), "[0, 1, 2, 3]");
    assert_eq!(ok("[1, 2, 3][0]"), "1");
    assert_eq!(ok("[1, 2, 3][-1]"), "3");
    assert_eq!(ok("let m = { \"a\": 1, \"b\": 2 }\nm[\"b\"] + len(m)"), "4");
    assert_eq!(ok("let m = { \"a\": 1 }\nm |> set(\"b\", 2) |> keys()"), r#"["a", "b"]"#);
    assert_eq!(ok("let m = { \"a\": 1 }\nm |> remove(\"a\") |> len()"), "0");
    assert_eq!(ok("let m = { \"a\": 1 }\nm"), r#"{"a": 1}"#);
    assert_eq!(ok("let m = { \"a\": 1 }\nlet _ = set(m, \"b\", 2)\nlen(m)"), "1");
    // immutable value semantics: push returns a new list, original untouched
    assert_eq!(ok("let xs = [1]\nlet ys = push(xs, 2)\n[xs |> len(), ys |> len()]"), "[1, 2]");
    assert_eq!(ok("[[1, 2], [3]] |> flatten()"), "[1, 2, 3]");
    assert_eq!(ok("[1, 2, 1] |> unique()"), "[1, 2]");
    assert_eq!(ok("[1, 2, 3] |> any(|x| x > 2)"), "true");
    assert_eq!(ok("[1, 2, 3] |> all(|x| x > 2)"), "false");
    assert_eq!(ok("[1, 2, 3] |> find(|x| x == 2)"), "Some(2)");
    assert_eq!(ok("first([])"), "None");
    assert_eq!(ok("[1, 2] |> zip([\"a\", \"b\"])"), "[(1, \"a\"), (2, \"b\")]");
    assert_eq!(ok("[10, 20, 30] |> enumerate()"), "[(0, 10), (1, 20), (2, 30)]");
    assert_eq!(ok("1..=5 |> take(2)"), "[1, 2]");
    assert_eq!(ok("1..=5 |> drop(3)"), "[4, 5]");
    assert_eq!(ok("sum([1, 2, 3])"), "6");
    assert_eq!(ok("mean([1, 2, 3, 4])"), "2.5");
    assert_eq!(ok("get({\"a\": 1}, \"z\", 9)"), "9");
    assert_eq!(ok("get({\"a\": 1}, \"a\")"), "Some(1)");
}

#[test]
fn functions_closures_recursion() {
    assert_eq!(
        ok("fn fact(n: int) -> int { if n <= 1 { 1 } else { n * fact(n - 1) } }\nfact(10)"),
        "3628800"
    );
    assert_eq!(ok("let add = |a, b| a + b\nadd(2, 3)"), "5");
    assert_eq!(ok("fn f(x: int, y: int = 10) -> int { x + y }\n[f(1), f(1, 2)]"), "[11, 3]");
    assert_eq!(
        ok("fn counter() -> fn() -> int {\n  let mut n = 0\n  fn() { n += 1; n }\n}\nlet c = counter()\n[c(), c(), c()]"),
        "[1, 2, 3]"
    );
    assert_eq!(ok("let compose = fn(f, g) { |x| f(g(x)) }\ncompose(|x| x + 1, |x| x * 2)(5)"), "11");
    // closures capture per-iteration bindings
    assert_eq!(
        ok("fn make() {\n  let mut fs = []\n  for i in 0..3 {\n    fs = push(fs, fn() { i })\n  }\n  fs |> map(|f| f())\n}\nmake()"),
        "[0, 1, 2]"
    );
}

#[test]
fn adts_and_patterns() {
    let src = r#"
enum Shape { Circle(float), Rect(float, float), Dot }

fn area(s: Shape) -> float {
    match s {
        Shape.Circle(r) => r * r,
        Shape.Rect(w, h) => w * h,
        Shape.Dot => 0.0,
    }
}
[area(Shape.Circle(3.0)), area(Shape.Rect(2.0, 5.0)), area(Shape.Dot)]
"#;
    assert_eq!(ok(src), "[9.0, 10.0, 0.0]");

    let src = r#"
struct P { x: int, y: int }
let p = P { x: 1, y: 2 }
match p {
    P { x, y } => x * 10 + y,
}
"#;
    assert_eq!(ok(src), "12");

    assert_eq!(ok("match [1, 2, 3] { [] => 0, [x] => x, [x, ..rest] => x + len(rest) }"), "3");
    assert_eq!(ok("match Some(4) { Some(v) => v * 2, None => 0 }"), "8");
    assert_eq!(ok("match None { Some(v) => v, None => -1 }"), "-1");
    assert_eq!(ok("match Ok(3) { Ok(v) => v, Err(_) => 0 }"), "3");
    assert_eq!(ok("match Err(\"bad\") { Ok(v) => v, Err(e) => \"error: {e}\" }"), "error: bad");
    assert_eq!(
        ok("match (1, 2) { (0, _) => \"a\", (x, y) if x + y == 3 => \"b\", _ => \"c\" }"),
        "b"
    );
    assert_eq!(ok("match 5 { 1 | 5 => \"one or five\", _ => \"other\" }"), "one or five");
    // uppercase bindings are allowed in `let`
    assert_eq!(ok("let N = 10\nN * 2"), "20");
    // let-destructuring
    assert_eq!(ok("let [a, [b, c]] = [1, [2, 3]]\na + b + c"), "6");
    assert_eq!(ok("let Some(v) = Some(9)\nv"), "9");
}

#[test]
fn error_handling() {
    let src = r#"
fn safe_div(a: int, b: int) -> int! {
    if b == 0 { Err("division by zero") } else { Ok(a / b) }
}
fn chain(a: int, b: int) -> int! {
    let q = safe_div(a, b)?
    Ok(q * 2)
}
[chain(10, 2), chain(10, 0)]
"#;
    assert_eq!(ok(src), "[Ok(10), Err(\"division by zero\")]");

    assert_eq!(ok("int(\"42\")"), "Ok(42)");
    assert_eq!(ok("int(\"x\") |> is_err()"), "true");
    assert_eq!(ok("match int(\"x\") { Ok(n) => n, Err(_) => -1 }"), "-1");
    assert_eq!(ok("let o: int? = None\no ?? 7"), "7");
    assert_eq!(ok("let o: int? = Some(3)\no ?? 7"), "3");
    assert_eq!(ok("Ok(1) ?? 9"), "1");
    assert_eq!(ok("Err(\"x\") ?? 9"), "9");

    // `?` outside a Result-returning function is rejected statically
    assert!(err("fn f() -> int { let x = int(\"1\")?\n x }").contains("must return Result or Option"));
    assert!(err("let x = Ok(1)?").contains("inside a function"));
}

#[test]
fn static_safety() {
    assert!(err("let x = 1\nx = 2").contains("immutable"));
    assert!(err("let x = \"a\" + 1").contains("cannot add"));
    assert!(err("fn f(n: int) -> int { n }\nf(\"x\")").contains("expects int"));
    assert!(err("fn f() -> int { \"s\" }").contains("declared return type"));
    assert!(err("print(no_such_fn(1))").contains("undefined function"));
    assert!(err("let a = [1, 2]\na[0] = 3").contains("immutable"));
    assert!(err("let a = 1\na.bogus()").contains("undefined function"));
    assert!(err("let n: int = \"str\"").contains("type mismatch"));
    assert!(err("fn f(a: int) -> int { a }\nf()").contains("expects"));
}

#[test]
fn runtime_errors_are_reported() {
    assert!(err("1 / 0").contains("division by zero"));
    assert!(err("[1, 2][5]").contains("out of bounds"));
    assert!(err("match 3 { 1 => \"a\" }").contains("no match arm"));
    assert!(err("panic(\"boom\")").contains("boom"));
    assert!(err("assert(1 == 2, \"nope\")").contains("nope"));
    assert!(err("fn f(n: int) -> int { f(n + 1) }\nf(0)").contains("recursion"));
}

#[test]
fn capability_is_required_statically() {
    let e = err("let s = fs.read(\"x\")");
    assert!(e.contains("capability `fs.read` is required"), "{e}");
    let e = err("let t = time.now()");
    assert!(e.contains("capability `time` is required"), "{e}");
    let e = err("let s = secret(\"a\")\nreveal(s)");
    assert!(e.contains("capability `secret.reveal` is required"), "{e}");
    let e = err("env.get(\"HOME\")");
    assert!(e.contains("capability `env` is required"), "{e}");
    let e = err("rand.int(0, 10)");
    assert!(e.contains("capability `rand` is required"), "{e}");
    let e = err("fs.write(\"a\", \"b\")");
    assert!(e.contains("capability `fs.write` is required"), "{e}");
}

#[test]
fn capability_scoping_at_runtime() {
    let dir = temp_dir("caps");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/in.txt"), "inside").unwrap();
    std::fs::write(dir.join("outside.txt"), "outside").unwrap();

    let data_dir = dir.join("data");
    let data_prefix = r_path(&data_dir.join("in.txt"));
    let data_prefix = data_prefix[..data_prefix.len() - "in.txt".len()].to_string();
    let in_file = r_path(&data_dir.join("in.txt"));
    let outside = r_path(&dir.join("outside.txt"));
    let traversal = format!("{data_prefix}..{}outside.txt", std::path::MAIN_SEPARATOR);
    let out_file = r_path(&data_dir.join("out.txt"));

    let code = format!(
        "cap fs.read \"{data_prefix}\"\nmatch fs.read(\"{in_file}\") {{ Ok(s) => s, Err(e) => e }}"
    );
    assert_eq!(eval_in(&code, &dir).unwrap().to_print(), "inside");

    // reading outside the declared prefix is a hard runtime error
    let code = format!("cap fs.read \"{data_prefix}\"\nfs.read(\"{outside}\")");
    let e = eval_in(&code, &dir).unwrap_err();
    assert!(e.contains("outside the scope"), "{e}");

    // path traversal is rejected
    let code = format!("cap fs.read \"{data_prefix}\"\nfs.read(\"{traversal}\")");
    let e = eval_in(&code, &dir).unwrap_err();
    assert!(e.contains("traversal"), "{e}");

    // write capability
    let code = format!(
        "cap fs.read \"{data_prefix}\"\ncap fs.write \"{data_prefix}\"\nmatch fs.write(\"{out_file}\", \"ok\") {{ Ok(_) => \"written\", Err(e) => e }}"
    );
    assert_eq!(eval_in(&code, &dir).unwrap().to_print(), "written");
    assert_eq!(std::fs::read_to_string(dir.join("data/out.txt")).unwrap(), "ok");

    // env is restricted to named variables
    let code = r#"
cap env "PATH"
match env.get("PATH") { Some(_) => true, None => false }
"#;
    assert_eq!(eval_in(code, &dir).unwrap().to_print(), "true");
    let code = r#"
cap env "PATH"
env.get("HOME")
"#;
    assert!(eval_in(code, &dir).unwrap_err().contains("not covered"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn secrets_are_redacted_by_default() {
    assert_eq!(ok("secret(\"sk-123\")"), "***");
    assert_eq!(ok("let k = secret(\"sk-123\")\nstr(k)"), "***");
    assert_eq!(ok("let k = secret(\"sk-123\")\n\"key={k}\""), "key=***");
    assert_eq!(ok("let k = secret(\"sk-123\")\n[k]"), "[***]");
    assert_eq!(ok("let k = secret(\"sk-123\")\n{\"k\": k}"), "{\"k\": ***}");
    assert_eq!(ok("let k = secret(\"sk-123\")\n[typeof(k), is_secret(k), len(str(k))]"), "[\"Secret\", true, 3]");

    // secrets cannot leak through operators or comparisons
    let e = err("let k = secret(\"a\")\nk + \"b\"");
    assert!(e.contains("Secret"), "{e}");
    let e = err("let k = secret(\"a\")\nk == \"a\"");
    assert!(e.contains("Secret"), "{e}");
    let e = err("let k = secret(\"a\")\nlen(k)");
    assert!(e.contains("Secret"), "{e}");
    let e = err("let k = secret([1, 2])\nk[0]");
    assert!(e.contains("Secret"), "{e}");

    // reveal needs the capability and returns the plain value
    assert_eq!(ok("cap secret.reveal\nlet k = secret(\"abc\")\nreveal(k)"), "abc");
    assert!(err("let k = secret(\"abc\")\nreveal(k)").contains("capability"));
}

#[test]
fn modules_and_least_privilege() {
    let dir = temp_dir("mods");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data/file.txt"), "hello module").unwrap();
    let data_prefix = r_path(&dir.join("data").join("file.txt"));
    let data_prefix = data_prefix[..data_prefix.len() - "file.txt".len()].to_string();
    let data_file = r_path(&dir.join("data").join("file.txt"));
    let lib_src = format!(
        r#"
cap fs.read "{data_prefix}"

pub let NAME = "lib"

pub fn greet(who: str) -> str {{
    "hi {{who}}"
}}

pub fn load() -> str! {{
    let s = fs.read("{data_file}")?
    Ok(s.trim())
}}

fn hidden() -> int {{ 1 }}
"#
    );
    std::fs::write(dir.join("lib.r"), lib_src).unwrap();

    let code = r#"
use "./lib.r" as lib granting (fs.read)
[lib.NAME, lib.greet("R"), lib.load()]
"#;
    assert_eq!(eval_in(code, &dir).unwrap().display(0), r#"["lib", "hi R", Ok("hello module")]"#);

    // without granting, the module cannot get its declared capability
    let e = eval_in("use \"./lib.r\" as lib", &dir).unwrap_err();
    assert!(e.contains("did not grant"), "{e}");

    // private items are not exported
    let e = eval_in("use \"./lib.r\" as lib granting (fs.read)\nlib.hidden()", &dir).unwrap_err();
    assert!(e.contains("no public function"), "{e}");

    // granting a capability the module did not declare is harmless but useless
    let e = eval_in("use \"./lib.r\" as lib\ntime.now()", &dir).unwrap_err();
    assert!(e.contains("capability `time`"), "{e}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_smoke() {
    let bin = env!("CARGO_BIN_EXE_r");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    let out = Command::new(bin)
        .arg("run")
        .arg(root.join("examples/hello.r"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("hello, R!"), "{stdout}");
    assert!(stdout.contains("answer = 42"), "{stdout}");

    let out = Command::new(bin).arg("eval").arg("1 + 2 * 3").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "7");

    // static capability rejection → non-zero exit, message on stderr
    let out = Command::new(bin)
        .arg("eval")
        .arg("fs.read(\"x\")")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("capability `fs.read`"));

    let out = Command::new(bin).arg("version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("R 0.1.0"));
}

#[test]
fn all_examples_pass_check() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for entry in std::fs::read_dir(root.join("examples")).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) != Some("r") {
            continue;
        }
        if p.file_name().and_then(|n| n.to_str()) == Some("mathx.r") {
            continue; // library module, not a standalone program
        }
        let prog = r_lang::parse_file(p.to_str().unwrap()).unwrap_or_else(|e| {
            panic!("parse {:?} failed: {:?}", p, e);
        });
        let errs = r_lang::check_program(&prog);
        assert!(errs.is_empty(), "{:?}: {:?}", p, errs.iter().map(|e| e.msg.clone()).collect::<Vec<_>>());
    }
}
