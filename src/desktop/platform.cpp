#include "platform.hpp"
#include "connection_setup.hpp"
#include "package_query.hpp"
#include "profile_store.hpp"
#include "protocol.hpp"
#include "startup.hpp"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>
#include <tlhelp32.h>
#include <wincred.h>
#include <algorithm>
#include <array>
#include <charconv>
#include <fstream>
#include <stdexcept>

namespace scau::desktop {
namespace {
constexpr wchar_t run_key[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
struct RegKey {
    HKEY value{};
    ~RegKey() { if (value) RegCloseKey(value); }
};
void set_bit(const std::filesystem::path &file, const wchar_t *key, bool value) {
    if (!WritePrivateProfileStringW(L"Desktop", key, value ? L"1" : L"0", file.c_str()))
        throw std::runtime_error("Cannot save preferences");
}
std::wstring trim_ws(std::wstring_view s) {
    while (!s.empty() && (s.front() == L' ' || s.front() == L'\t' || s.front() == L'\r')) s.remove_prefix(1);
    while (!s.empty() && (s.back() == L' ' || s.back() == L'\t' || s.back() == L'\r')) s.remove_suffix(1);
    return std::wstring(s);
}
unsigned parse_ini_uint(std::wstring_view text, unsigned fallback) noexcept {
    while (!text.empty() && (text.front() == L' ' || text.front() == L'\t')) text.remove_prefix(1);
    if (text.empty()) return fallback;
    unsigned v = 0;
    for (wchar_t ch : text) {
        if (ch < L'0' || ch > L'9') break;
        v = v * 10 + unsigned(ch - L'0');
    }
    return v;
}
} // namespace

bool CredentialStore::read(Credential &value) const {
    value.clear();
    PCREDENTIALW raw = nullptr;
    if (!CredReadW(target_.c_str(), CRED_TYPE_GENERIC, 0, &raw)) {
        if (GetLastError() == ERROR_NOT_FOUND) return false;
        throw std::runtime_error("Cannot read Windows credential manager");
    }
    struct Free {
        PCREDENTIALW p;
        ~Free() {
            if (p) {
                if (p->CredentialBlob) SecureZeroMemory(p->CredentialBlob, p->CredentialBlobSize);
                CredFree(p);
            }
        }
    } free{raw};
    if (!raw->UserName || !raw->CredentialBlob || raw->CredentialBlobSize % sizeof(wchar_t) ||
        raw->CredentialBlobSize > 512)
        throw std::runtime_error("Invalid saved credential");
    value.username = raw->UserName;
    value.password.assign(reinterpret_cast<wchar_t *>(raw->CredentialBlob),
                          raw->CredentialBlobSize / sizeof(wchar_t));
    if (value.username.empty() || value.password.empty())
        throw std::runtime_error("Invalid saved credential");
    return true;
}

void CredentialStore::write(const Credential &value) const {
    if (value.username.empty() || value.password.empty() || value.password.size() > 256 ||
        value.username.size() > 256 || value.password.find(L'\0') != std::wstring::npos ||
        value.username.find(L'\0') != std::wstring::npos)
        throw std::runtime_error("Invalid credential length");
    CREDENTIALW record{};
    record.Type = CRED_TYPE_GENERIC;
    record.TargetName = const_cast<wchar_t *>(target_.c_str());
    record.UserName = const_cast<wchar_t *>(value.username.c_str());
    record.CredentialBlob = reinterpret_cast<LPBYTE>(const_cast<wchar_t *>(value.password.data()));
    record.CredentialBlobSize = static_cast<DWORD>(value.password.size() * sizeof(wchar_t));
    record.Persist = CRED_PERSIST_LOCAL_MACHINE;
    if (!CredWriteW(&record, 0))
        throw std::runtime_error("Cannot save Windows credential");
}

void CredentialStore::erase() const {
    if (!CredDeleteW(target_.c_str(), CRED_TYPE_GENERIC, 0) && GetLastError() != ERROR_NOT_FOUND)
        throw std::runtime_error("Cannot remove saved credential");
}

std::filesystem::path executable_path() {
    std::array<wchar_t, 32768> text{};
    const auto size = GetModuleFileNameW(nullptr, text.data(), DWORD(text.size()));
    if (!size || size >= text.size())
        throw std::runtime_error("Cannot locate application");
    return text.data();
}

std::wstring quote_argument(std::wstring_view value) {
    std::wstring out = L"\"";
    std::size_t slashes = 0;
    for (wchar_t c : value) {
        if (c == L'\\') { ++slashes; continue; }
        out.append(c == L'"' ? slashes * 2 + 1 : slashes, L'\\');
        slashes = 0;
        out += c;
    }
    out.append(slashes * 2, L'\\');
    out += L'"';
    return out;
}

std::wstring startup_command(const std::filesystem::path &path) {
    return quote_argument(std::filesystem::absolute(path).wstring()) + L" --startup";
}

bool auto_start_enabled() {
    try { if (startup_task_enabled(startup_task_name())) return true; } catch (const std::exception&) {}
    RegKey key;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, run_key, 0, KEY_QUERY_VALUE, &key.value) != ERROR_SUCCESS)
        return false;
    DWORD type = 0, size = 0;
    return RegQueryValueExW(key.value, L"SCAULink", nullptr, &type, nullptr, &size) == ERROR_SUCCESS &&
           type == REG_SZ && size > sizeof(wchar_t);
}

