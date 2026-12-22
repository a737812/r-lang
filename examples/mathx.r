// mathx.r — 一个带能力声明的模块（供 module_app.r 使用）

cap fs.read "examples/data/"

pub let VERSION = "1.0"

pub fn gcd(a: int, b: int) -> int {
    if b == 0 { abs(a) } else { gcd(b, a % b) }
}

pub fn lcm(a: int, b: int) -> int {
    if a == 0 || b == 0 { 0 } else { abs(a * b) / gcd(a, b) }
}

pub fn is_prime(n: int) -> bool {
    if n < 2 { return false }
    let mut i = 2
    while i * i <= n {
        if n % i == 0 { return false }
        i += 1
    }
    true
}

pub fn read_lines(path: str) -> [str]! {
    let text = fs.read(path)?
    Ok(text |> split("\n") |> filter(|l| len(trim(l)) > 0))
}

// 没有 pub 的函数对外不可见
fn internal_helper() -> int { 0 }
