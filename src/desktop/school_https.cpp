#include <winsock2.h>
#include <ws2tcpip.h>
#include "school_https.hpp"
#include "interface_dns.hpp"
#include <openssl/err.h>
#include <openssl/ssl.h>
#include <algorithm>
#include <array>
#include <climits>
#include <map>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace scau::desktop::detail {
namespace {
constexpr char host[] = "mavis.scau.edu.cn";

struct Socket {
    SOCKET value = INVALID_SOCKET;
    ~Socket() { if (value != INVALID_SOCKET) closesocket(value); }
    Socket() = default;
    explicit Socket(SOCKET s) : value(s) {}
    Socket(const Socket&) = delete;
};
struct Winsock {
    int error{};
    Winsock() { WSADATA data{}; error = WSAStartup(MAKEWORD(2, 2), &data); }
    ~Winsock() { if (!error) WSACleanup(); }
};
struct Addresses {
    PADDRINFOEXW value{};
    ~Addresses() { if (value) FreeAddrInfoExW(value); }
};
struct Wipe {
    std::string& value;
    ~Wipe() { if (!value.empty()) SecureZeroMemory(value.data(), value.size()); }
};

// Short-TTL DNS cache keyed by interface index so multi-request package/campus queries
// avoid repeating 3-4 redundant DNS round-trips. Cleared automatically on connect error.
struct DnsEntry {
    std::vector<sockaddr_storage> addrs;
    std::vector<int> lengths;
    std::uint64_t expires_ms{};
};
std::mutex g_dns_mutex;
std::map<unsigned, DnsEntry> g_dns_cache;

// Verified TLS 1.2 session cache for 1-RTT abbreviated handshakes across sequential queries.
struct SessionCache {
    std::mutex mutex;
    SSL_SESSION* session{};
    std::uint64_t expires_ms{};
    ~SessionCache() { if (session) SSL_SESSION_free(session); }
    SSL_SESSION* acquire() {
        std::lock_guard lock(mutex);
        if (!session || GetTickCount64() >= expires_ms) return nullptr;
        SSL_SESSION_up_ref(session);
        return session;
    }
    void store(SSL_SESSION* next) {
        if (!next) return;
        std::lock_guard lock(mutex);
        if (session) SSL_SESSION_free(session);
        session = next;
        expires_ms = GetTickCount64() + 300000;
    }
    void clear() {
        std::lock_guard lock(mutex);
        if (session) { SSL_SESSION_free(session); session = nullptr; }
        expires_ms = 0;
    }
} g_tls_session;

bool stopped(const std::atomic_bool* cancel) { return cancel && cancel->load(std::memory_order_relaxed); }

bool wait_socket(SOCKET socket, bool writing, std::uint64_t deadline, TlsDiagnostics& info,
                 const std::atomic_bool* cancel) {
    while (!stopped(cancel)) {
        const auto now = GetTickCount64();
        if (now >= deadline) break;
        const auto milliseconds = std::min<std::uint64_t>(200, deadline - now);
        timeval timeout{long(milliseconds / 1000), long(milliseconds % 1000 * 1000)};
        fd_set ready{}, errors{};
        FD_ZERO(&ready); FD_ZERO(&errors);
        FD_SET(socket, &ready); FD_SET(socket, &errors);
        const auto n = select(0, writing ? nullptr : &ready, writing ? &ready : nullptr, &errors, &timeout);
        if (n == SOCKET_ERROR) { info.socket_error = WSAGetLastError(); return false; }
        if (n > 0) {
            if (FD_ISSET(socket, &errors)) {
                int error{}, size = sizeof(error);
                getsockopt(socket, SOL_SOCKET, SO_ERROR, reinterpret_cast<char*>(&error), &size);
                info.socket_error = error ? error : WSAECONNABORTED;
                return false;
            }
            if (FD_ISSET(socket, &ready)) return true;
        }
    }
    info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAETIMEDOUT;
    return false;
}

SSL_CTX* context() {
    static const std::unique_ptr<SSL_CTX, decltype(&SSL_CTX_free)> value = [] {
        if (OPENSSL_init_ssl(OPENSSL_INIT_NO_LOAD_CONFIG, nullptr) != 1)
            throw std::runtime_error("Cannot initialize package TLS");
        std::unique_ptr<SSL_CTX, decltype(&SSL_CTX_free)> ctx(SSL_CTX_new(TLS_client_method()), SSL_CTX_free);
        if (!ctx) throw std::runtime_error("Cannot create package TLS context");
        SSL_CTX_set_verify(ctx.get(), SSL_VERIFY_NONE, nullptr);
        SSL_CTX_set_security_level(ctx.get(), 0); // User-authorized MD5/1024-bit school certificate.
        if (SSL_CTX_set_min_proto_version(ctx.get(), TLS1_2_VERSION) != 1 ||
            SSL_CTX_set_max_proto_version(ctx.get(), TLS1_2_VERSION) != 1 ||
            SSL_CTX_set_cipher_list(ctx.get(),
                "ECDHE-RSA-AES256-GCM-SHA384:ECDHE-RSA-AES128-GCM-SHA256:"
                "ECDHE-RSA-AES256-SHA384:ECDHE-RSA-AES128-SHA256") != 1 ||
            SSL_CTX_set1_groups_list(ctx.get(), "P-256:P-384") != 1)
            throw std::runtime_error("Cannot configure package TLS");
        SSL_CTX_set_options(ctx.get(), SSL_OP_NO_COMPRESSION | SSL_OP_NO_RENEGOTIATION);
        return ctx;
    }();
    return value.get();
}

bool retry(SSL* ssl, int result, SOCKET socket, std::uint64_t deadline,
           TlsDiagnostics& info, const std::atomic_bool* cancel) {
    const int error = SSL_get_error(ssl, result);
    if (error == SSL_ERROR_WANT_READ || error == SSL_ERROR_WANT_WRITE)
        return wait_socket(socket, error == SSL_ERROR_WANT_WRITE, deadline, info, cancel);
    info.tls_error = ERR_peek_last_error();
    if (!info.tls_error) info.tls_error = static_cast<unsigned long>(error);
    return false;
}

// Fast O(1) readiness check before invoking full HTTP parser to avoid O(N^2) re-parsing per chunk.
bool maybe_complete(std::string_view wire, std::size_t& header_end) noexcept {
    if (header_end == std::string_view::npos) {
        header_end = wire.find("\r\n\r\n");
        if (header_end == std::string_view::npos) return wire.size() > maximum_http_header;
        return true; // Parse headers once they finish arriving.
    }
    return true;
}
} // namespace

