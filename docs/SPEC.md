# R 语言参考（SPEC）

版本 0.1.0。本文档描述 R 的完整语法、语义、类型、能力模型与内置函数。

---

## 1. 词法

### 1.1 注释

- 行注释：`// ...`
- 块注释：`/* ... */`，可嵌套

### 1.2 标识符与关键字

标识符：`[A-Za-z_][A-Za-z0-9_]*`。

关键字（不可作变量名）：

```
let  mut  fn  pub  cap  use  as  granting
if  else  match  while  for  in  return  break  continue
true  false  nil  struct  enum  type
and  or  not
```

约定：**类型/变体/结构体名用大写开头**，变量与函数用小写开头。大写开头在 `match` 模式里是枚举变体，在 `let` / `for` 模式里是普通绑定。

### 1.3 字面量

| 类型 | 例子 |
|---|---|
| int（64 位有符号） | `42`、`1_000_000`、`0xFF`、`0b1010`、`0o17` |
| float（64 位） | `3.14`、`1e9`、`2.5e-3` |
| str | `"hello"`，支持转义 `\n \t \r \0 \\ \" \{ \}` |
| bool | `true`、`false` |
| nil | `nil`（unit，仅一个值） |

**字符串插值**：`"x = {expr}"`，`{{` / `}}` 输出字面花括号，`\{` 同样输出 `{`。
插值里若是 `Secret`，会按脱敏规则输出 `***`。

### 1.4 运算符（优先级从低到高）

| 级别 | 运算符 | 结合性 |
|---|---|---|
| 1 | `=` `+=` `-=` `*=` `/=` `%=` | 右 |
| 2 | `\|>` | 左 |
| 3 | `??` | 左 |
| 4 | `\|\|` `or` | 左 |
| 5 | `&&` `and` | 左 |
| 6 | `==` `!=` `<` `<=` `>` `>=` | 左 |
| 7 | `..` `..=` | 非结合 |
| 8 | `+` `-` | 左 |
| 9 | `*` `/` `%` | 左 |
| 10 | `**` | 右（绑定比一元负号紧：`-2 ** 2 == -(2 ** 2) == -4`） |
| 11 | `-` `!` `not`（前缀）、`as`（后缀） | — |
| 12 | `.` `[]` `()` `?`（后缀） | 左 |

**换行续行**：换行后面紧跟 `|>`、`.`、`??`、`&&`、`||` 时不会结束语句，因此链式调用可以一行一写。

---

## 2. 语句与声明

```ebnf
program   = { stmt }
stmt      = cap_decl | use_decl | fn_decl | let_decl | struct_decl | enum_decl
          | type_alias | while_stmt | for_stmt | return_stmt | break | continue | expr
cap_decl  = "cap" cap_name [ string ]
cap_name  = ident { "." ident }          (* fs.read, fs.write, env, time, rand, secret.reveal *)
use_decl  = "use" string [ "as" ident ] [ "granting" "(" [ cap_name { "," cap_name } ] ")" ]
fn_decl   = "pub"? "fn" ident "(" [ params ] ")" [ "->" type ] block
params    = param { "," param }
param     = ident [ ":" type ] [ "=" expr ]
let_decl  = "pub"? "let" "mut"? pattern [ ":" type ] "=" expr
struct_decl = "pub"? "struct" ident "{" [ field { "," field } ] "}"
field     = ident ":" type
enum_decl = "pub"? "enum" ident "{" [ variant { "," variant } ] "}"
variant   = ident [ "(" [ type { "," type } ] ")" ]
type_alias = "pub"? "type" ident "=" type
while_stmt = "while" expr block
for_stmt  = "for" pattern "in" expr block
return_stmt = "return" [ expr ]
block     = "{" { stmt } "}"
```

- 语句之间用换行或 `;` 分隔；`;` 也可写在同一行。
- 块的值是块内最后一条表达式语句的值；其他语句（`let`、`while` 等）的值为 `nil`。
- 声明顺序：`fn` 可以先使用后定义（模块级函数相互递归可用）。
- `let` 必须带初始化器。

### 2.1 表达式

