// Pylon Transfer — C++ 高速传输核心实现
//
// 设计要点（为什么快）：
//   1. 1MB 块的 send/recv，而不是小包 —— 减少系统调用次数
//   2. SO_SNDBUF/SO_RCVBUF 调到 4MB —— 让 TCP 窗口吃满千兆
//   3. TCP_NODELAY —— 小文件元数据不等 Nagle
//   4. 文件用 _wfopen 二进制直读直写，不做额外拷贝
//   5. 接收端先读元数据再按大小精确读文件体，零内存占用（流式）

#include "transfer.h"

#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <stdio.h>
#include <string>
#include <vector>
#include <atomic>
#include <stdarg.h>
#include <mutex>

#pragma comment(lib, "ws2_64.lib")

namespace {

static std::atomic<bool> g_cancel{false};
static std::mutex g_err_mutex;
static char g_last_error[512] = {0};

void set_error(const char* fmt, ...) {
    std::lock_guard<std::mutex> lk(g_err_mutex);
    va_list args;
    va_start(args, fmt);
    vsnprintf(g_last_error, sizeof(g_last_error), fmt, args);
    va_end(args);
}

const uint32_t PT_MAGIC = 0x50545246; // "PTRF"
const uint16_t PT_VERSION = 1;
const uint64_t CHUNK = 1024 * 1024;   // 1MB

// ---- 网络序读写
void put32(std::vector<char>& b, uint32_t v) {
    b.push_back((char)((v >> 24) & 0xff));
    b.push_back((char)((v >> 16) & 0xff));
    b.push_back((char)((v >> 8) & 0xff));
    b.push_back((char)(v & 0xff));
}
void put64(std::vector<char>& b, uint64_t v) {
    for (int i = 7; i >= 0; --i) b.push_back((char)((v >> (i * 8)) & 0xff));
}
uint32_t get32(const char* p) {
    return ((uint32_t)(unsigned char)p[0] << 24) |
           ((uint32_t)(unsigned char)p[1] << 16) |
           ((uint32_t)(unsigned char)p[2] << 8) |
           ((uint32_t)(unsigned char)p[3]);
}
uint64_t get64(const char* p) {
    uint64_t v = 0;
    for (int i = 0; i < 8; ++i) v = (v << 8) | (unsigned char)p[i];
    return v;
}

// 精确收发（处理短读/短写）
bool send_all(SOCKET s, const char* buf, int len) {
    int sent = 0;
    while (sent < len) {
        if (g_cancel.load()) return false;
        int n = ::send(s, buf + sent, len - sent, 0);
        if (n <= 0) { set_error("send 失败: WSAGetLastError=%d", WSAGetLastError()); return false; }
        sent += n;
    }
    return true;
}
bool recv_all(SOCKET s, char* buf, int len) {
    int got = 0;
    while (got < len) {
        if (g_cancel.load()) return false;
        int n = ::recv(s, buf + got, len - got, 0);
        if (n == 0) { set_error("对端提前关闭连接"); return false; }
        if (n < 0) { set_error("recv 失败: WSAGetLastError=%d", WSAGetLastError()); return false; }
        got += n;
    }
    return true;
}

std::wstring utf8_to_wide(const char* s) {
    if (!s || !*s) return std::wstring();
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, NULL, 0);
    std::wstring w(n, 0);
    MultiByteToWideChar(CP_UTF8, 0, s, -1, &w[0], n);
    w.resize(n > 0 ? n - 1 : 0);
    return w;
}

// ---- 极简 JSON 解析：只需要 [{"path":"...","name":"..."}, ...]
// 用手工扫描处理 UTF-8 和转义，不引入第三方库
std::string json_unescape(const std::string& s) {
    std::string out;
    for (size_t i = 0; i < s.size(); ++i) {
        if (s[i] == '\\' && i + 1 < s.size()) {
            ++i;
            switch (s[i]) {
                case 'n': out += '\n'; break;
                case 'r': out += '\r'; break;
                case 't': out += '\t'; break;
                case '"': out += '"'; break;
                case '\\': out += '\\'; break;
                case '/': out += '/'; break;
                case 'u': {
                    // \\uXXXX → UTF-8（简化：只处理 BMP）
                    if (i + 4 < s.size()) {
                        unsigned code = 0;
                        for (int k = 0; k < 4; ++k) {
                            char c = s[i + 1 + k];
                            code <<= 4;
                            if (c >= '0' && c <= '9') code |= (c - '0');
                            else if (c >= 'a' && c <= 'f') code |= (c - 'a' + 10);
                            else if (c >= 'A' && c <= 'F') code |= (c - 'A' + 10);
                        }
                        i += 4;
                        if (code < 0x80) out += (char)code;
                        else if (code < 0x800) {
                            out += (char)(0xC0 | (code >> 6));
                            out += (char)(0x80 | (code & 0x3F));
                        } else {
                            out += (char)(0xE0 | (code >> 12));
                            out += (char)(0x80 | ((code >> 6) & 0x3F));
                            out += (char)(0x80 | (code & 0x3F));
                        }
                    }
                    break;
                }
                default: out += s[i];
            }
        } else {
            out += s[i];
        }
    }
    return out;
}

