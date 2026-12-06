//! 被控端状态面板：一个原生 Win32 窗口，GDI 绘制，每秒刷新。
//!
//! 不用 egui/slint 的原因：它们会引入一堆依赖和 dlltool 问题，
//! 而这里只需要显示几行文本 —— 裸 Win32 GDI 不到 200 行，零额外依赖。

use std::ptr;
use std::sync::Arc;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::stats::SharedStats;

const WINDOW_W: i32 = 460;
const WINDOW_H: i32 = 420;

/// 线程局部：当前窗口要显示的 stats（窗口过程通过 GWLP_USERDATA 取）
struct WindowData {
    stats: SharedStats,
    started: Instant,
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            // CREATESTRUCT.lpCreateParams 里传 WindowData 指针
            let cs = lparam.0 as *const CREATESTRUCTW;
            let data = (*cs).lpCreateParams as *mut WindowData;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize);
            LRESULT(0)
        }
        WM_TIMER => {
            InvalidateRect(hwnd, None, true);
            LRESULT(0)
        }
        WM_PAINT => {
            let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowData;
            if data.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let data = &*data;
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            draw_panel(hdc, data);
            EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1), // 我们自己画背景，避免闪烁
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn draw_panel(hdc: HDC, data: &WindowData) {
    unsafe {
        // 背景：深色（护眼，和 Pylon 控制台风格一致）
        let bg = CreateSolidBrush(COLORREF(0x1a1a1a));
        let rect = RECT {
            left: 0,
            top: 0,
            right: WINDOW_W,
            bottom: WINDOW_H,
        };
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

        let old_font = SelectObject(hdc, title_font);
        SetTextColor(hdc, COLORREF(0xf0f0f0));
        text(hdc, 20, 18, "Pylon Stream · 被控端");

        SelectObject(hdc, body_font);
        let s = data.stats.lock().unwrap();

        // 运行状态（大字）
        let (status, color) = if !s.running {
            ("未启动", 0x888888u32)
        } else if s.clients.is_empty() {
            ("等待连接", 0xe5c07bu32) // 琥珀
        } else {
            ("已连接", 0x98c379u32) // 绿
        };
        SetTextColor(hdc, COLORREF(color));
        text(hdc, 20, 56, &format!("状态  {}", status));
        SetTextColor(hdc, COLORREF(0xcccccc));

        // 分隔线
        line(hdc, 20, 84, WINDOW_W - 20, 84, 0x3a3a3a);

        let mut y = 98;
        let lh = 24;

        // 画面信息
        text(hdc, 20, y, &format!("画面  {}×{}  @ {}fps", s.width, s.height, s.fps_target));
        y += lh;
        text(hdc, 20, y, &format!("编码  {}   目标 {}Mbps", s.codec, s.bitrate_target));
        y += lh;

        // 实时数据（连接后才有效）
        if s.clients.is_empty() {
            SetTextColor(hdc, COLORREF(0x888888));
            text(hdc, 20, y, "实时  --（等待控制台连接）");
            y += lh;
            text(hdc, 20, y, "");
            y += lh;
            SetTextColor(hdc, COLORREF(0xcccccc));
        } else {
            SetTextColor(hdc, COLORREF(0x98c379));
            text(
                hdc,
                20,
                y,
                &format!(
                    "实时  {:.0} fps · {:.1} Mbps",
                    s.fps_actual,
                    s.kbps_actual / 1000.0
                ),
            );
            y += lh;
            text(
                hdc,
                20,
                y,
                &format!(
                    "累计  {} 帧 · 丢 {} 帧 · 上行 {:.0} MB",
                    s.frames_sent,
                    s.dropped,
                    s.frames_sent as f64 * s.bitrate_target as f64 / 8.0 / 60.0
                ),
            );
            y += lh;
            SetTextColor(hdc, COLORREF(0xcccccc));
        }

        line(hdc, 20, y + 4, WINDOW_W - 20, y + 4, 0x3a3a3a);
        y += 20;

        // 客户端列表
        if s.clients.is_empty() {
            text(hdc, 20, y, "控制台  0 台");
            y += lh;
            text(hdc, 36, y, "点控制台 Pylon 的「串流」并输入本机 IP");
            y += lh;
        } else {
            text(hdc, 20, y, &format!("控制台  {} 台", s.clients.len()));
            y += lh;
            for c in s.clients.iter().take(3) {
                let age = c.last_seen.elapsed().as_secs();
                text(
                    hdc,
                    36,
                    y,
                    &format!("● {}  ({}s 前)", c.addr.ip(), age),
                );
                y += lh;
            }
        }

        // 错误提示
        if !s.error.is_empty() {
            y += 6;
            SetTextColor(hdc, COLORREF(0xe06c75));
            text(hdc, 20, y, &format!("警告  {}", truncate(&s.error, 48)));
            SetTextColor(hdc, COLORREF(0xcccccc));
        }

        // 底部提示：锁屏检测
        if s.brightness_checked && s.last_brightness <= 8 {
            SetTextColor(hdc, COLORREF(0xe5c07b));
            text(hdc, 20, WINDOW_H - 44, "警告  画面全黑，请保持本机解锁（锁屏无法采集）");
        } else {
            SetTextColor(hdc, COLORREF(0x7a7a7a));
            text(hdc, 20, WINDOW_H - 44, "保持解锁 · 关闭窗口即退出");
        }

        // 运行时长
        let uptime = data.started.elapsed().as_secs();
        text(
            hdc,
            WINDOW_W - 110,
            WINDOW_H - 44,
            &format!("运行 {}s", uptime),
        );

        SelectObject(hdc, old_font);
        DeleteObject(body_font);
        DeleteObject(title_font);
    }
}

fn text(hdc: HDC, x: i32, y: i32, s: &str) {
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        TextOutW(hdc, x, y, &wide);
    }
}

fn line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, COLORREF(color));
        let old = SelectObject(hdc, pen);
        MoveToEx(hdc, x1, y1, None);
        LineTo(hdc, x2, y2);
        SelectObject(hdc, old);
        DeleteObject(pen);
    }
}

fn truncate(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        format!("{}…", chars[..n].iter().collect::<String>())
    }
}

/// 启动 GUI 窗口（阻塞，跑消息循环）。
/// 返回前会设置 running = true；窗口关闭时由 main 负责退出进程。
pub fn run_panel(stats: SharedStats) {
    unsafe {
        let hinstance = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
        let mut data = Box::new(WindowData {
            stats,
            started: Instant::now(),
        });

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
            lpszClassName: w!("PylonStreamPanel"),
        };
        let atom = RegisterClassW(&wc);
        if atom == 0 {
            // 类已注册（重复运行）也能继续
            eprintln!("[panel] RegisterClassW 失败，改用已注册的类");
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("PylonStreamPanel"),
            w!("Pylon Stream 被控端"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WINDOW_W,
            WINDOW_H,
            None,
            None,
            hinstance,
            Some(&mut *data as *mut WindowData as *const std::ffi::c_void),
        );
        let hwnd = match hwnd {
            Ok(h) => h,
            Err(_) => HWND(ptr::null_mut()),
        };
        if hwnd.0.is_null() {
            eprintln!("[panel] 窗口创建失败，退化为无面板模式");
            let _ = GetCurrentThreadId();
            // 退化：睡到进程结束
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetTimer(hwnd, 1, 500, None); // 每秒刷 2 次

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(hwnd, 1);
    }
}
