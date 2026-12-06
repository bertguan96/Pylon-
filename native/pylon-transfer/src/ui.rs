//! 传输工具的 GDI 面板：显示模式、进度条、速度、状态。

use std::ptr;
use std::sync::Arc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::stats::SharedStats;
use crate::ffi::{PHASE_CONNECT, PHASE_DONE, PHASE_RECV, PHASE_SEND};

const W: i32 = 480;
const H: i32 = 260;

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = lparam.0 as *const CREATESTRUCTW;
            let data = (*cs).lpCreateParams as *const SharedStats;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize);
            LRESULT(0)
        }
        WM_TIMER => {
            InvalidateRect(hwnd, None, true);
            LRESULT(0)
        }
        WM_PAINT => {
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedStats;
            if p.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            draw(hdc, &*p);
            EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn draw(hdc: HDC, stats: &SharedStats) {
    unsafe {
        let bg = CreateSolidBrush(COLORREF(0x1a1a1a));
        let rect = RECT { left: 0, top: 0, right: W, bottom: H };
        FillRect(hdc, &rect, bg);
        DeleteObject(bg);
        SetBkMode(hdc, TRANSPARENT);

        let title_font = CreateFontW(
            22, 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32,
            0, 0, 0, 0, w!("Microsoft YaHei"),
        );
        let body_font = CreateFontW(
            16, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32,
            0, 0, 0, 0, w!("Microsoft YaHei"),
        );

        SelectObject(hdc, title_font);
        SetTextColor(hdc, COLORREF(0xf0f0f0));
        text(hdc, 20, 18, "Pylon Transfer · 局域网快传");

        SelectObject(hdc, body_font);
        let st = stats.lock().unwrap();

        let (status, color) = match st.phase {
            PHASE_CONNECT => ("连接中 / 等待中", 0xe5c07bu32),
            PHASE_SEND => ("发送中", 0x61afefu32),
            PHASE_RECV => ("接收中", 0x98c379u32),
            PHASE_DONE => ("完成", 0x98c379u32),
            _ => ("准备中", 0x888888u32),
        };
        SetTextColor(hdc, COLORREF(color));
        text(hdc, 20, 56, &format!("状态  {}", status));
        SetTextColor(hdc, COLORREF(0xcccccc));

        // 进度条
        let bar_x = 20;
        let bar_y = 92;
        let bar_w = W - 40;
        let bar_h = 22;
        let frame = CreateSolidBrush(COLORREF(0x333333));
        let fr = RECT { left: bar_x, top: bar_y, right: bar_x + bar_w, bottom: bar_y + bar_h };
        FillRect(hdc, &fr, frame);
        DeleteObject(frame);
        if st.total > 0 {
            let pct = (st.transferred as f64 / st.total as f64).min(1.0);
            let fill = CreateSolidBrush(COLORREF(0x61afef));
            let fr2 = RECT {
                left: bar_x + 2,
                top: bar_y + 2,
                right: bar_x + 2 + ((bar_w - 4) as f64 * pct) as i32,
                bottom: bar_y + bar_h - 2,
            };
            FillRect(hdc, &fr2, fill);
            DeleteObject(fill);
            text(hdc, bar_x + 8, bar_y + 3, &format!("{:.0}%", pct * 100.0));
        }

        // 字节数
        y_text(hdc, 20, 130, &format!("已传输  {}", human(st.transferred)));
        if st.total > 0 {
            y_text(hdc, 20, 156, &format!("总计    {}", human(st.total)));
        }

        // 状态详情 / 错误
        if !st.detail.is_empty() {
            SetTextColor(hdc, COLORREF(0xe06c75));
            y_text(hdc, 20, 190, &truncate(&st.detail, 44));
        } else {
            SetTextColor(hdc, COLORREF(0x7a7a7a));
            y_text(hdc, 20, 190, "接收保存到 ./received/ · 关闭窗口退出");
        }
    }
}

fn human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / 1024.0 / 1024.0 / 1024.0)
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

fn text(hdc: HDC, x: i32, y: i32, s: &str) {
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { TextOutW(hdc, x, y, &wide); }
}
fn y_text(hdc: HDC, x: i32, y: i32, s: &str) { text(hdc, x, y, s) }
fn truncate(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n { s.to_string() } else { format!("{}…", c[..n].iter().collect::<String>()) }
}

pub fn run_panel(stats: SharedStats) {
    unsafe {
        let hinstance = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
        let data = Box::new(stats);

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON(ptr::null_mut()),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(ptr::null_mut()),
            lpszMenuName: PCWSTR(ptr::null()),
            lpszClassName: w!("PylonTransferPanel"),
        };
        RegisterClassW(&wc);

        let hwnd = match CreateWindowExW(
            WS_EX_TOPMOST,
            w!("PylonTransferPanel"),
            w!("Pylon Transfer"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT, CW_USEDEFAULT, W, H,
            None, None, hinstance,
            Some(&*data as *const SharedStats as *const std::ffi::c_void),
        ) {
            Ok(h) => h,
            Err(_) => HWND(ptr::null_mut()),
        };
        if hwnd.0.is_null() {
            loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetTimer(hwnd, 1, 300, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