bool json_string_at(const std::string& json, size_t& pos, std::string& out) {
    while (pos < json.size() && (json[pos] == ' ' || json[pos] == ',' || json[pos] == '{' || json[pos] == '[' || json[pos] == '}' || json[pos] == ']')) ++pos;
    if (pos >= json.size() || json[pos] != '"') return false;
    // 找 key
    size_t kend = json.find('"', pos + 1);
    if (kend == std::string::npos) return false;
    std::string key = json.substr(pos + 1, kend - pos - 1);
    pos = kend + 1;
    while (pos < json.size() && json[pos] != ':') ++pos;
    if (pos >= json.size()) return false;
    ++pos;
    while (pos < json.size() && json[pos] == ' ') ++pos;
    if (pos >= json.size() || json[pos] != '"') return false;
    size_t vend = pos + 1;
    while (vend < json.size()) {
        if (json[vend] == '\\') { vend += 2; continue; }
        if (json[vend] == '"') break;
        ++vend;
    }
    if (vend >= json.size()) return false;
    out = json_unescape(json.substr(pos + 1, vend - pos - 1));
    pos = vend + 1;
    (void)key;
    return true;
}

struct FileEntry {
    std::wstring path;  // 本地源路径（发送）/ 本地保存路径（接收）
    std::string name;   // 传输用的名字（UTF-8）
    uint64_t size = 0;
};

bool parse_files_json(const char* json, std::vector<FileEntry>& out) {
    std::string j(json ? json : "");
    size_t pos = 0;
    while (pos < j.size()) {
        std::string p, n;
        if (!json_string_at(j, pos, p)) break;
        if (!json_string_at(j, pos, n)) break;
        FileEntry e;
        e.path = utf8_to_wide(p.c_str());
        e.name = n;
        out.push_back(e);
    }
    return !out.empty();
}

bool ensure_wsstartup() {
    static bool inited = false;
    if (!inited) {
        WSADATA wsa;
        if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) {
            set_error("WSAStartup 失败");
            return false;
        }
        inited = true;
    }
    return true;
}

void tune_socket(SOCKET s) {
    int bufsize = 4 * 1024 * 1024;
    setsockopt(s, SOL_SOCKET, SO_SNDBUF, (const char*)&bufsize, sizeof(bufsize));
    setsockopt(s, SOL_SOCKET, SO_RCVBUF, (const char*)&bufsize, sizeof(bufsize));
    int one = 1;
    setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof(one));
}

} // namespace

extern "C" {

int pt_send_files(const char* host, uint16_t port, const char* files_json,
                  PTProgressCallback cb, void* context) {
    g_cancel.store(false);
    g_last_error[0] = 0;
    if (!ensure_wsstartup()) return 1;

    std::vector<FileEntry> files;
    if (!parse_files_json(files_json, files)) {
        set_error("文件列表 JSON 解析失败");
        return 2;
    }

    // 统计总大小
    uint64_t total = 0;
    for (auto& f : files) {
        FILE* fp = _wfopen(f.path.c_str(), L"rb");
        if (!fp) { set_error("无法打开文件"); return 3; }
        fseek(fp, 0, SEEK_END);
        f.size = (uint64_t)_ftelli64(fp);
        fclose(fp);
        total += f.size;
    }

    SOCKET s = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) { set_error("socket 失败"); return 4; }
    tune_socket(s);

    sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    InetPtonA(AF_INET, host, &addr.sin_addr);

    if (::connect(s, (sockaddr*)&addr, sizeof(addr)) != 0) {
        set_error("连接 %s:%d 失败: %d", host, port, WSAGetLastError());
        closesocket(s);
        return 5;
    }
    if (cb) cb(context, 0, 0, total, "已连接");

    // ---- 发文件头：magic + version + 文件数
    std::vector<char> head;
    put32(head, PT_MAGIC);
    head.push_back((char)(PT_VERSION & 0xff));
    put32(head, (uint32_t)files.size());
    if (!send_all(s, head.data(), (int)head.size())) { closesocket(s); return 6; }

    uint64_t transferred = 0;
    std::vector<char> buf(CHUNK);

    for (const auto& f : files) {
        // 每个文件的元数据：name_len(4) + name + size(8)
        std::vector<char> meta;
        put32(meta, (uint32_t)f.name.size());
        meta.insert(meta.end(), f.name.begin(), f.name.end());
        put64(meta, f.size);
        if (!send_all(s, meta.data(), (int)meta.size())) { closesocket(s); return 7; }

        FILE* fp = _wfopen(f.path.c_str(), L"rb");
        if (!fp) { set_error("打开文件失败"); closesocket(s); return 8; }

        uint64_t remaining = f.size;
        while (remaining > 0) {
            if (g_cancel.load()) { fclose(fp); closesocket(s); return 9; }
            size_t want = (size_t)(remaining < CHUNK ? remaining : CHUNK);
            size_t got = fread(buf.data(), 1, want, fp);
            if (got == 0) break;
            if (!send_all(s, buf.data(), (int)got)) { fclose(fp); closesocket(s); return 10; }
            remaining -= got;
            transferred += got;
            if (cb) cb(context, 1, transferred, total, NULL);
        }
        fclose(fp);
    }

    if (cb) cb(context, 3, transferred, total, "发送完成");
    closesocket(s);
    return 0;
}

