// algorithms.r — 用 R 写点经典算法

fn quicksort(xs: [int]) -> [int] {
    match xs {
        [] => [],
        [pivot, ..rest] => {
            let small = filter(rest, |x| x <= pivot)
            let big = filter(rest, |x| x > pivot)
            concat(quicksort(small), concat([pivot], quicksort(big)))
        }
    }
}

fn bsearch(xs: [int], target: int) -> int? {
    let mut lo = 0
    let mut hi = len(xs) - 1
    while lo <= hi {
        let mid = lo + (hi - lo) / 2
        if xs[mid] == target {
            return Some(mid)
        } else if xs[mid] < target {
            lo = mid + 1
        } else {
            hi = mid - 1
        }
    }
    None
}

fn fib_memo(n: int, memo: {str: int}) -> int {
    if n < 2 { return n }
    let key = str(n)
    match get(memo, key) {
        Some(v) => v,
        None => {
            let v = fib_memo(n - 1, memo) + fib_memo(n - 2, memo)
            let _ = set(memo, key, v)
            v
        }
    }
}

print("quicksort:", quicksort([5, 2, 9, 1, 5, 6, 0, -3]))
print("bsearch(9):", bsearch([1, 3, 5, 7, 9, 11], 9))
print("bsearch(4):", bsearch([1, 3, 5, 7, 9, 11], 4))
print("fib(30) =", fib_memo(30, {}))
