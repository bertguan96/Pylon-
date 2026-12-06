//! 被控端状态面板的共享数据。
//! 推流线程写，GUI 线程读，用 Mutex 保护（每帧一次写、每秒一次读，竞争可忽略）。

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone)]
pub struct ClientInfo {
    pub addr: SocketAddr,
    pub last_seen: Instant,
}

#[derive(Default)]
pub struct SenderStats {
    pub width: u32,
    pub height: u32,
    pub fps_target: u32,
    pub bitrate_target: u32,
    pub codec: String,
    pub running: bool,
    pub clients: Vec<ClientInfo>,
    /// 最近一次采样的实际 fps
    pub fps_actual: f64,
    /// 最近一次采样的实际上行带宽 kbps
    pub kbps_actual: f64,
    /// 累计丢帧
    pub dropped: u64,
    /// 累计发送帧
    pub frames_sent: u64,
    /// 最近的错误信息
    pub error: String,
    /// 最近一次非黑像素诊断（0 = 全黑，可能锁屏）
    pub last_brightness: u8,
    pub brightness_checked: bool,
}

pub type SharedStats = Arc<Mutex<SenderStats>>;

pub fn new_shared() -> SharedStats {
    Arc::new(Mutex::new(SenderStats::default()))
}