void set_auto_start(bool enabled, const std::filesystem::path &executable) {
    configure_startup_task(enabled, executable, startup_task_name());
    RegKey key;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, run_key, 0, nullptr, 0, KEY_SET_VALUE, nullptr, &key.value,
                        nullptr) != ERROR_SUCCESS)
        throw std::runtime_error("Cannot update Windows startup");
    const auto result = RegDeleteValueW(key.value, L"SCAULink");
    if (result != ERROR_SUCCESS && result != ERROR_FILE_NOT_FOUND)
        throw std::runtime_error("Cannot disable Windows startup");
}

std::vector<ConnectionMode> parse_startup_modes(std::wstring_view text) {
    std::vector<ConnectionMode> modes;
    if (text.empty() || text == L"last") return modes;
    while (!text.empty()) {
        if (text.front() < L'0' || text.front() > L'2') return {};
        const auto mode = ConnectionMode(text.front() - L'0');
        if (std::find(modes.begin(), modes.end(), mode) != modes.end()) return {};
        modes.push_back(mode);
        text.remove_prefix(1);
        if (text.empty()) break;
        if (text.front() != L',' || text.size() < 2 || modes.size() == 3) return {};
        text.remove_prefix(1);
    }
    return modes;
}

std::vector<ConnectionMode> startup_connection_modes(const Settings& settings) {
    return settings.startup_modes.empty() ? std::vector<ConnectionMode>{settings.mode} : settings.startup_modes;
}

bool DailyReconnect::due(const Settings &settings, const SYSTEMTIME &local) {
    const unsigned day = local.wYear * 10000u + local.wMonth * 100u + local.wDay;
    const unsigned minute = local.wHour * 60u + local.wMinute;
    const unsigned target = settings.daily_reconnect ? settings.reconnect_minute : 1440;
    const bool crossed = target == target_ && previous_day_ != 0 &&
        (day > previous_day_ || (day == previous_day_ && previous_minute_ < target));
    target_ = target;
    previous_day_ = day;
    previous_minute_ = minute;
    if (!crossed || minute < target || day <= last_run_) return false;
    last_run_ = day;
    return true;
}

// Single-pass INI read (one GetPrivateProfileSectionW call instead of 6 separate file open/close cycles).
Settings load_settings(const std::filesystem::path &directory, bool include_auto_start) {
    Settings settings{};
    if (include_auto_start) settings.auto_start = auto_start_enabled();
    const auto file = directory / L"settings.ini";
    wchar_t buffer[4096]{};
    const DWORD count = GetPrivateProfileSectionW(L"Desktop", buffer, DWORD(std::size(buffer)), file.c_str());
    for (const wchar_t *p = buffer; p < buffer + count && *p;) {
        const std::wstring_view entry(p);
        p += entry.size() + 1;
        const auto eq = entry.find(L'=');
        if (eq == std::wstring_view::npos) continue;
        const auto key = entry.substr(0, eq);
        const auto val = entry.substr(eq + 1);
        if (_wcsicmp(std::wstring(key).c_str(), L"MiniMode") == 0) settings.mini = parse_ini_uint(val, 0) != 0;
        else if (_wcsicmp(std::wstring(key).c_str(), L"SilentStartup") == 0) settings.silent = parse_ini_uint(val, 0) != 0;
        else if (_wcsicmp(std::wstring(key).c_str(), L"DailyReconnect") == 0) settings.daily_reconnect = parse_ini_uint(val, 0) != 0;
        else if (_wcsicmp(std::wstring(key).c_str(), L"ConnectionMode") == 0) {
            const auto m = parse_ini_uint(val, 0);
            settings.mode = m == 2 ? ConnectionMode::Wireless8021x : m == 1 ? ConnectionMode::WirelessWeb : ConnectionMode::Wired;
        } else if (_wcsicmp(std::wstring(key).c_str(), L"StartupModes") == 0) {
            settings.startup_modes = parse_startup_modes(trim_ws(val));
        } else if (_wcsicmp(std::wstring(key).c_str(), L"ReconnectMinute") == 0) {
            const auto minute = parse_ini_uint(val, 360);
            if (minute < 1440) settings.reconnect_minute = minute;
        }
    }
    return settings;
}