const char* school_tls_version() noexcept { return OPENSSL_VERSION_TEXT; }

std::optional<std::wstring> decode_school_response(std::string_view bytes, std::string_view content_type) {
    if (bytes.empty() || bytes.size() > maximum_http_body) return {};
    UINT codepage = CP_UTF8;
    if (auto charset = content_type.find("charset="); charset != std::string_view::npos) {
        auto name = content_type.substr(charset + 8);
        if (!name.empty() && (name.front() == '"' || name.front() == '\'')) name.remove_prefix(1);
        name = name.substr(0, name.find_first_of(";\"' \t"));
        if (name == "gbk" || name == "gb2312") codepage = 936;
        else if (name == "gb18030") codepage = 54936;
        else if (name != "utf-8" && name != "utf8" && name != "us-ascii") return {};
    }
    if (codepage == CP_UTF8 && bytes.starts_with("\xef\xbb\xbf")) bytes.remove_prefix(3);
    if (bytes.empty()) return {};
    const auto count = MultiByteToWideChar(codepage, MB_ERR_INVALID_CHARS, bytes.data(), int(bytes.size()), nullptr, 0);
    if (!count) return {};
    std::wstring result(count, L'\0');
    if (MultiByteToWideChar(codepage, MB_ERR_INVALID_CHARS, bytes.data(), int(bytes.size()), result.data(), count) != count)
        return {};
    return result;
}

