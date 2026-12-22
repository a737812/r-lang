// capabilities.r — 基于能力的安全模型
// 在 R 里，程序默认对世界一无所知：
//   没有 `cap` 声明，就碰不到文件、环境变量、时钟和随机数。
// 能力可以限定范围：`cap fs.read "examples/data/"` 只能读这个前缀下的路径。
//
// 运行: r run examples/capabilities.r
// 审计: r run --audit examples/capabilities.r

cap fs.read "examples/data/"
cap fs.write "examples/data/"
cap env "R_DEMO_GREETING"
cap time
cap rand

fn read_text(path: str) -> str! {
    fs.read(path)
}

match read_text("examples/data/quotes.txt") {
    Ok(text) => {
        let lines = text |> split("\n") |> filter(|l| len(trim(l)) > 0)
        print("found {len(lines)} quote(s):")
        for line in lines {
            print("  - {line}")
        }
    }
    Err(e) => print("read failed: {e}"),
}

// 范围内的文件不存在 -> 可恢复的 Err（来自 Result）
match read_text("examples/data/no-such-file.txt") {
    Ok(_) => print("unexpected"),
    Err(e) => print("missing file -> {e}"),
}

// 越界路径是另一种情况：这是安全违规，不是可恢复的错误，
// 程序会在运行时立刻中止，并打印越界路径。
//   read_text("examples/capabilities.r")
//   -> runtime error: path `examples/capabilities.r` is outside the scope
//      granted by `cap fs.read`

// 环境变量按名字逐个授权
match env.get("R_DEMO_GREETING") {
    Some(v) => print("greeting = {v}"),
    None => print("greeting is not set"),
}
// env.get("HOME")  -> 被拒绝（未在 cap env 中授权）

// 写文件同样需要能力，且返回 Result
match fs.write("examples/data/report.txt", "written by R\n") {
    Ok(_) => print("report written"),
    Err(e) => print("write failed: {e}"),
}

print("unix time = {time.now()}")
print("dice roll = {rand.int(1, 7)}")

// 没有声明的能力会在 `r check` 阶段直接报错：
//   cap_denied.r:1:9: capability `fs.read` is required to use `fs.read` ...
