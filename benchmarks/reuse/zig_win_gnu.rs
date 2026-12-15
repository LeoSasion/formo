// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows audit builds only. cc-rs can pass Rust's four-part target triple
//! to Zig, which accepts x86_64-windows-gnu. Translate that exact target.
use std::{
    env,
    ffi::OsString,
    process::{Command, exit},
};
fn main() {
    let mut args = env::args_os().skip(1).peekable();
    let tool = if args.peek().is_some_and(|v| v == "c++") {
        args.next();
        "c++"
    } else {
        "cc"
    };
    let mut cc = Command::new("zig");
    cc.args([tool, "-target", "x86_64-windows-gnu"]);
    for arg in args {
        cc.arg(if arg == "--target=x86_64-pc-windows-gnu" {
            OsString::from("--target=x86_64-windows-gnu")
        } else if arg == "x86_64-pc-windows-gnu" {
            OsString::from("x86_64-windows-gnu")
        } else {
            arg
        });
    }
    exit(cc.status().expect("invoke zig").code().unwrap_or(1));
}
