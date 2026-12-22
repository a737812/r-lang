// module_app.r — 使用模块：能力必须被宿主显式授予
// 运行: r run examples/module_app.r

use "./mathx.r" as math granting (fs.read)

print("mathx version:", math.VERSION)
print("gcd(48, 18) =", math.gcd(48, 18))
print("lcm(4, 6) =", math.lcm(4, 6))
print("primes <= 30:", (2..=30) |> filter(|n| math.is_prime(n)))

match math.read_lines("examples/data/quotes.txt") {
    Ok(lines) => print("lines:", len(lines)),
    Err(e) => print("err:", e),
}

// math.internal_helper  -> 编译期报错：模块没有公开这个函数
// 把上面的 granting 去掉 -> 编译期报错：模块声明了 fs.read 但没有被授予