```ebnf
expr      = assign
assign    = pipe (("=" | "+=" | "-=" | "*=" | "/=" | "%=") assign)?
pipe      = coalesce { "|>" postfix }
coalesce  = or { "??" or }
or        = and { ("||" | "or") and }
and       = cmp { ("&&" | "and") cmp }
cmp       = range { ("==" | "!=" | "<" | "<=" | ">" | ">=") range }
range     = add [ (".." | "..=") add ]
add       = mul { ("+" | "-") mul }
mul       = unary { ("*" | "/" | "%") unary }
unary     = ("-" | "!" | "not") unary | pow
pow       = as { "**" unary }
as        = postfix { "as" type_atom }
postfix   = primary { "." ident | "(" args ")" | "[" expr "]" | "?" }
primary   = int | float | string | "true" | "false" | "nil"
          | ident
          | "(" expr ")" | "(" expr "," exprs ")"         (* 元组 *)
          | "[" [ exprs ] "]"                            (* 列表 *)
          | "{" [ expr ":" expr { "," ... } ] "}"        (* 映射 *)
          | "|" params "|" expr                          (* lambda *)
          | "fn" "(" params ")" [ "->" type ] block      (* 匿名函数 *)
          | "if" expr block [ "else" (if_expr | block) ]
          | "match" expr "{" { arm } "}"
          | ident "{" [ ident ":" expr { "," ... } ] "}" (* 结构体字面量，名字须大写开头 *)
arm       = pattern [ "if" expr ] "=>" (expr | block)
```

语义要点：

- **赋值**：只能赋给 `let mut` 声明的变量。对字段/下标的赋值在**解析期**就报错（值语义不可变；请用 `set(xs, i, v)` 返回新值）。
- **管道** `a |> f(b)` 等价于 `f(a, b)`；`a |> f` 等价于 `f(a)`；`a |> m.f(b)` 等价于 `m.f(a, b)`。
- **UFCS**：`x.f(a)` 在 `x` 没有成员 `f` 时等价于 `f(x, a)`，因此 `[1,2].map(|x| x*2)` 与 `map([1,2], |x| x*2)` 等价。成员查找顺序：Map 键 → Struct 字段 → 模块导出 → 枚举变体 → 全局函数（UFCS）。
- **`??`**：左侧为 `None` / `Err(_)` / `nil` 时取右侧；为 `Some(v)` / `Ok(v)` 时解包为 `v`；其余值原样返回。
- **`?`**：`Ok(v)` / `Some(v)` → 解包为 `v`；`Err(e)` / `None` → 当前函数立即返回该 `Err` / `None`。只允许在返回 `T!` / `T?`（或未标注返回类型）的函数内使用。`?` 不会自动把普通值包成 `Ok`，返回 `T!` 的函数必须显式返回 `Ok(...)` / `Err(...)`。
- **`..` / `..=`**：产生 int 列表（`0..4 == [0,1,2,3]`，`0..=3 == [0,1,2,3]`）；上限 10,000,000 个元素。
- **`if` / `match` 是表达式**，有值。
- **`match`** 没有匹配项时是运行时错误（不会静默返回 `nil`）。
- **条件**必须是 `bool`（`if` / `while` / guard / `filter` 等），不做隐式 truthy。
- **`as` 转换**：`int` / `float` / `bool` / `str` 之间；`int`/`float` 的 `as` 失败是运行时错误（解析失败请用 `int(s)` 返回 `Result`）。
- **`for`** 可迭代：list、tuple、str（逐字符）、map（产出 `(key, value)` 元组）。每次迭代新建作用域，闭包捕获的是当次迭代的绑定。

### 2.2 模式（Pattern）

| 模式 | 匹配 |
|---|---|
| `_` | 任意值，不绑定 |
| `x` / `mut x` | 绑定（大写开头在 `let`/`for` 里同样是绑定） |
| `0` `"a"` `true` `nil` | 字面量 |
| `[a, b]` / `[a, ..rest]` / `[]` | 列表及其长度 / 剩余部分 |
| `(a, b)` | 元组 |
| `Some(p)` / `None` | Option |
| `Ok(p)` / `Err(p)` | Result |
| `Color.Red` / `Color.Red(r, g, b)` / `Red`（match 中） | 枚举变体 |
| `Point { x, y }` / `Point { x: px, .. }` | 结构体（`..` 允许忽略多余字段） |
| `p1 \| p2` | 或模式 |

