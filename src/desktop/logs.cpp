#include "logs.hpp"
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <windows.h>

namespace scau::desktop {
namespace {
constexpr std::uint64_t epoch_ms = 11644473600000ULL;

std::wstring folded(std::wstring value) {
    if (!value.empty())
        CharLowerBuffW(value.data(), DWORD(value.size()));
    return value;
}

bool contains_ci_ascii(std::string_view hay, std::wstring_view needle_lower) noexcept {
    if (needle_lower.empty()) return true;
    if (needle_lower.size() > hay.size()) return false;
    for (wchar_t ch : needle_lower)
        if (ch > 0x7F) return false;
    const std::size_t last = hay.size() - needle_lower.size();
    for (std::size_t i = 0; i <= last; ++i) {
        std::size_t j = 0;
        for (; j < needle_lower.size(); ++j) {
            unsigned char c = static_cast<unsigned char>(hay[i + j]);
            if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
            if (c != static_cast<unsigned char>(needle_lower[j])) break;
        }
        if (j == needle_lower.size()) return true;
    }
    return false;
}

bool contains_ci_wide(std::wstring_view hay, std::wstring_view needle_lower) {
    if (needle_lower.empty()) return true;
    if (needle_lower.size() > hay.size()) return false;
    // Fast path for ASCII-free CJK titles or exact case match without heap copy.
    if (hay.find(needle_lower) != std::wstring_view::npos) return true;
    // Only allocate+fold if hay has uppercase ASCII or non-trivial case characters.
    bool has_upper = false;
    for (wchar_t ch : hay) {
        if ((ch >= L'A' && ch <= L'Z') || (ch >= 0xC0 && ch < 0x3000)) { has_upper = true; break; }
    }
    if (!has_upper) return false;
    return folded(std::wstring(hay)).find(needle_lower) != std::wstring::npos;
}

std::uint64_t system_ms(const SYSTEMTIME &value) {
    FILETIME file{};
    if (!SystemTimeToFileTime(&value, &file))
        return 0;
    const ULARGE_INTEGER number{{file.dwLowDateTime, file.dwHighDateTime}};
    return number.QuadPart / 10000 >= epoch_ms ? number.QuadPart / 10000 - epoch_ms : 0;
}

SYSTEMTIME utc_system(std::uint64_t milliseconds) {
    ULARGE_INTEGER number{};
    number.QuadPart = (milliseconds + epoch_ms) * 10000;
    FILETIME file{number.LowPart, number.HighPart};
    SYSTEMTIME value{};
    FileTimeToSystemTime(&file, &value);
    return value;
}

int priority(LogLevel level) noexcept {
    return level == LogLevel::Error ? 0 : level == LogLevel::Warning ? 1
                                    : level == LogLevel::Success ? 2 : 3;
}

int parse_digits(std::string_view text, std::size_t at, std::size_t count) noexcept {
    int n = 0;
    for (std::size_t i = at; i < at + count; ++i) {
        const char ch = text[i];
        if (ch < '0' || ch > '9') return -1;
        n = n * 10 + (ch - '0');
    }
    return n;
}
} // namespace

std::uint64_t log_now_ms() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::system_clock::now().time_since_epoch()).count();
}

// Zero-allocation ISO-8601 UTC timestamp parser using integer calendar arithmetic.
std::uint64_t parse_log_time(std::string_view text) {
    if (text.size() < 20 || text.size() > 40 || text.back() != 'Z')
        return 0;
    if (text[4] != '-' || text[7] != '-' || text[10] != 'T' || text[13] != ':' || text[16] != ':')
        return 0;
    const int year = parse_digits(text, 0, 4);
    const int month = parse_digits(text, 5, 2);
    const int day = parse_digits(text, 8, 2);
    const int hour = parse_digits(text, 11, 2);
    const int minute = parse_digits(text, 14, 2);
    const int second = parse_digits(text, 17, 2);
    if (year < 1970 || year > 2199 || month < 1 || month > 12 || day < 1 || day > 31 ||
        hour < 0 || hour > 23 || minute < 0 || minute > 59 || second < 0 || second > 59)
        return 0;
    const std::chrono::year_month_day ymd{
        std::chrono::year{year}, std::chrono::month{unsigned(month)}, std::chrono::day{unsigned(day)}};
    if (!ymd.ok()) return 0;
    unsigned ms = 0;
    if (text[19] == '.') {
        std::size_t digits = 0;
        for (std::size_t i = 20; i + 1 < text.size(); ++i) {
            if (text[i] < '0' || text[i] > '9') return 0;
            if (digits < 3) ms = ms * 10 + unsigned(text[i] - '0');
            ++digits;
        }
        if (!digits) return 0;
        for (; digits < 3; ++digits) ms *= 10;
    } else if (text.size() != 20) {
        return 0;
    }
    const auto days = std::chrono::sys_days{ymd}.time_since_epoch().count();
    if (days < 0) return 0;
    return (static_cast<std::uint64_t>(days) * 86400ULL +
            static_cast<std::uint64_t>(hour) * 3600ULL +
            static_cast<std::uint64_t>(minute) * 60ULL +
            static_cast<std::uint64_t>(second)) * 1000ULL + ms;
}

