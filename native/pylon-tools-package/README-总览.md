# Pylon 工具包

两个自研工具，都在这一个包里。复制到目标机器直接用，无需安装。

```
pylon-tools-package/
├── 串流-被控端/          ← 装到「被控」的两台 Windows
│   ├── pylon-stream-sender.exe   发送器（采集+编码+输入注入）
│   ├── ffmpeg.exe                编码器（NVENC 硬编码，必须和 sender 同目录）
│   └── DEPLOY.md                 详细部署说明
│
└── 局域网快传/            ← 任意机器都能装（双向）
    ├── pylon-transfer.exe        快传工具（单文件，C++ 核心 + Rust 上层）
    └── README.md                 使用说明
```

---

## 一、串流被控端

**作用**：让这台 Windows 成为可被 Pylon 控制台远程观看和操作的被控端。

**部署**：把 `串流-被控端` 整个文件夹复制到 `C:\pylon-stream\`，然后：

1. 管理员 PowerShell 放行防火墙（只需一次）：
   ```
   netsh advfirewall firewall add rule name="PylonStream" dir=in action=allow protocol=UDP localport=48000
   ```
2. 保持屏幕解锁（锁屏时 DXGI 抓不到画面，面板会警告）
3. 运行 `pylon-stream-sender.exe any 48000 60 40 0 C:\pylon-stream\ffmpeg.exe`
4. 会弹出状态面板（连接状态、IP、实时 fps/带宽、丢帧）
5. `ipconfig` 查本机 IP，在控制台 Pylon 点「串流」输入这个 IP

详见 `串流-被控端/DEPLOY.md`。

---

## 二、局域网快传

**作用**：两台机器之间双向快速传文件，跑满千兆局域网。

**部署**：把 `局域网快传` 文件夹复制到任意机器（不需要安装、不需要 ffmpeg）。

**用法**：
- 接收端先跑：`pylon-transfer.exe`（监听 TCP 48020，文件存 `received\`，弹进度面板）
- 发送端：`pylon-transfer.exe <对方IP> <文件1> <文件2> ...`（支持目录递归）
- 双向：两端同一个 exe，换 IP 即可

防火墙放行 TCP 48020：
```
netsh advfirewall firewall add rule name="PylonTransfer" dir=in action=allow protocol=TCP localport=48020
```

详见 `局域网快传/README.md`。

---

## 端口一览

| 工具 | 端口 | 协议 |
|---|---|---|
| 串流 | 48000 | UDP |
| 快传 | 48020 | TCP |

两个工具互不冲突，可以同时运行。
