# R 语言

> **R** 是一门用 **Rust** 实现的新语言（名字就是 **R**ust 的首字母），目标不是「做一个更好的脚本语言」，而是像 **C++ 改变了 C** 那样，从范式上升级「现代编程语言」这件事本身：
>
> **更强的上限 · 默认的安全与隐私 · 更强大的表达力 · 更简单的语法**

- 实现语言：Rust（零外部依赖，仅用标准库）
- 二进制体积：约 1 MB（release）
- 许可证：Apache-2.0
- 状态：v0.1.0 —— 词法/语法/静态检查/求值器/模块/能力沙箱/Secret 全部可用，附带 REPL 与完整测试

---

## 为什么是「C++ 之于 C」而不是「小修小补」

C 到 C++ 的升级不在于多几个库函数，而在于**把新的抽象直接写进语言**。R 对现代脚本/应用语言做同样的事 —— 以下能力全部是**语言级内建**，不是标准库约定：

| 能力 | 传统做法（需要自觉 / 靠库） | R 的做法（语言强制 / 内建） |
|---|---|---|
| **默认安全** | 可变是默认，全局作用域到处漏 | 绑定默认不可变，可变必须 `let mut`；值语义 + 结构共享，没有意外别名 |
| **安全与隐私** | 任何代码都能读文件/环境变量、打印任意数据 | **能力模型**（`cap`）静态+动态双重强制；**`Secret<T>`** 机密值默认脱敏 |
| **更强上限** | 脚本没有类型信息，错误都在运行时 | 渐进式静态检查：类型、函数签名、参数数量、返回值、未定义标识符在 `r check` 阶段全部报错 |
| **更强大** | `null`、异常、`switch` 只能凑合用 | `Option<T>` 无 `null`、`Result<T,E>` + `?`、代数数据类型 + 模式匹配、一等闭包、管道 `\|>`、UFCS 方法调用 |
| **语法更简单** | 分号、括号噪音、模板字符串要拼 | 无分号、换行即分隔、`"hi {name}"` 插值、`\|x\| x * 2` lambda、`x \|> f \|> g` 数据流 |

---

## 快速开始

```bash
# 构建
cargo build --release
# 产物：target/release/r

# 运行示例
./target/release/r run examples/hello.r

# 只做检查（不执行）
./target/release/r check examples/hello.r

# 直接求值 / 进入 REPL
./target/release/r eval '0..=10 |> filter(|x| x % 2 == 0) |> map(|x| x * x)'
./target/release/r repl
```

### 5 分钟语言速览

```r
// 模板字符串 + 不可变绑定
let lang = "R"
let mut count = 0
count += 1
print("hello, {lang}! count = {count}")

// 管道 + lambda + UFCS：数据从左往右流
let squares = 0..=10
    |> filter(|x| x % 2 == 0)
    |> map(|x| x * x)
print(squares)

// 函数：类型标注可选，标注后静态检查
fn fib(n: int) -> int {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

// 没有 null：只有 Option<T>，用 ?? 或 match 处理
let maybe: int? = Some(41)
let answer = (maybe ?? 0) + 1          // 42

// 代数数据类型 + 模式匹配
enum Shape { Circle(float), Rect(float, float), Dot }

fn area(s: Shape) -> float {
    match s {
        Shape.Circle(r) => 3.14159 * r * r,
        Shape.Rect(w, h) => w * h,
        Shape.Dot => 0.0,
    }
}

// 错误是值：Result + `?` 传播，没有异常
fn sum_csv(line: str) -> int! {
    let mut total = 0
    for part in line |> split(",") {
        total += int(trim(part))?
    }
    Ok(total)
}
```

---

## 核心特性

### 1. 能力安全：默认对世界一无所知

一个 R 程序，**没有 `cap` 声明就碰不到文件、环境变量、时钟、随机数**。这是编译期（`r check`）和运行时双重强制的，不是文档约定。

```r
cap fs.read "data/"        // 只能读 data/ 前缀下的文件
cap fs.write "data/"       // 只能写 data/ 前缀下的文件
cap env "MY_API_TOKEN"     // 只能读这一个环境变量
cap time
cap rand
cap secret.reveal          // 允许把 Secret 解包
```

```r
// 没有 cap fs.read 时，这行在 `r check` 阶段就报错：
let s = fs.read("data/notes.txt")
// error: capability `fs.read` is required to use `fs.read`, but it is not declared.
```

- **路径范围**：`cap fs.read "data/"` 只允许 `data/` 前缀；`../` 穿越在运行时被直接拒绝。
- **最小权限模块**：模块可以声明能力（申请），但**宿主必须显式授予**：

```r
use "./mathx.r" as math granting (fs.read)
// 不写 granting → 编译期报错：模块声明了 fs.read 但没有被授予
```

