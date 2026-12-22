// closures.r — 一等函数、闭包捕获、高阶函数

// lambda 与具名函数等价
let add = |a, b| a + b
print(add(2, 3))

// 闭包捕获外部变量（捕获的是定义时的绑定）
fn make_adder(n: int) -> fn(int) -> int {
    |x| x + n
}
let add10 = make_adder(10)
print(add10(5))

// 函数可以被柯里化地组合
let compose = |f, g| |x| f(g(x))
let inc = |x| x + 1
let dbl = |x| x * 2
print(compose(inc, dbl)(5))
print(compose(dbl, inc)(5))

// 用 map / filter / reduce 表达数据流
let nums = 1..=10
let result = nums
    |> filter(|n| n % 2 == 0)
    |> map(|n| n * n)
    |> reduce(0, |acc, n| acc + n)
print("sum of squares of even numbers 1..10 = {result}")

// 排序：自定义比较键
let people = [("Ada", 36), ("Linus", 55), ("Grace", 85)]
print(people |> sort_by(|p| p[1]))
print(people |> map(|p| p[0]) |> join(", "))