std::wstring format_log_time(std::uint64_t milliseconds) {
    auto utc = utc_system(milliseconds);
    SYSTEMTIME local{};
    if (!SystemTimeToTzSpecificLocalTime(nullptr, &utc, &local))
        local = utc;
    wchar_t label[32]{};
    swprintf_s(label, L"%04u-%02u-%02u %02u:%02u:%02u", local.wYear, local.wMonth, local.wDay,
               local.wHour, local.wMinute, local.wSecond);
    return label;
}

const wchar_t *log_level_label(LogLevel level) {
    switch (level) {
    case LogLevel::Success: return L"成功";
    case LogLevel::Warning: return L"提醒";
    case LogLevel::Error: return L"失败";
    case LogLevel::Info: return L"其他";
    default: return L"全部状态";
    }
}

LogSelection::LogSelection(LogQuery query, std::size_t limit)
    : query_(std::move(query)), search_(folded(query_.search)),
      limit_(std::clamp(limit, std::size_t(1), std::size_t(2000))) {
    if (!query_.now_ms)
        query_.now_ms = log_now_ms();
    const auto period = query_.range == LogRange::Hour ? 3600000ULL
                        : query_.range == LogRange::Day ? 86400000ULL
                        : query_.range == LogRange::Week ? 604800000ULL : 0ULL;
    since_ = query_.now_ms > period ? query_.now_ms - period : 0;
    if (query_.range == LogRange::All)
        since_ = 0;
    if (query_.range == LogRange::Today) {
        auto utc = utc_system(query_.now_ms);
        SYSTEMTIME local{}, midnight{};
        if (SystemTimeToTzSpecificLocalTime(nullptr, &utc, &local)) {
            local.wHour = local.wMinute = local.wSecond = local.wMilliseconds = 0;
            if (TzSpecificLocalTimeToSystemTime(nullptr, &local, &midnight))
                since_ = system_ms(midnight);
        }
    }
    heap_.reserve(limit_);
}

bool LogSelection::before(const LogRecord &a, const LogRecord &b) const {
    if (query_.order == LogOrder::ErrorsFirst && a.level != b.level)
        return priority(a.level) < priority(b.level);
    if (a.timestamp_ms != b.timestamp_ms)
        return query_.order == LogOrder::Oldest ? a.timestamp_ms < b.timestamp_ms
                                                : a.timestamp_ms > b.timestamp_ms;
    return a.sequence < b.sequence;
}

void LogSelection::consider(LogRecord record) {
    record.sequence = ++total_;
    if (query_.level != LogLevel::All && record.level != query_.level)
        return;
    if (record.timestamp_ms < since_ || (query_.range != LogRange::All && record.timestamp_ms > query_.now_ms))
        return;
    if (!search_.empty() && !contains_ci_wide(record.title, search_) &&
        !contains_ci_ascii(record.event, search_))
        return;
    ++matching_;
    auto compare = [this](const auto &a, const auto &b) { return before(a, b); };
    if (heap_.size() < limit_) {
        heap_.push_back(std::move(record));
        std::push_heap(heap_.begin(), heap_.end(), compare);
    } else if (before(record, heap_.front())) {
        std::pop_heap(heap_.begin(), heap_.end(), compare);
        heap_.back() = std::move(record);
        std::push_heap(heap_.begin(), heap_.end(), compare);
    }
}

LogResult LogSelection::finish() {
    std::sort(heap_.begin(), heap_.end(), [this](const auto &a, const auto &b) { return before(a, b); });
    for (auto &record : heap_)
        record.time_label = format_log_time(record.timestamp_ms);
    return {std::move(heap_), matching_, total_};
}
} // namespace scau::desktop