HttpsResult school_tls_exchange(std::uintptr_t raw_socket, std::string_view method, std::string_view path,
                                std::string_view body, std::uint64_t deadline,
                                TlsDiagnostics* diagnostics, const std::atomic_bool* cancel,
                                std::string_view session_cookie, bool require_school_certificate) {
    TlsDiagnostics local;
    auto& info = diagnostics ? *diagnostics : local;
    HttpsResult result;
    if ((method != "GET" && method != "POST") || !path.starts_with("/selfservice/") ||
        path.size() > 2048 || path.find_first_of("\r\n") != std::string_view::npos ||
        path.find('\0') != std::string_view::npos || body.size() > 8192 ||
        (!session_cookie.empty() && !valid_school_session(session_cookie))) {
        result.state = TransportState::ProtocolError;
        return result;
    }
    const auto socket = static_cast<SOCKET>(raw_socket);
    if (socket > INT_MAX) { info.socket_error = WSAEINVAL; return result; }
    u_long nonblocking = 1;
    if (ioctlsocket(socket, FIONBIO, &nonblocking)) { info.socket_error = WSAGetLastError(); return result; }
    ERR_clear_error();
    std::unique_ptr<SSL, decltype(&SSL_free)> ssl(SSL_new(context()), SSL_free);
    if (!ssl || SSL_set_tlsext_host_name(ssl.get(), host) != 1 ||
        SSL_set_fd(ssl.get(), static_cast<int>(socket)) != 1) {
        info.tls_error = ERR_peek_last_error();
        result.state = TransportState::TlsError;
        return result;
    }
    if (require_school_certificate) {
        if (auto* cached = g_tls_session.acquire()) {
            SSL_set_session(ssl.get(), cached);
            SSL_SESSION_free(cached);
        }
    }
    for (;;) {
        if (stopped(cancel) || GetTickCount64() >= deadline) {
            info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAETIMEDOUT;
            return result;
        }
        ERR_clear_error();
        const int connected = SSL_connect(ssl.get());
        if (connected == 1) break;
        if (!retry(ssl.get(), connected, socket, deadline, info, cancel)) {
            if (require_school_certificate) g_tls_session.clear();
            result.state = info.socket_error ? TransportState::NetworkError : TransportState::TlsError;
            return result;
        }
    }
    info.connected = true;
    if (require_school_certificate) {
        constexpr std::array<unsigned char, 32> school_certificate{
            0xa0, 0x04, 0xda, 0xd6, 0xce, 0x68, 0xce, 0xc7, 0x8b, 0x86, 0x8c, 0x3c, 0x00, 0x58, 0xa2, 0xb4,
            0xcb, 0x38, 0xb8, 0xd8, 0x25, 0x36, 0x80, 0xae, 0x04, 0x3f, 0x5f, 0xfd, 0xb7, 0xff, 0x61, 0xff};
        std::array<unsigned char, 32> fingerprint{};
        unsigned length{};
        const auto* peer = SSL_get0_peer_certificate(ssl.get());
        if (!peer || X509_digest(peer, EVP_sha256(), fingerprint.data(), &length) != 1 ||
            length != fingerprint.size() || fingerprint != school_certificate) {
            g_tls_session.clear();
            result.state = TransportState::CertificateError;
            return result;
        }
        g_tls_session.store(SSL_get1_session(ssl.get()));
    }
    std::string request;
    request.reserve(path.size() + body.size() + session_cookie.size() + 256);
    request = std::string(method) + " " + std::string(path) +
        " HTTP/1.1\r\nHost: mavis.scau.edu.cn:8443\r\nUser-Agent: SCAU-Link/0.16.0\r\n"
        "Accept: application/json, text/html\r\nAccept-Encoding: identity\r\nConnection: close\r\n";
    Wipe request_wipe{request};
    if (!session_cookie.empty()) { request += "Cookie: "; request += session_cookie; request += "\r\n"; }
    if (method == "POST") request += "Content-Type: application/x-www-form-urlencoded\r\n";
    request += "Content-Length: " + std::to_string(body.size()) + "\r\n\r\n";
    request.append(body);
    std::size_t written = 0;
    while (written < request.size()) {
        if (stopped(cancel) || GetTickCount64() >= deadline) {
            info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAETIMEDOUT;
            return result;
        }
        std::size_t count{};
        ERR_clear_error();
        const auto sent = SSL_write_ex(ssl.get(), request.data() + written, request.size() - written, &count);
        if (sent == 1) { written += count; continue; }
        if (!retry(ssl.get(), sent, socket, deadline, info, cancel)) {
            result.state = info.socket_error ? TransportState::NetworkError : TransportState::TlsError;
            return result;
        }
    }
    std::string wire;
    wire.reserve(16384);
    Wipe wire_wipe{wire};
    std::size_t header_end = std::string_view::npos;
    std::size_t expected_total = 0;
    bool chunked_mode = false;
    bool headers_checked = false;
    for (;;) {
        if (maybe_complete(wire, header_end)) {
            if (!headers_checked || (expected_total > 0 && wire.size() >= expected_total) ||
                (chunked_mode && wire.size() >= header_end + 9 &&
                 wire.find("0\r\n", header_end + 4) != std::string::npos) ||
                wire.size() > maximum_http_header + maximum_http_body) {
                result.response = parse_http_response(wire);
                if (result.response.invalid) { result.state = TransportState::ProtocolError; return result; }
                if (result.response.complete) {
                    result.state = TransportState::Complete;
                    SSL_shutdown(ssl.get());
                    return result;
                }
                if (!headers_checked && header_end != std::string_view::npos) {
                    headers_checked = true;
                    const auto hdr = std::string_view(wire).substr(0, header_end);
                    // Extract Content-Length or chunked hint once to skip intermediate O(N^2) parses.
                    for (std::size_t p = hdr.find("\r\n"); p != std::string_view::npos;) {
                        p += 2;
                        const auto next = hdr.find("\r\n", p);
                        const auto line = hdr.substr(p, next == std::string_view::npos ? hdr.size() - p : next - p);
                        const auto colon = line.find(':');
                        if (colon != std::string_view::npos) {
                            auto key = line.substr(0, colon);
                            if (key.size() == 14 && _strnicmp(key.data(), "content-length", 14) == 0) {
                                auto val = line.substr(colon + 1);
                                while (!val.empty() && (val.front() == ' ' || val.front() == '\t')) val.remove_prefix(1);
                                std::size_t cl = 0;
                                if (std::from_chars(val.data(), val.data() + val.size(), cl).ec == std::errc{})
                                    expected_total = header_end + 4 + cl;
                            } else if (key.size() == 17 && _strnicmp(key.data(), "transfer-encoding", 17) == 0) {
                                chunked_mode = true;
                            }
                        }
                        p = next;
                    }
                }
            }
        }
        if (stopped(cancel) || GetTickCount64() >= deadline) {
            info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAETIMEDOUT;
            return result;
        }
        char buffer[16384];
        std::size_t count{};
        ERR_clear_error();
        const auto received = SSL_read_ex(ssl.get(), buffer, sizeof(buffer), &count);
        if (received == 1) {
            if (wire.size() + count > maximum_http_header + maximum_http_body + 65536) {
                result.state = TransportState::ProtocolError;
                return result;
            }
            wire.append(buffer, count);
            continue;
        }
        const int error = SSL_get_error(ssl.get(), received);
        if (error == SSL_ERROR_ZERO_RETURN) {
            result.response = parse_http_response(wire, true);
            result.state = result.response.complete ? TransportState::Complete : TransportState::ProtocolError;
            return result;
        }
        if (error == SSL_ERROR_WANT_READ || error == SSL_ERROR_WANT_WRITE) {
            if (wait_socket(socket, error == SSL_ERROR_WANT_WRITE, deadline, info, cancel)) continue;
            return result;
        }
        info.tls_error = ERR_peek_last_error();
        if (!info.tls_error) info.tls_error = static_cast<unsigned long>(error);
        result.state = TransportState::TlsError;
        return result;
    }
}

