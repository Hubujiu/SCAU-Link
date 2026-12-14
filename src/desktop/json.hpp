#pragma once
#include <windows.h>
#include <charconv>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace scau::desktop::json {

inline std::optional<std::wstring> utf8_to_wide_strict(std::string_view input, std::size_t max_bytes = 1024 * 1024) {
    if (input.size() > max_bytes) return {};
    if (input.empty()) return std::wstring{};
    const int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, input.data(), int(input.size()), nullptr, 0);
    if (n <= 0) return {};
    std::wstring out(n, L'\0');
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, input.data(), int(input.size()), out.data(), n) != n)
        return {};
    return out;
}

inline std::optional<std::string> wide_to_utf8_strict(std::wstring_view input, std::size_t max_chars = 1024 * 1024) {
    if (input.size() > max_chars) return {};
    if (input.empty()) return std::string{};
    const int n = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, input.data(), int(input.size()), nullptr, 0, nullptr, nullptr);
    if (n <= 0) return {};
    std::string out(n, '\0');
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, input.data(), int(input.size()), out.data(), n, nullptr, nullptr) != n)
        return {};
    return out;
}

struct Value {
    enum class Kind { Null, Bool, Number, String, Array, Object } kind = Kind::Null;
    bool boolean = false;
    double number = 0.0;
    std::string text; // Exact string value (for String) or raw numeric token (for Number)
    std::vector<Value> array;
    std::map<std::string, Value> object;

    bool is_null() const noexcept { return kind == Kind::Null; }
    bool is_bool() const noexcept { return kind == Kind::Bool; }
    bool is_number() const noexcept { return kind == Kind::Number; }
    bool is_string() const noexcept { return kind == Kind::String; }
    bool is_array() const noexcept { return kind == Kind::Array; }
    bool is_object() const noexcept { return kind == Kind::Object; }

    const Value* get(std::string_view key) const {
        if (kind != Kind::Object) return nullptr;
        const auto it = object.find(std::string(key));
        return it == object.end() ? nullptr : &it->second;
    }

    std::optional<std::string_view> string_field(std::string_view key) const {
        const auto* v = get(key);
        return v && v->is_string() ? std::optional<std::string_view>(v->text) : std::nullopt;
    }

    std::optional<bool> bool_field(std::string_view key) const {
        const auto* v = get(key);
        return v && v->is_bool() ? std::optional<bool>(v->boolean) : std::nullopt;
    }

    std::optional<double> number_field(std::string_view key) const {
        const auto* v = get(key);
        return v && v->is_number() ? std::optional<double>(v->number) : std::nullopt;
    }

    std::optional<std::wstring> wide_field(std::string_view key) const {
        const auto s = string_field(key);
        return s ? utf8_to_wide_strict(*s) : std::nullopt;
    }
};

namespace detail {
class Parser {
    std::string_view in_;
    std::size_t at_ = 0;

    void skip_ws() noexcept {
        while (at_ < in_.size() && (in_[at_] == ' ' || in_[at_] == '\t' || in_[at_] == '\r' || in_[at_] == '\n'))
            ++at_;
    }

    bool hex4(unsigned& out) noexcept {
        if (at_ + 4 > in_.size()) return false;
        out = 0;
        for (int i = 0; i < 4; ++i) {
            const char c = in_[at_++];
            unsigned v = 0;
            if (c >= '0' && c <= '9') v = unsigned(c - '0');
            else if (c >= 'a' && c <= 'f') v = unsigned(c - 'a' + 10);
            else if (c >= 'A' && c <= 'F') v = unsigned(c - 'A' + 10);
            else return false;
            out = (out << 4) | v;
        }
        return true;
    }

    static void append_utf8(std::string& out, unsigned cp) {
        if (cp < 0x80) {
            out += char(cp);
        } else if (cp < 0x800) {
            out += char(0xC0 | (cp >> 6));
            out += char(0x80 | (cp & 0x3F));
        } else if (cp < 0x10000) {
            out += char(0xE0 | (cp >> 12));
            out += char(0x80 | ((cp >> 6) & 0x3F));
            out += char(0x80 | (cp & 0x3F));
        } else {
            out += char(0xF0 | (cp >> 18));
            out += char(0x80 | ((cp >> 12) & 0x3F));
            out += char(0x80 | ((cp >> 6) & 0x3F));
            out += char(0x80 | (cp & 0x3F));
        }
    }

    bool parse_string(std::string& out) {
        if (at_ >= in_.size() || in_[at_] != '"') return false;
        ++at_;
        out.clear();
        while (at_ < in_.size()) {
            const unsigned char c = static_cast<unsigned char>(in_[at_++]);
            if (c == '"') return true;
            if (c < 0x20) return false;
            if (c != '\\') {
                out += char(c);
                continue;
            }
            if (at_ >= in_.size()) return false;
            const char esc = in_[at_++];
            switch (esc) {
            case '"': out += '"'; break;
            case '\\': out += '\\'; break;
            case '/': out += '/'; break;
            case 'b': out += '\b'; break;
            case 'f': out += '\f'; break;
            case 'n': out += '\n'; break;
            case 'r': out += '\r'; break;
            case 't': out += '\t'; break;
            case 'u': {
                unsigned code = 0;
                if (!hex4(code)) return false;
                if (code >= 0xD800 && code <= 0xDBFF) {
                    if (at_ + 2 > in_.size() || in_[at_] != '\\' || in_[at_ + 1] != 'u') return false;
                    at_ += 2;
                    unsigned low = 0;
                    if (!hex4(low) || low < 0xDC00 || low > 0xDFFF) return false;
                    code = 0x10000u + (((code - 0xD800u) << 10) | (low - 0xDC00u));
                } else if (code >= 0xDC00 && code <= 0xDFFF) {
                    return false;
                }
                append_utf8(out, code);
                break;
            }
            default: return false;
            }
        }
        return false;
    }

