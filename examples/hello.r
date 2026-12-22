// hello.r — a tour of R
// 运行: r run examples/hello.r

print("hello, R!")

// 不可变绑定（默认）与可变绑定
let lang = "R"
let mut count = 0
count += 1

// 一切皆表达式：if / match 都有值
let label = if count == 1 { "one" } else { "many" }
print("lang = {lang}, count = {label}")

// 管道：把数据从左往右流
let doubled = [1, 2, 3, 4, 5]
    |> filter(|x| x % 2 == 1)
    |> map(|x| x * 2)
    |> reverse()
print("doubled = {doubled}")

// 函数：参数与返回值可选地标注类型
fn square(x: int) -> int { x * x }
print("square(7) =", square(7))

// 可选类型：没有 null，只有 Option
let maybe: int? = Some(41)
let answer = (maybe ?? 0) + 1
print("answer = {answer}")

// 模式匹配
enum Shape { Circle(float), Rect(float, float), Dot }

fn area(s: Shape) -> float {
    match s {
        Shape.Circle(r) => 3.14159 * r * r,
        Shape.Rect(w, h) => w * h,
        Shape.Dot => 0.0,
    }
}

for s in [Shape.Circle(1.0), Shape.Rect(2.0, 3.0), Shape.Dot] {
    print("area = {round(area(s) * 100.0) / 100.0}")
}
