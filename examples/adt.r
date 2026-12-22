// adt.r — struct / enum / 模式匹配

struct Point { x: int, y: int }

enum Expr {
    Num(float),
    Add(Expr, Expr),
    Mul(Expr, Expr),
}

struct User { name: str, score: int }

// 递归的代数数据类型
fn eval(e: Expr) -> float {
    match e {
        Expr.Num(n) => n,
        Expr.Add(a, b) => eval(a) + eval(b),
        Expr.Mul(a, b) => eval(a) * eval(b),
    }
}

let e = Expr.Add(Expr.Num(1.0), Expr.Mul(Expr.Num(2.0), Expr.Num(3.0)))
print("eval = {eval(e)}")

// 结构体字段访问与模式解构
let p = Point { x: 3, y: 4 }
print(p, "x = {p.x}")

let origin: Point = p
match origin {
    Point { x: 0, y: 0 } => print("origin"),
    Point { x, y } => print("({x}, {y})"),
}

// 列表解构
fn head_or_zero(xs: [int]) -> int {
    match xs {
        [] => 0,
        [h, ..] => h,
    }
}
print(head_or_zero([7, 8, 9]), head_or_zero([]))

// 带 guard 的匹配
fn classify(n: int) -> str {
    match n {
        n if n < 0 => "negative",
        0 => "zero",
        n if n % 2 == 0 => "positive even",
        _ => "positive odd",
    }
}
print([-3, 0, 4, 5] |> map(classify) |> join(" | "))