    bool parse_number(Value& out) {
        const std::size_t start = at_;
        if (at_ < in_.size() && in_[at_] == '-') ++at_;
        if (at_ >= in_.size()) return false;
        if (in_[at_] == '0') {
            ++at_;
        } else if (in_[at_] >= '1' && in_[at_] <= '9') {
            while (at_ < in_.size() && in_[at_] >= '0' && in_[at_] <= '9') ++at_;
        } else {
            return false;
        }
        if (at_ < in_.size() && in_[at_] == '.') {
            ++at_;
            if (at_ >= in_.size() || in_[at_] < '0' || in_[at_] > '9') return false;
            while (at_ < in_.size() && in_[at_] >= '0' && in_[at_] <= '9') ++at_;
        }
        if (at_ < in_.size() && (in_[at_] == 'e' || in_[at_] == 'E')) {
            ++at_;
            if (at_ < in_.size() && (in_[at_] == '+' || in_[at_] == '-')) ++at_;
            if (at_ >= in_.size() || in_[at_] < '0' || in_[at_] > '9') return false;
            while (at_ < in_.size() && in_[at_] >= '0' && in_[at_] <= '9') ++at_;
        }
        const std::string_view token = in_.substr(start, at_ - start);
        double parsed = 0.0;
        const auto [ptr, ec] = std::from_chars(token.data(), token.data() + token.size(), parsed);
        if (ec != std::errc{} || ptr != token.data() + token.size() || !std::isfinite(parsed)) return false;
        out.kind = Value::Kind::Number;
        out.number = parsed;
        out.text.assign(token);
        return true;
    }

    bool parse_value(Value& out, unsigned depth) {
        if (depth > 32) return false;
        skip_ws();
        if (at_ >= in_.size()) return false;
        const char ch = in_[at_];
        if (ch == '"') {
            out.kind = Value::Kind::String;
            return parse_string(out.text);
        }
        if (ch == '{') {
            ++at_;
            out.kind = Value::Kind::Object;
            skip_ws();
            if (at_ < in_.size() && in_[at_] == '}') { ++at_; return true; }
            for (;;) {
                skip_ws();
                std::string key;
                if (!parse_string(key)) return false;
                skip_ws();
                if (at_ >= in_.size() || in_[at_] != ':') return false;
                ++at_;
                Value child;
                if (!parse_value(child, depth + 1)) return false;
                out.object[std::move(key)] = std::move(child);
                if (out.object.size() > 4096) return false;
                skip_ws();
                if (at_ >= in_.size()) return false;
                if (in_[at_] == '}') { ++at_; return true; }
                if (in_[at_] != ',') return false;
                ++at_;
            }
        }
        if (ch == '[') {
            ++at_;
            out.kind = Value::Kind::Array;
            skip_ws();
            if (at_ < in_.size() && in_[at_] == ']') { ++at_; return true; }
            for (;;) {
                Value child;
                if (!parse_value(child, depth + 1)) return false;
                out.array.push_back(std::move(child));
                if (out.array.size() > 4096) return false;
                skip_ws();
                if (at_ >= in_.size()) return false;
                if (in_[at_] == ']') { ++at_; return true; }
                if (in_[at_] != ',') return false;
                ++at_;
            }
        }
        if (in_.substr(at_).starts_with("true")) { at_ += 4; out.kind = Value::Kind::Bool; out.boolean = true; return true; }
        if (in_.substr(at_).starts_with("false")) { at_ += 5; out.kind = Value::Kind::Bool; out.boolean = false; return true; }
        if (in_.substr(at_).starts_with("null")) { at_ += 4; out.kind = Value::Kind::Null; return true; }
        return parse_number(out);
    }

  public:
    explicit Parser(std::string_view input) : in_(input) {}

    std::optional<Value> parse() {
        if (in_.empty() || in_.size() > 1024 * 1024) return {};
        // Verify valid UTF-8 up front.
        if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, in_.data(), int(in_.size()), nullptr, 0) <= 0)
            return {};
        Value root;
        if (!parse_value(root, 0)) return {};
        skip_ws();
        if (at_ != in_.size()) return {};
        return root;
    }
};
} // namespace detail

inline std::optional<Value> parse(std::string_view utf8) {
    return detail::Parser(utf8).parse();
}

inline std::optional<Value> parse(std::wstring_view wide) {
    auto utf8 = wide_to_utf8_strict(wide);
    if (!utf8) return {};
    return parse(*utf8);
}

} // namespace scau::desktop::json
