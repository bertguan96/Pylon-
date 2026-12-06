// Pylon Transfer — C++ 高速传输核心（静态库）
//
// 用 Winsock2 + 大缓冲 + 重叠发送，专注把文件字节流跑满千兆局域网。
// Rust 上层负责协议、文件发现、GUI、进度显示；这里只做「把数据搬过去」。

#ifndef PYLON_TRANSFER_H
#define PYLON_TRANSFER_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

// 传输状态回调
//   context:    调用方透传的指针
//   phase:      0=连接 1=发送中 2=接收中 3=完成 4=错误
//   transferred:已传输字节数
//   total:      总字节数（未知时为 0）
//   detail:     状态描述（UTF-8，仅错误时有内容，可能为 NULL）
typedef void (*PTProgressCallback)(void* context, int phase,
                                   uint64_t transferred, uint64_t total,
                                   const char* detail);

// 发送一批文件到 host:port
//   files_json: UTF-8 JSON 数组，每项 {"path":"源文件","name":"传输名"}
//   返回 0 成功，非 0 错误码
int pt_send_files(const char* host, uint16_t port, const char* files_json,
                  PTProgressCallback cb, void* context);

// 接收文件到 out_dir，阻塞直到对方发完
//   out_dir: UTF-8 目录路径
//   返回 0 成功，非 0 错误码
int pt_receive_files(uint16_t port, const char* out_dir,
                     PTProgressCallback cb, void* context);

// 取消正在进行的传输（线程安全）
void pt_cancel(void);

// 获取最后一次错误的 UTF-8 描述（静态缓冲，下次调用会覆盖）
const char* pt_last_error(void);

#ifdef __cplusplus
}
#endif

#endif