int pt_receive_files(uint16_t port, const char* out_dir,
                     PTProgressCallback cb, void* context) {
    g_cancel.store(false);
    g_last_error[0] = 0;
    if (!ensure_wsstartup()) return 1;

    std::wstring dir = utf8_to_wide(out_dir);
    CreateDirectoryW(dir.c_str(), NULL);

    SOCKET listener = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (listener == INVALID_SOCKET) { set_error("socket 失败"); return 2; }
    tune_socket(listener);

    sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = INADDR_ANY;
    if (::bind(listener, (sockaddr*)&addr, sizeof(addr)) != 0) {
        set_error("绑定端口 %d 失败（可能被占用）", port);
        closesocket(listener);
        return 3;
    }
    if (::listen(listener, 1) != 0) { closesocket(listener); return 4; }

    if (cb) cb(context, 0, 0, 0, "等待发送方连接");

    SOCKET s = ::accept(listener, NULL, NULL);
    closesocket(listener);
    if (s == INVALID_SOCKET) { set_error("accept 失败"); return 5; }
    tune_socket(s);

    // 读文件头
    char head[9];
    if (!recv_all(s, head, 9)) { closesocket(s); return 6; }
    if (get32(head) != PT_MAGIC) { set_error("协议 magic 不匹配"); closesocket(s); return 7; }
    uint8_t ver = (uint8_t)head[4];
    uint32_t file_count = get32(head + 5);
    if (ver != PT_VERSION) { set_error("协议版本不支持: %d", ver); closesocket(s); return 8; }

    uint64_t total_received = 0;
    std::vector<char> buf(CHUNK);

    for (uint32_t i = 0; i < file_count; ++i) {
        char nl[4];
        if (!recv_all(s, nl, 4)) { closesocket(s); return 9; }
        uint32_t name_len = get32(nl);
        if (name_len == 0 || name_len > 4096) { set_error("文件名长度非法"); closesocket(s); return 10; }
        std::vector<char> namebuf(name_len);
        if (!recv_all(s, namebuf.data(), name_len)) { closesocket(s); return 11; }
        std::string name(namebuf.begin(), namebuf.end());

        char sz[8];
        if (!recv_all(s, sz, 8)) { closesocket(s); return 12; }
        uint64_t file_size = get64(sz);

        // 安全：去掉路径分隔符和盘符，但保留文件名里的点（如 report.txt）
        std::string safe;
        for (char c : name) {
            if (c == '\\' || c == '/' || c == ':') safe += '_';
            else safe += c;
        }
        // 阻止 ".." 路径穿越（连续两个点开头）
        while (!safe.empty() && safe[0] == '.') safe.erase(safe.begin());
        if (safe.empty()) safe = "unnamed";

        std::wstring outpath = dir + L"\\" + utf8_to_wide(safe.c_str());
        FILE* fp = _wfopen(outpath.c_str(), L"wb");
        if (!fp) { set_error("无法创建输出文件"); closesocket(s); return 13; }

        uint64_t remaining = file_size;
        while (remaining > 0) {
            if (g_cancel.load()) { fclose(fp); closesocket(s); return 14; }
            size_t want = (size_t)(remaining < CHUNK ? remaining : CHUNK);
            if (!recv_all(s, buf.data(), (int)want)) { fclose(fp); closesocket(s); return 15; }
            fwrite(buf.data(), 1, want, fp);
            remaining -= want;
            total_received += want;
            if (cb) cb(context, 2, total_received, 0, NULL);
        }
        fclose(fp);
    }

    if (cb) cb(context, 3, total_received, total_received, "接收完成");
    closesocket(s);
    return 0;
}

void pt_cancel(void) {
    g_cancel.store(true);
}

const char* pt_last_error(void) {
    std::lock_guard<std::mutex> lk(g_err_mutex);
    return g_last_error;
}

} // extern "C"
