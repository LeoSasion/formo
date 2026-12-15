// SPDX-License-Identifier: GPL-3.0-or-later
//! Measurement only. The price of setup, inspection and reporting is excluded.
//! A block is timed as a unit and never divided into an average per operation.
use serde_json::Value;
use std::hint::black_box;
use std::time::Instant;

#[cfg(windows)]
pub fn memory() -> Value {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessCounters {
        size: u32,
        faults: u32,
        peak: usize,
        rss: usize,
        other: [usize; 6],
    }
    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(handle: isize, counters: *mut ProcessCounters, len: u32) -> i32;
    }
    let mut m = ProcessCounters::default();
    let size = std::mem::size_of_val(&m) as u32;
    // The documented current-process pseudo handle. Counts are in bytes.
    if unsafe { GetProcessMemoryInfo(-1, &mut m, size) } == 0 {
        return Value::Null;
    }
    serde_json::json!({"peak_rss":m.peak, "rss":m.rss})
}

#[cfg(not(windows))]
pub fn memory() -> Value {
    let Ok(table) = std::fs::read_to_string("/proc/self/status") else {
        return Value::Null;
    };
    let read = |prefix: &str| {
        table
            .lines()
            .find(|s| s.starts_with(prefix))
            .and_then(|s| s.split_whitespace().nth(1))
            .and_then(|n| n.parse::<usize>().ok())
            .map(|n| n * 1024)
    };
    serde_json::json!({"peak_rss":read("VmHWM:"), "rss":read("VmRSS:")})
}

pub fn sample<T>(name: &str, calls: usize, mut f: impl FnMut() -> T, verify: impl Fn(&T) -> Value) {
    prepared(name, calls, || (), |_| f(), verify)
}

pub fn prepared<S, T>(
    name: &str,
    calls: usize,
    mut prepare: impl FnMut() -> S,
    mut run: impl FnMut(&mut S) -> T,
    verify: impl Fn(&T) -> Value,
) {
    assert!(calls > 0);
    let before = memory();
    let expected = verify(&run(&mut prepare()));
    let mut samples = Vec::new();
    for _ in 0..9 {
        let mut input = prepare();
        let start = Instant::now();
        for _ in 1..calls {
            black_box(run(&mut input));
        }
        let result = black_box(run(&mut input));
        let ns = start.elapsed().as_nanos() as u64;
        let value = verify(&result);
        let same = value == expected;
        let mut row = serde_json::json!({"ns":ns,"stable":same});
        if !same {
            row["values"] = value;
        }
        samples.push(row);
    }
    println!(
        "{}",
        serde_json::json!({"case":name,"calls":calls,"values":expected,
        "samples":samples,"before":before,"after":memory()})
    );
}