void save_settings(const std::filesystem::path &directory, const Settings &s) {
    if (s.reconnect_minute >= 1440) throw std::invalid_argument("Invalid daily reconnect time");
    std::wstring plan;
    for (const auto mode : s.startup_modes) {
        if (mode != ConnectionMode::Wired && mode != ConnectionMode::WirelessWeb && mode != ConnectionMode::Wireless8021x)
            throw std::invalid_argument("Invalid startup connection mode");
        if (!plan.empty()) plan += L',';
        plan += wchar_t(L'0' + int(mode));
    }
    if (!plan.empty() && parse_startup_modes(plan).size() != s.startup_modes.size())
        throw std::invalid_argument("Duplicate startup connection mode");
    std::filesystem::create_directories(directory);
    const auto file = directory / L"settings.ini";
    if (!WritePrivateProfileStringW(L"Desktop", L"ReconnectMinute",
            std::to_wstring(s.reconnect_minute).c_str(), file.c_str()))
        throw std::runtime_error("Cannot save daily reconnect time");
    set_bit(file, L"DailyReconnect", s.daily_reconnect);
    set_bit(file, L"MiniMode", s.mini);
    set_bit(file, L"SilentStartup", s.silent);
    if (!WritePrivateProfileStringW(L"Desktop", L"StartupModes", plan.empty() ? L"last" : plan.c_str(), file.c_str()))
        throw std::runtime_error("Cannot save startup connection modes");
    if (!WritePrivateProfileStringW(L"Desktop", L"ConnectionMode",
            s.mode == ConnectionMode::Wireless8021x ? L"2" : s.mode == ConnectionMode::WirelessWeb ? L"1" : L"0", file.c_str()))
        throw std::runtime_error("Cannot save connection mode");
}

bool original_client_running() {
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return true;
    PROCESSENTRY32W entry{sizeof(entry)};
    bool found = false;
    if (Process32FirstW(snapshot, &entry))
        do {
            if (_wcsicmp(entry.szExeFile, L"8021x.exe") == 0) { found = true; break; }
        } while (Process32NextW(snapshot, &entry));
    CloseHandle(snapshot);
    return found;
}

std::wstring adapter_name(const std::filesystem::path &file) {
    const auto profile = load_profile(file);
    ULONG size = 16384;
    Bytes bytes(size);
    auto *adapters = reinterpret_cast<IP_ADAPTER_ADDRESSES *>(bytes.data());
    auto status = GetAdaptersAddresses(AF_INET, 0, nullptr, adapters, &size);
    if (status == ERROR_BUFFER_OVERFLOW) {
        bytes.resize(size);
        adapters = reinterpret_cast<IP_ADAPTER_ADDRESSES *>(bytes.data());
        status = GetAdaptersAddresses(AF_INET, 0, nullptr, adapters, &size);
    }
    if (status != NO_ERROR) return L"以太网";
    for (auto *a = adapters; a; a = a->Next) {
        if (a->PhysicalAddressLength == 6 && a->IfType == IF_TYPE_ETHERNET_CSMACD &&
            std::equal(profile.local.begin(), profile.local.end(), a->PhysicalAddress))
            return a->FriendlyName ? a->FriendlyName : L"以太网";
    }
    return L"网卡未找到";
}

