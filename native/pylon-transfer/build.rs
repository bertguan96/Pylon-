//! 构建脚本：编译 C++ 传输核心为静态库，并告诉 rustc 链接它。
//! 需要 g++ 在 PATH 里（WinLibs MinGW-w64）。

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cpp = manifest.join("cpp");
    let obj = out.join("transfer.o");
    let lib = out.join("libpylontransfer.a");

    // 1) 编译 C++ → 目标文件
    let status = Command::new("g++")
        .args([
            "-c", "-O3", "-std=c++17",
            "-static",
            "-static-libgcc", "-static-libstdc++",
            cpp.join("transfer.cpp").to_str().unwrap(),
            "-o", obj.to_str().unwrap(),
        ])
        .status()
        .expect("找不到 g++ —— 请先装 WinLibs MinGW-w64 并加入 PATH");
    assert!(status.success(), "C++ 编译失败");

    // 2) 打包成静态库（ar）
    let _ = std::fs::remove_file(&lib);
    let status = Command::new("ar")
        .args(["rcs", lib.to_str().unwrap(), obj.to_str().unwrap()])
        .status()
        .expect("找不到 ar");
    assert!(status.success(), "ar 打包失败");

    // 3) 告诉 rustc 链接
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=pylontransfer");
    // Winsock / Windows 系统库
    println!("cargo:rustc-link-lib=ws2_32");
    println!("cargo:rustc-link-lib=static=stdc++");
    println!("cargo:rustc-link-lib=static=gcc");
    println!("cargo:rerun-if-changed=cpp/transfer.cpp");
    println!("cargo:rerun-if-changed=cpp/transfer.h");
}