### 2.3 类型

```ebnf
type      = type_atom { "?" | "!" }
type_atom = "int" | "float" | "bool" | "str" | "nil" | "any"
          | "[" type "]"                        (* 列表 *)
          | "{" type ":" type "}"               (* 映射 *)
          | "(" type { "," type } ")"           (* 元组 *)
          | "fn" "(" [ type { "," type } ] ")" [ "->" type ]
          | "Secret" "<" type ">"
          | "Option" "<" type ">" | "Result" "<" type "," type ">"
          | "List" "<" type ">"
          | ident                               (* 结构体 / 枚举 / type 别名 *)
```

- `T?` = `Option<T>`；`T!` = `Result<T, str>`。
- 函数参数、返回类型、`let` 绑定、结构体字段、枚举变体都可以标注；不标注即 `any`（运行时检查）。
- `int` 可隐式当作 `float` 使用。

---

## 3. 类型检查

`r check file.r` 或 `r run` 之前都会执行静态检查。检查项：

1. **未定义标识符 / 函数**
2. **参数数量**（含默认参数）与**参数类型**（已知类型时）
3. **返回值类型**：`return expr` 与函数体最终表达式
4. **表达式类型**：算术、比较、逻辑、字段访问、下标、结构体字面量的字段完整性与类型
5. **不可变性**：给非 `mut` 绑定赋值
6. **`?` 的使用位置**：必须位于返回 `Result` / `Option` 的函数内
7. **能力**：使用受能力保护的内置函数前必须已 `cap` 声明
8. **Secret**：对 Secret 做运算、比较、取长度、下标、枚举等操作直接拒绝
9. **模块**：导入模块的存在性、公开成员、是否授予模块声明的能力

检查器采用「渐进式」策略：任何类型未知（`any`）的地方不做误报，把验证交给运行时。

---

## 4. 能力模型（Capabilities）

### 4.1 能力列表

| 声明 | 授予的操作 | 可限定范围 |
|---|---|---|
| `cap fs.read` / `cap fs.read "data/"` | `fs.read` `fs.exists` `fs.list` | 路径前缀（可多次声明累积） |
| `cap fs.write` / `cap fs.write "out/"` | `fs.write` `fs.append` | 路径前缀 |
| `cap env` / `cap env "NAME"` | `env.get` | 环境变量名白名单 |
| `cap time` | `time.now` `time.now_ms` | — |
| `cap rand` | `rand.int` `rand.float` | — |
| `cap secret.reveal` | `reveal` | — |

### 4.2 规则

1. **默认拒绝**：没有声明的能力，对应函数在静态检查阶段就报错（即使绕过检查，运行时也会再次拒绝）。
2. **范围限定**：带路径前缀/变量名的能力只覆盖该前缀/名字；受限模式下路径中不允许出现 `..`；越界路径是**不可恢复的运行时错误**（安全违规直接中止，而不是返回 `Err`）。
3. **模块最小权限**：模块文件内的 `cap` 是「申请」，宿主 `use ... granting (...)` 是「授予」。生效能力 = 申请 ∩ 授予；模块申请了但宿主没授予 → 加载期报错。
4. **闭包携带能力**：函数/闭包记住定义时所在模块的能力集，调用时按其能力集执行（不会因被传给别的模块而提权）。
5. **审计**：`--audit` 将每次能力使用写入 stderr。

### 4.3 文件系统语义

- 相对路径相对于**进程当前工作目录**解析。
- 文件读取失败（不存在、权限等）返回 `Err(msg)`（可恢复）；能力违规是硬错误。

---

## 5. Secret

- 构造：`secret(v)` → `Secret<T>`。
- `reveal(s)` → 解包，需要 `cap secret.reveal`。
- `is_secret(v)` → `bool`。

脱敏规则（无论嵌套多深）：

