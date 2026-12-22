// errors.r — Result 与 `?` 传播：没有异常，错误是值

fn parse_int(s: str) -> int! {
    int(s.trim())
}

fn sum_csv(line: str) -> int! {
    let mut total = 0
    for part in split(line, ",") {
        total += parse_int(part)?
    }
    Ok(total)
}

match sum_csv("1, 2, 3") {
    Ok(n) => print("sum = {n}"),
    Err(e) => print("error: {e}"),
}

match sum_csv("1, x, 3") {
    Ok(n) => print("sum = {n}"),
    Err(e) => print("error: {e}"),
}

// `??` 给 Option / Result 一个兜底值
let fallback = sum_csv("bad") ?? -1
print("fallback = {fallback}")

// 也可以手动构造 Result
fn divide(a: int, b: int) -> int! {
    if b == 0 {
        Err("division by zero")
    } else {
        Ok(a / b)
    }
}
print(divide(10, 2), divide(10, 0))
