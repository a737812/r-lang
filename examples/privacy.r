// privacy.r — Secret：默认脱敏的机密值
// 运行: r run examples/privacy.r
// 用 `r run --audit examples/privacy.r` 可以看到每次 reveal 的审计日志

cap secret.reveal

let api_key = secret("sk-live-1234567890")
let password = secret("hunter2")

// 无论打印、插值、放进容器、转字符串，Secret 都只显示为 ***
print("key =", api_key)
print("interp = {api_key}")
print("list = {[api_key, password]}")
print("map =", { "token": api_key })
print("type = {typeof(api_key)}, is_secret = {is_secret(api_key)}")

// 对 Secret 的运算/比较在编译期就被拒绝：
//   api_key + "x"     -> error
//   api_key == "..."  -> error
//   len(api_key)      -> error

// 只有 reveal 能解包，且需要 cap secret.reveal（并会留下审计记录）
let raw = reveal(api_key)
print("first 7 chars = {slice(raw, 0, 7)}")

// 没有声明 cap secret.reveal 的文件调用 reveal 会在编译期失败