| 操作 | 结果 |
|---|---|
| `print(s)` / `str(s)` / `"{s}"`（插值） | `***` |
| 放进 list / map / struct / tuple | 该位置显示 `***` |
| `typeof(s)` | `"Secret"`（不泄漏内容） |
| `len(s)`、`s[0]`、`s + x`、`s == x`、`x < s`、`sum([s])`、`fs.write(p, s)` | 编译期拒绝或写出 `***` |

> 说明：`join([secret("a"), "b"], "-")` 使用元素的打印形式，因此得到 `***-b`，不会泄漏。

---

## 6. 内置函数

内置函数既可以直接调用，也可以作为 UFCS 方法调用（`len(xs)` ≡ `xs.len()`）。

### 核心
`print(...)`（空格分隔 + 换行）、`len(x)`、`typeof(x)`、`str(x)`、`int(x) -> int!`、`float(x) -> float!`、`bool(x)`、`assert(cond, msg?)`、`panic(msg)`、`args() -> [str]`、`range(a, b?) -> [int]`

### 数学
`abs` `min(a,b)` `max(a,b)` `floor` `ceil` `round` `sqrt` `pow(a,b)` `sin` `cos` `log` `exp` `sum(list)` `mean(list)`；常量 `PI`、`E`

### 字符串
`upper` `lower` `trim` `split(s, sep)` `join(list, sep)` `replace(s, from, to)` `starts_with` `ends_with` `contains(container, item)` `chars(s)` `index_of(s, sub)` `slice(x, start, end?)` `repeat(s, n)`

### 列表（全部返回新列表）
`push(list, x)` / `append`、`concat(a, b)`、`map(list, f)`、`filter(list, f)`、`reduce(list, init, f)`、`each(list, f)`、`sort(list)`、`sort_by(list, f)`、`reverse(list)`、`zip(a, b)`、`enumerate(list)`、`flatten(list)`、`flat_map(list, f)`、`unique(list)`、`first(list) -> T?`、`last(list) -> T?`、`take(list, n)`、`drop(list, n)`、`any(list, f)`、`all(list, f)`、`find(list, f) -> T?`

### 映射
`keys(m)`、`values(m)`、`get(m, k, default?)`、`set(m, k, v)`、`remove(m, k)`、`has(m, k)`、`entries(m)`

### 构造器
`Some(x)`、`Ok(x)`、`Err(e)`、`None`（值）、`is_ok(x)`、`is_err(x)`

### 隐私
`secret(x)`、`reveal(s)`（需要 `cap secret.reveal`）、`is_secret(x)`

### 能力受限
| 函数 | 需要能力 | 返回 |
|---|---|---|
| `fs.read(path)` | `fs.read` | `str!` |
| `fs.write(path, content)` | `fs.write` | `nil!` |
| `fs.append(path, content)` | `fs.write` | `nil!` |
| `fs.exists(path)` | `fs.read` | `bool`（违规 → 硬错误） |
| `fs.list(path)` | `fs.read` | `[str]!` |
| `env.get(name)` | `env` | `str?`（名字不在白名单 → 硬错误） |
| `time.now()` / `time.now_ms()` | `time` | `int` |
| `rand.int(a, b)` / `rand.float()` | `rand` | `int` / `float` |

也提供命名空间对象 `fs` / `env` / `time` / `rand`（`fs.read(...)` 等价于同名内置函数）。

---

## 7. 运行时限制

| 限制 | 值 |
|---|---|
| 函数调用深度（防栈溢出） | 150（CLI 在 64 MB 栈线程上运行解释器） |
| 单个 range 长度 | 10,000,000 |
| 整数 | 64 位有符号（溢出回绕） |
| 浮点 | f64 |

---

## 8. 错误模型

- **编译期错误**：`r check` / `r run` 前报告，带 `文件:行:列`，不执行任何代码。
- **可恢复错误**：通过 `Result`（`T!`）显式返回，`?` 传播，`match` / `??` 处理。
- **运行时错误**（除零、越界、非穷尽 match、`panic`、能力越界、类型错误）：中止程序，输出 `runtime error: ...`、位置以及调用栈。