bool adapter_ready(const std::array<unsigned char, 6> &mac) {
    ULONG size = 16384;
    Bytes bytes(size);
    auto *adapters = reinterpret_cast<IP_ADAPTER_ADDRESSES *>(bytes.data());
    auto status = GetAdaptersAddresses(
        AF_INET, GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_ANYCAST, nullptr,
        adapters, &size);
    if (status == ERROR_BUFFER_OVERFLOW) {
        bytes.resize(size);
        adapters = reinterpret_cast<IP_ADAPTER_ADDRESSES *>(bytes.data());
        status = GetAdaptersAddresses(
            AF_INET, GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_ANYCAST, nullptr,
            adapters, &size);
    }
    if (status != NO_ERROR) return false;
    for (auto *a = adapters; a; a = a->Next) {
        if (a->PhysicalAddressLength != 6 || a->IfType != IF_TYPE_ETHERNET_CSMACD ||
            a->OperStatus != IfOperStatusUp || !std::equal(mac.begin(), mac.end(), a->PhysicalAddress))
            continue;
        MIB_IF_ROW2 row{};
        row.InterfaceLuid = a->Luid;
        return GetIfEntry2(&row) == NO_ERROR && row.InterfaceAndOperStatusFlags.HardwareInterface != 0;
    }
    return false;
}

std::filesystem::path locate_profile(const std::filesystem::path &directory,
                                     const std::filesystem::path &) {
    return prepare_connection(directory).path;
}

std::string to_gbk(std::wstring_view value) {
    BOOL replaced = false;
    const auto size = WideCharToMultiByte(936, WC_NO_BEST_FIT_CHARS, value.data(), int(value.size()), nullptr, 0,
                                          nullptr, &replaced);
    if (size <= 0 || size > 256) throw std::runtime_error("Credential length is invalid");
    std::string out(size, '\0');
    WideCharToMultiByte(936, WC_NO_BEST_FIT_CHARS, value.data(), int(value.size()), out.data(), size, nullptr,
                        &replaced);
    if (replaced) throw std::runtime_error("Credential characters cannot be encoded");
    return out;
}

