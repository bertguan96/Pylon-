//! Pylon Transfer — 局域网双向快速传输工具
//!
//! 架构：C++ 写高速 TCP 核心（静态库），Rust 写协议/CLI/进度面板。
//!
//! 用法：
//!   pylon-transfer.exe                          # 接收模式：监听 48020，等对方发文件
//!   pylon-transfer.exe <对方IP> <文件...>        # 发送模式：把文件发给对方
//!   pylon-transfer.exe <对方IP> -d <目录>        # 发送整个目录
//!
//! 接收的文件默认保存到 ./received/

mod ffi;
mod stats;
mod ui;

use std::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;

use ffi::FileItem;
use stats::SharedStats;

/// 给 C++ 回调用：把进度写进共享状态
pub unsafe extern "C" fn progress_cb(
    context: *mut c_void,
    phase: i32,
    transferred: u64,
    total: u64,
    detail: *const c_char,
) {
    let stats = &*(context as *const SharedStats);
    let mut st = stats.lock().unwrap();
    st.phase = phase;
    st.transferred = transferred;
    st.total = total;
    if !detail.is_null() {
        let d = CStr::from_ptr(detail).to_string_lossy();
        if !d.is_empty() {
            st.detail = d.into_owned();
        }
    }
}

fn collect_files(path: &PathBuf, files: &mut Vec<FileItem>) {
    if path.is_file() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        files.push(FileItem {
            path: path.to_string_lossy().into_owned(),
            name,
        });
    } else if path.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for e in entries.flatten() {
                collect_files(&e.path(), files);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stats = stats::new_shared();

    if args.is_empty() {
        // 接收模式
        let port = 48020u16;
        let out_dir = std::env::current_dir()
            .unwrap_or_default()
            .join("received")
            .to_string_lossy()
            .into_owned();

        println!("[transfer] 接收模式 · 监听 {port} · 保存到 {out_dir}");
        {
            let st = stats.lock().unwrap();
            // 面板由下面的 GUI 线程启动；这里先填信息
            drop(st);
        }

        // 启动面板线程
        let panel_stats = stats.clone();
        std::thread::spawn(move || ui::run_panel(panel_stats));

        let rc = ffi::receive_files(port, &out_dir, &stats);
        if rc != 0 {
            eprintln!("[transfer] 接收失败 ({}): {}", rc, ffi::last_error());
            stats.lock().unwrap().detail = ffi::last_error();
        }
        // 接收完后等用户关面板
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    } else {
        // 发送模式：第一个参数是 IP，后面是文件或目录
        let host = &args[0];
        let port = 48020u16;
        let mut files = Vec::new();
        for a in &args[1..] {
            collect_files(&PathBuf::from(a), &mut files);
        }
        if files.is_empty() {
            eprintln!("用法: pylon-transfer.exe <对方IP> <文件...>");
            std::process::exit(2);
        }
        println!("[transfer] 发送 {} 个文件到 {}:{}", files.len(), host, port);

        // 发送模式也开面板（显示进度）
        let panel_stats = stats.clone();
        std::thread::spawn(move || ui::run_panel(panel_stats));

        let rc = ffi::send_files(host, port, &files, &stats);
        if rc != 0 {
            eprintln!("[transfer] 发送失败 ({}): {}", rc, ffi::last_error());
            stats.lock().unwrap().detail = ffi::last_error();
        }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
}
