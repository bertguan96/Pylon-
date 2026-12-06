//! C++ 传输核心的 FFI 绑定。

use std::ffi::{c_char, c_void, CStr, CString};

/// 回调 phase：0=连接 1=发送中 2=接收中 3=完成 4=错误
pub const PHASE_CONNECT: i32 = 0;
pub const PHASE_SEND: i32 = 1;
pub const PHASE_RECV: i32 = 2;
pub const PHASE_DONE: i32 = 3;

pub type ProgressCallback = unsafe extern "C" fn(
    context: *mut c_void,
    phase: i32,
    transferred: u64,
    total: u64,
    detail: *const c_char,
);

unsafe extern "C" {
    pub fn pt_send_files(
        host: *const c_char,
        port: u16,
        files_json: *const c_char,
        cb: Option<ProgressCallback>,
        context: *mut c_void,
    ) -> i32;

    pub fn pt_receive_files(
        port: u16,
        out_dir: *const c_char,
        cb: Option<ProgressCallback>,
        context: *mut c_void,
    ) -> i32;

    pub fn pt_cancel();
    pub fn pt_last_error() -> *const c_char;
}

pub fn last_error() -> String {
    unsafe {
        let p = pt_last_error();
        if p.is_null() {
            return String::new();
        }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

#[derive(Clone)]
pub struct FileItem {
    pub path: String,
    pub name: String,
}

/// 把文件列表序列化成 C++ 端能解析的极简 JSON
pub fn files_to_json(files: &[FileItem]) -> String {
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    };
    let items: Vec<String> = files
        .iter()
        .map(|f| {
            format!(
                "{{\"path\":\"{}\",\"name\":\"{}\"}}",
                esc(&f.path),
                esc(&f.name)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// 发送文件（阻塞，进度通过回调的 context 传 SharedStats）
pub fn send_files(host: &str, port: u16, files: &[FileItem], stats: &crate::stats::SharedStats) -> i32 {
    let h = CString::new(host).unwrap_or_default();
    let j = CString::new(files_to_json(files)).unwrap_or_default();
    let ctx = stats as *const _ as *mut c_void;
    unsafe { pt_send_files(h.as_ptr(), port, j.as_ptr(), Some(crate::progress_cb), ctx) }
}

/// 接收文件（阻塞）
pub fn receive_files(port: u16, out_dir: &str, stats: &crate::stats::SharedStats) -> i32 {
    let d = CString::new(out_dir).unwrap_or_default();
    let ctx = stats as *const _ as *mut c_void;
    unsafe { pt_receive_files(port, d.as_ptr(), Some(crate::progress_cb), ctx) }
}
