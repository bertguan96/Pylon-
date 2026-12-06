//! 与 C++ 核心共享的传输状态（Arc<Mutex>，回调写、面板读）。

use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct TransferStats {
    pub phase: i32,
    pub transferred: u64,
    pub total: u64,
    pub detail: String,
    pub mode: String,
}

pub type SharedStats = Arc<Mutex<TransferStats>>;

pub fn new_shared() -> SharedStats {
    Arc::new(Mutex::new(TransferStats::default()))
}