- **审计**：`r run --audit file.r` 会在每次使用能力时往 stderr 打一行 `[audit] fs.read data/notes.txt`。

### 2. 隐私内建：`Secret<T>`

```r
cap secret.reveal

let api_key = secret("sk-live-1234567890")

print(api_key)                 // ***
print("{api_key}")             // ***
print([api_key])               // [***]
print({ "token": api_key })    // {"token": ***}
str(api_key)                   // "***"
typeof(api_key)                // "Secret"

// 对 Secret 做运算 / 比较 / 取长度 / 索引 —— 编译期直接拒绝
// api_key + "x"  →  error: cannot operate on a Secret
// api_key == "a" →  error: cannot compare a Secret

// 只有 reveal() 能解包，需要 `cap secret.reveal`，并留下审计记录
let raw = reveal(api_key)      // "sk-live-1234567890"
```

> 设计原则：**机密值在类型系统里就不可泄漏**。把它打印、插值、放进容器、转字符串，结果永远是 `***`；想拿到明文必须显式声明能力再 `reveal`。

### 3. 值语义 + 不可变默认

- `let x = ...` 之后 `x = ...` 是编译错误，必须 `let mut x = ...`
- 列表/映射不可变：`push(xs, v)`、`set(m, k, v)`、`remove(m, k)` 返回**新值**，原值不变（Rc 结构共享，零拷贝路径）
- `xs[0] = 3` 是语法/检查错误：值语义下没有「原地改」
- 函数无法偷偷修改你传进去的数据 —— 没有意外别名

### 4. 类型系统：渐进式，标注即严格

- 不标注：`fn add(a, b) { a + b }` 依然可用（动态检查）
- 标注后静态检查：参数类型、返回类型、调用参数数量、字段名、枚举变体、`?` 所在函数返回值、`return` 类型一致性
- 复合类型：`[T]` 列表、`{K: V}` 映射、`(A, B)` 元组、`T?` Option、`T!` Result、`Secret<T>`、`fn(T) -> U`、`struct` / `enum` / `type` 别名
- 错误处理：`T!` = `Result<T, str>`；`expr?` 在失败时立即返回 `Err`；`??` 给 `Option`/`Result` 兜底值

### 5. 表达力：管道、模式匹配、闭包、ADT

```r
// 管道：x |> f(a)  ==  f(x, a)
"Hello, R World"
    |> trim()
    |> lower()
    |> split(" ")
    |> map(|w| upper(w))
    |> join("-")

// match：字面量 / 列表解构 / 结构体 / 枚举 / Option / Result / guard / or 模式
match xs {
    [] => 0,
    [x] => x,
    [x, ..rest] if x > 0 => x + len(rest),
    _ => -1,
}

// 闭包捕获 + 一等函数
fn make_adder(n: int) -> fn(int) -> int {
    |x| x + n
}
```

完整语法与内置函数列表见 [`docs/SPEC.md`](docs/SPEC.md)，设计取舍见 [`docs/DESIGN.md`](docs/DESIGN.md)。

---

## CLI

```
r <file.r> [args...]                运行程序
r run [--audit] <file.r> [args...]  运行程序（--audit 打印能力使用审计）
r check <file.r>                    只做静态检查：类型 + 能力 + 不可变性
r eval "<code>"                     求值一段代码
r repl                              交互式会话（支持多行续行）
r version                           版本
r help                              帮助
```

## 项目结构

```
src/
  lexer.rs      词法分析（含字符串插值）
  ast.rs        AST 定义
  parser.rs     递归下降语法分析
  typeck.rs     静态检查器（类型 / 能力 / 不可变性 / 模块）
  caps.rs       能力集合与路径范围逻辑
  value.rs      运行时值（Rc 不可变、Option/Result/Secret）
  interp.rs     树遍历求值器（模式匹配、模块、能力切换）
  builtins.rs   内置函数表 + 分发
  main.rs       CLI / REPL
examples/       10 个可运行示例
tests/          22 个端到端测试（语言 + 安全 + CLI）
docs/           SPEC.md 语言参考 / DESIGN.md 设计说明
```

## 测试

```bash
cargo test        # 单元测试 + 集成测试（含 CLI 冒烟测试）
```

CI 在 GitHub Actions 上对 Linux / macOS / Windows 运行 `cargo test` 并执行全部示例。

## 路线图

- [ ] 字节码编译 + 栈式 VM（性能上限）
- [ ] 结构化并发（任务 / 消息通道，无共享可变状态）
- [ ] 网络能力（`cap net "host"`）、进程能力（`cap exec`）
- [ ] 标准库模块化（JSON / 正则 / CSV），同样受能力约束
- [ ] 包管理器与模块签名

## License

[Apache-2.0](LICENSE)
