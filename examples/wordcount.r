// wordcount.r — 读文件、统计词频、排序输出
// 运行: r run examples/wordcount.r

cap fs.read "examples/data/"

fn tokenize(text: str) -> [str] {
    text
        |> lower()
        |> split("\n")
        |> join(" ")
        |> split(" ")
        |> map(|w| replace(replace(w, ",", ""), ".", ""))
        |> filter(|w| len(w) > 0)
}

fn count_words(words: [str]) -> {str: int} {
    words |> reduce({}, |acc, w| set(acc, w, get(acc, w, 0) + 1))
}

fn main() -> nil! {
    let text = fs.read("examples/data/quotes.txt")?
    let freq = text |> tokenize() |> count_words()
    let ranked = freq
        |> entries()
        |> sort_by(|kv| -kv[1])
        |> take(5)
    print("top words:")
    for kv in ranked {
        print("  {kv[0]}: {kv[1]}")
    }
    Ok(nil)
}

match main() {
    Ok(_) => {}
    Err(e) => print("error: {e}"),
}