HttpsResult school_https_request(std::string_view method, std::string_view path, std::string_view body,
                                 TlsDiagnostics* diagnostics, const std::atomic_bool* cancel,
                                 std::string_view session_cookie) {
    return school_https_request_on_interface(0, method, path, body, diagnostics, cancel, session_cookie);
}

HttpsResult school_https_request_on_interface(unsigned index, std::string_view method, std::string_view path,
                                 std::string_view body, TlsDiagnostics* diagnostics,
                                 const std::atomic_bool* cancel, std::string_view session_cookie) {
    TlsDiagnostics local;
    auto& info = diagnostics ? *diagnostics : local;
    info = {};
    HttpsResult failed;
    Winsock runtime;
    if (runtime.error) { info.socket_error = runtime.error; return failed; }
    const auto deadline = GetTickCount64() + 8000;

    std::vector<sockaddr_storage> addrs;
    std::vector<int> lengths;
    bool from_cache = false;
    {
        std::lock_guard lock(g_dns_mutex);
        if (const auto it = g_dns_cache.find(index); it != g_dns_cache.end() && GetTickCount64() < it->second.expires_ms) {
            addrs = it->second.addrs;
            lengths = it->second.lengths;
            from_cache = !addrs.empty();
        }
    }

    if (!from_cache) {
        if (index) {
            const auto resolved = resolve_interface_ipv4("mavis.scau.edu.cn", index, std::chrono::milliseconds(2500), cancel);
            for (const auto& ip : resolved) {
                sockaddr_storage ss{};
                auto& sin = reinterpret_cast<sockaddr_in&>(ss);
                sin.sin_family = AF_INET;
                sin.sin_port = htons(8443);
                if (InetPtonA(AF_INET, ip.c_str(), &sin.sin_addr) == 1) {
                    addrs.push_back(ss);
                    lengths.push_back(sizeof(sockaddr_in));
                }
            }
            if (addrs.empty()) {
                info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAHOST_NOT_FOUND;
                return failed;
            }
        } else {
            Addresses addresses;
            ADDRINFOEXW hints{};
            hints.ai_family = AF_UNSPEC;
            hints.ai_socktype = SOCK_STREAM;
            hints.ai_protocol = IPPROTO_TCP;
            timeval timeout{2, 0};
            HANDLE event = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (!event) { info.socket_error = GetLastError(); return failed; }
            OVERLAPPED overlapped{};
            overlapped.hEvent = event;
            HANDLE request{};
            auto status = GetAddrInfoExW(L"mavis.scau.edu.cn", L"8443", NS_DNS, nullptr, &hints, &addresses.value,
                                         &timeout, &overlapped, nullptr, &request);
            if (status == WSA_IO_PENDING) {
                while (WaitForSingleObject(event, 50) == WAIT_TIMEOUT) {
                    if (stopped(cancel) || GetTickCount64() >= deadline) {
                        GetAddrInfoExCancel(&request);
                        WaitForSingleObject(event, INFINITE);
                        break;
                    }
                }
                status = GetAddrInfoExOverlappedResult(&overlapped);
            }
            CloseHandle(event);
            if (stopped(cancel)) { info.socket_error = ERROR_CANCELLED; return failed; }
            if (status) { info.socket_error = status; return failed; }
            for (auto* a = addresses.value; a; a = a->ai_next) {
                if (a->ai_addrlen <= sizeof(sockaddr_storage)) {
                    sockaddr_storage ss{};
                    std::memcpy(&ss, a->ai_addr, a->ai_addrlen);
                    addrs.push_back(ss);
                    lengths.push_back(static_cast<int>(a->ai_addrlen));
                }
            }
        }
        if (!addrs.empty()) {
            std::lock_guard lock(g_dns_mutex);
            g_dns_cache[index] = {addrs, lengths, GetTickCount64() + 60000};
        }
    }

    for (std::size_t i = 0; i < addrs.size() && !stopped(cancel); ++i) {
        if (GetTickCount64() >= deadline) break;
        const auto* sa = reinterpret_cast<const sockaddr*>(&addrs[i]);
        Socket candidate(::socket(sa->sa_family, SOCK_STREAM, IPPROTO_TCP));
        if (candidate.value == INVALID_SOCKET) continue;
        if (index && !bind_interface_ipv4_socket(candidate.value, index)) {
            info.socket_error = WSAGetLastError();
            continue;
        }
        u_long nonblocking = 1;
        if (ioctlsocket(candidate.value, FIONBIO, &nonblocking)) continue;
        const auto connected = connect(candidate.value, sa, lengths[i]);
        if (connected == SOCKET_ERROR) {
            const auto error = WSAGetLastError();
            if (error != WSAEWOULDBLOCK && error != WSAEINPROGRESS) { info.socket_error = error; continue; }
            if (!wait_socket(candidate.value, true, deadline, info, cancel)) continue;
            int connect_error{}, length = sizeof(connect_error);
            if (getsockopt(candidate.value, SOL_SOCKET, SO_ERROR, reinterpret_cast<char*>(&connect_error), &length) ||
                connect_error) {
                info.socket_error = connect_error ? connect_error : WSAGetLastError();
                continue;
            }
        }
        info.socket_error = 0;
        return school_tls_exchange(candidate.value, method, path, body, GetTickCount64() + 30000, &info, cancel,
                                   session_cookie, true);
    }
    if (from_cache) {
        std::lock_guard lock(g_dns_mutex);
        g_dns_cache.erase(index);
    }
    if (!info.socket_error) info.socket_error = stopped(cancel) ? ERROR_CANCELLED : WSAETIMEDOUT;
    return failed;
}
} // namespace scau::desktop::detail
