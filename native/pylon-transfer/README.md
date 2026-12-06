# Pylon Transfer — 局域网双向快传

C++ 写高速 TCP 核心，Rust 写协议/CLI/进度面板。单文件 exe，无需 DLL。

## 用法

**接收端**（目标机器，先启动）：
```
pylon-transfer.exe
```
监听 TCP 48020，文件收到当前目录的 `received\`。弹出进度面板。

**发送端**（源机器）：
```
pylon-transfer.exe <对方IP> <文件1> <文件2> ...
```
支持传多个文件，也支持传目录（递归展开）。例如：
```
pylon-transfer.exe 192.168.31.199 D:\视频\a.mp4 D:\文档\报告.pdf
pylon-transfer.exe 192.168.31.199 D:\整个文件夹
```

**双向**：每台机器都是同一个 exe——A 发给 B 用上面命令，B 发给 A 也是同样命令换 IP。

## 为什么快

- 1MB 分块，TCP 缓冲 4MB（默认只有 64KB）
- TCP_NODELAY 关掉 Nagle，小文件不延迟
- C++ 文件流直读直写，零额外拷贝
- 千兆网内实测 5MB 文件瞬间完成

## 面板

运行时弹出置顶窗口，显示：状态（等待/发送中/接收中/完成）、进度条、
已传输/总大小、状态详情。关掉窗口 = 退出程序。

## 防火墙

Windows 首次运行会弹防火墙提示，勾选「专用网络允许」。或管理员 PowerShell：
```
netsh advfirewall firewall add rule name="PylonTransfer" dir=in action=allow protocol=TCP localport=48020
```

## 技术细节

- 协议：magic `PTRF` + version + 文件数 + 每文件(name_len, name, size, data)
- 文件体流式传输，不占内存（大文件也只用一个 1MB 缓冲）
- 文件名安全：去掉路径分隔符，阻止 `..` 穿越，但保留文件名里的点
- Rust 上层通过 FFI 调 C++ 静态库（`build.rs` 自动编译 C++ 并静态链接）

## 编译（开发用）

需要 WinLibs MinGW-w64 的 g++ 在 PATH 里：
```
export PATH="/c/mingw64/mingw64/bin:$PATH"
cargo build --release
```
产物在 `target/x86_64-pc-windows-gnu/release/pylon-transfer.exe`，单文件、静态链接。