namespace {
// Zero-allocation JSON field extraction for trusted local JSONL log files.
std::string_view json_str_view(std::string_view line, std::string_view marker) noexcept {
    auto offset = line.find(marker);
    if (offset == std::string_view::npos) return {};
    offset += marker.size();
    const auto end = line.find('"', offset);
    if (end == std::string_view::npos || end - offset > 128) return {};
    return line.substr(offset, end - offset);
}

std::optional<unsigned> json_num_view(std::string_view line, std::string_view marker) noexcept {
    const auto offset = line.find(marker);
    if (offset == std::string_view::npos) return {};
    const auto begin = line.data() + offset + marker.size();
    unsigned value{};
    const auto parsed = std::from_chars(begin, line.data() + line.size(), value);
    if (parsed.ec != std::errc{} || parsed.ptr == line.data() + line.size() ||
        (*parsed.ptr != ',' && *parsed.ptr != '}')) return {};
    return value;
}

struct EventSpec {
    std::string_view key;
    const wchar_t *title;
    LogLevel level;
};

// Sorted lexicographically for O(log N) binary search in a single lookup.
constexpr EventSpec event_specs[]{
    {"account_attempt", L"开始登录", LogLevel::Info},
    {"account_next", L"正在切换下一个账号", LogLevel::Warning},
    {"account_order_changed", L"账号排序已保存", LogLevel::Info},
    {"account_pinned", L"账号已置顶", LogLevel::Info},
    {"account_removed", L"账号已删除", LogLevel::Info},
    {"account_retry", L"正在重试账号", LogLevel::Warning},
    {"accounts_exhausted", L"所有账号登录失败", LogLevel::Error},
    {"campus_change_not_applied", L"校园网操作未完成", LogLevel::Warning},
    {"campus_change_unknown", L"校园网操作结果未确认", LogLevel::Warning},
    {"campus_paused", L"校园网已暂停", LogLevel::Success},
    {"campus_resumed", L"校园网已恢复", LogLevel::Success},
    {"capture_adapter_open_failed", L"无法打开有线网卡，请检查抓包驱动和权限", LogLevel::Error},
    {"capture_driver_unavailable", L"有线抓包驱动未就绪，请检查服务和权限", LogLevel::Error},
    {"connection_ready", L"连接参数已准备", LogLevel::Info},
    {"connection_setup_failed", L"连接参数准备失败", LogLevel::Error},
    {"credentials_saved", L"登录凭据已保存", LogLevel::Info},
    {"desktop_authentication_error", L"登录失败", LogLevel::Error},
    {"error", L"认证环境异常", LogLevel::Error},
    {"internet_probe_failed", L"互联网检查未通过", LogLevel::Warning},
    {"internet_probe_ok", L"互联网检查通过", LogLevel::Success},
    {"original_client_conflict", L"锐捷客户端正在运行", LogLevel::Error},
    {"package_query_credential_unavailable", L"套餐查询：无法读取本机保存的凭据", LogLevel::Error},
    {"package_query_restarted_after_connection", L"连接已恢复，重新查询套餐", LogLevel::Info},
    {"password_change_rejected", L"修改密码未完成", LogLevel::Error},
    {"password_change_unknown", L"修改密码结果未确认", LogLevel::Warning},
    {"password_changed", L"校园网密码已修改", LogLevel::Success},
    {"preferences_saved", L"设置已保存", LogLevel::Info},
    {"sam_server_terminated", L"校园网已下线", LogLevel::Warning},
    {"scheduled_reconnect", L"定时重连已启动", LogLevel::Info},
    {"server_failure_empty_reason", L"正在重试认证", LogLevel::Warning},
    {"server_failure_unrecognized", L"认证未通过", LogLevel::Error},
    {"server_failure_with_reason", L"校园网拒绝认证", LogLevel::Error},
    {"startup_registration_failed", L"登录自启配置失败，保留原启动方式", LogLevel::Error},
    {"supervisor_error", L"认证核心启动失败", LogLevel::Error},
    {"supervisor_protocol_error", L"认证核心通信失败", LogLevel::Error},
    {"supervisor_retry_exhausted", L"自动恢复已停止", LogLevel::Error},
    {"supervisor_stopped", L"已断开连接", LogLevel::Info},
    {"transport_lost", L"网卡连接中断", LogLevel::Warning},
    {"waiting_for_network", L"等待有线网络", LogLevel::Warning},
    {"wireless_portal_approved", L"无线认证页面已确认", LogLevel::Info},
    {"wireless_preflight_ok", L"无线连接已准备", LogLevel::Info},
    {"wlan_8021x_authenticated", L"无线 802.1X 认证完成", LogLevel::Info},
    {"wlan_8021x_connect_requested", L"正在连接 SCAUNET_1x", LogLevel::Info},
    {"worker_authenticated", L"连接成功", LogLevel::Success},
    {"worker_crashed", L"认证核心异常退出", LogLevel::Error},
    {"worker_network_available", L"网络已连通，账号未确认", LogLevel::Success},
    {"worker_restart_scheduled", L"正在自动恢复", LogLevel::Warning},
    {"worker_unauthenticated", L"正在重新连接", LogLevel::Warning},
};

bool resolve_event(std::string_view event, std::string_view detail, std::optional<unsigned> value,
                   const wchar_t *&title, LogLevel &level) noexcept {
    if (event == "package_query_state" && value) {
        switch (PackageState(*value)) {
        case PackageState::Ready: title = L"套餐查询完成"; level = LogLevel::Success; return true;
        case PackageState::Partial: title = L"套餐查询：部分信息未提供"; level = LogLevel::Warning; return true;
        case PackageState::Loading: title = L"套餐查询中"; level = LogLevel::Info; return true;
        case PackageState::CertificateError: title = L"套餐查询：证书校验失败"; level = LogLevel::Error; return true;
        case PackageState::NetworkError: title = L"套餐查询：网络异常"; level = LogLevel::Error; return true;
        case PackageState::AuthError: title = L"套餐查询：登录未通过"; level = LogLevel::Error; return true;
        case PackageState::Unsupported: title = L"套餐查询：数据不可用"; level = LogLevel::Error; return true;
        case PackageState::TlsError: title = L"套餐查询：TLS 连接失败"; level = LogLevel::Error; return true;
        default: return false;
        }
    }
    if (event == "package_query_summary" && value) {
        level = LogLevel::Warning;
        switch (PackageSummaryResult(*value)) {
        case PackageSummaryResult::Empty: title = L"套餐摘要：学校返回空内容"; return true;
        case PackageSummaryResult::DecodeError: title = L"套餐摘要：内容编码无法解码"; return true;
        case PackageSummaryResult::Html: title = L"套餐摘要：学校返回网页，未取得账号数据"; return true;
        case PackageSummaryResult::InvalidJson: title = L"套餐摘要：返回格式无法解析"; return true;
        case PackageSummaryResult::MissingEnvelope: title = L"套餐摘要：缺少账号摘要"; return true;
        case PackageSummaryResult::InvalidEnvelope: title = L"套餐摘要：账号摘要格式不兼容"; return true;
        case PackageSummaryResult::MissingItems: title = L"套餐摘要：缺少信息列表"; return true;
        case PackageSummaryResult::InvalidItems: title = L"套餐摘要：信息列表格式不兼容"; return true;
        case PackageSummaryResult::EmptyItems: title = L"套餐摘要：信息列表为空"; return true;
        case PackageSummaryResult::TooManyItems: title = L"套餐摘要：信息列表超出限制"; return true;
        case PackageSummaryResult::UnrecognizedItems: title = L"套餐摘要：未识别到余额等字段"; return true;
        case PackageSummaryResult::TooLarge: title = L"套餐摘要：返回内容超出限制"; return true;
        case PackageSummaryResult::InvalidHttp: title = L"套餐摘要：HTTP 响应不完整或格式异常"; return true;
        default: return false;
        }
    }
    if (event == "connection_state") {
        if (detail == "waiting-for-link") { title = L"等待网线接入"; level = LogLevel::Warning; return true; }
        if (detail == "suspended") { title = L"系统已休眠"; level = LogLevel::Info; return true; }
        if (detail == "resume-delay") { title = L"正在恢复网络"; level = LogLevel::Info; return true; }
        if (detail == "rejected") { title = L"认证已停止"; level = LogLevel::Error; return true; }
        return false;
    }
    const auto *begin = std::begin(event_specs);
    const auto *end = std::end(event_specs);
    const auto *it = std::lower_bound(begin, end, event,
                                      [](const EventSpec &spec, std::string_view key) { return spec.key < key; });
    if (it != end && it->key == event) {
        title = it->title;
        level = it->level;
        return true;
    }
    return false;
}
} // namespace

bool parse_log_line(std::string_view line, LogRecord &out) {
    if (line.size() > 2048) return false;
    const auto event = json_str_view(line, "\"event\":\"");
    if (event.empty()) return false;
    const auto detail = json_str_view(line, "\"detail\":\"");
    const auto value = json_num_view(line, "\"value\":");
    const wchar_t *title = nullptr;
    LogLevel level = LogLevel::Info;
    if (!resolve_event(event, detail, value, title, level)) return false;
    const auto time = parse_log_time(json_str_view(line, "\"time\":\""));
    if (!time) return false;
    out.timestamp_ms = time;
    out.level = level;
    out.title = title;
    out.time_label.clear();
    out.event.assign(event);
    return true;
}

LogResult read_log_records(const std::filesystem::path &directory, const LogQuery &query, std::size_t limit) {
    LogSelection selection(query, limit);
    if (!std::filesystem::is_directory(directory))
        return selection.finish();
    std::vector<std::filesystem::path> paths;
    for (const auto &entry : std::filesystem::directory_iterator(directory))
        if (entry.is_regular_file() && entry.path().extension() == L".jsonl" &&
            entry.path().filename().wstring().starts_with(L"session-"))
            paths.push_back(entry.path());
    std::sort(paths.rbegin(), paths.rend());
    if (std::filesystem::is_regular_file(directory / L"desktop.jsonl"))
        paths.push_back(directory / L"desktop.jsonl");
    std::string line;
    LogRecord record;
    for (const auto &path : paths) {
        std::ifstream in(path, std::ios::binary);
        if (!in) continue;
        while (std::getline(in, line)) {
            if (parse_log_line(line, record))
                selection.consider(std::move(record));
        }
    }
    return selection.finish();
}

std::vector<std::wstring> read_recent_logs(const std::filesystem::path &directory) {
    std::vector<std::wstring> lines;
    for (const auto &row : read_log_records(directory, {}, 200).entries)
        lines.push_back(row.time_label + L"  " + row.title);
    return lines;
}
} // namespace scau::desktop
