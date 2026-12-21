#include "desktop/backend.hpp"
#include "release_config.hpp"
#include "startup.hpp"
#include "updates.hpp"
#include <shellapi.h>
#include <algorithm>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace scau::desktop;

namespace {
enum class Notification : std::uint32_t {
    Initialized,
    State,
    Mode,
    Settings,
    Package,
    Logs,
    Accounts,
    Notice,
    Portal,
    Campus,
    Update,
    Adapter,
    PortalTest
};

enum class Command : std::uint32_t {
    Initialize,
    Connect,
    Disconnect,
    SetMode,
    RequestPackage,
    LoadLogs,
    Save,
    Pin,
    Remove,
    Test,
    Prepare,
    Apply,
    Approve,
    Preferences,
    Update,
    MoveTo,
    SavePortal,
    Tick
};

// Mirrors NativeEvent in src/backend.rs. Strings and slices are borrowed
// only for the synchronous callback, which copies display data into Rust.
struct NativeLog {
    const wchar_t *title, *time, *label;
    unsigned level;
};

struct NativeEvent {
    std::uint32_t kind, status, mode;
    bool success;
    const wchar_t *username, *adapter, *message;
    const char *account_id;
    const wchar_t *balance, *expiry, *devices;
    const wchar_t *const *rows;
    std::size_t row_count;
    const char *const *ids;
    const wchar_t *const *portal_names;
    unsigned flags;
    const wchar_t *fee_label, *fee, *charge_label, *charge;
    const NativeLog *logs;
    std::size_t log_count, matching_count;
};

using Listener = void (*)(void *, const NativeEvent *);

struct Launch {
    BackendOptions options;
    bool force_silent = false;
    bool demo_update_available = false;
    bool demo_update_ready = false;
    bool demo_update_live = false;
} launch;

void forward_event(void *context, Listener listener, const Event &event) {
    NativeEvent output{};
    output.status = static_cast<std::uint32_t>(event.status);
    output.success = event.success;
    output.username = event.username.c_str();
    output.adapter = event.adapter.c_str();
    output.message = event.message.c_str();
    output.account_id = event.account_id.c_str();

    std::wstring balance, expiry, devices, fee_label, fee, charge_date, message;
    std::vector<NativeLog> log_rows;
    std::vector<const wchar_t *> rows, portal_names;
    std::vector<const char *> ids;

    output.flags = unsigned(event.settings.auto_start) | (unsigned(event.settings.silent) << 1) |
                   (unsigned(event.settings.mini) << 2) | (unsigned(event.settings.daily_reconnect) << 3) |
                   (event.settings.reconnect_minute << 16);
    unsigned shift = 4;
    for (auto mode : event.settings.startup_modes) {
        if (shift > 12) break;
        output.flags |= (unsigned(mode) + 1) << shift;
        shift += 4;
    }

    switch (event.kind) {
    case EventKind::AccountsChanged:
    case EventKind::Initialized:
        output.kind = unsigned(event.kind == EventKind::Initialized ? Notification::Initialized : Notification::Accounts);
        output.mode = static_cast<std::uint32_t>(event.settings.mode);
        rows.reserve(event.accounts.entries.size());
        ids.reserve(event.accounts.entries.size());
        portal_names.reserve(event.accounts.entries.size());
        for (const auto &account : event.accounts.entries) {
            rows.push_back(account.username.c_str());
            ids.push_back(account.id.c_str());
            portal_names.push_back(account.portal_username.c_str());
        }
        output.ids = ids.data();
        output.portal_names = portal_names.data();
        break;
    case EventKind::State:
        output.kind = static_cast<std::uint32_t>(Notification::State);
        break;
    case EventKind::ModeSelected:
        output.kind = static_cast<std::uint32_t>(Notification::Mode);
        output.mode = static_cast<std::uint32_t>(event.connection_mode);
        break;
    case EventKind::SettingsSaved:
        output.kind = static_cast<std::uint32_t>(Notification::Settings);
        output.mode = static_cast<std::uint32_t>(event.settings.mode);
        break;
    case EventKind::Package: {
        output.kind = static_cast<std::uint32_t>(Notification::Package);
        SYSTEMTIME local{};
        GetLocalTime(&local);
        const std::chrono::year_month_day today{std::chrono::year{local.wYear}, std::chrono::month{local.wMonth},
                                                std::chrono::day{local.wDay}};
        const auto status = package_status_text(event.package);
        balance = event.package.state == PackageState::Loading && !event.package.balance
                      ? L"加载中"
                      : money_text(event.package.balance);
        expiry = !event.package.balance && !status.empty() ? status : package_expiry_text(event.package, today);
        devices = device_count_text(event.package.online_devices);
        auto estimated = event.package.next_charge ? std::optional<BillingDate>{} : estimate_next_charge(event.package, today);
        auto charge = event.package.next_charge ? event.package.next_charge : estimated;
        fee_label = package_fee_label(event.package);
        fee = money_text(package_fee(event.package));
        charge_date = charge ? billing_date_text(charge) : L"未知";
        output.fee_label = fee_label.c_str();
        output.fee = fee.c_str();
        output.charge_label = estimated ? L"预计下次扣费" : L"下次扣费";
        output.charge = charge_date.c_str();
        output.balance = balance.c_str();
        output.expiry = expiry.c_str();
        output.devices = devices.c_str();
        break;
    }
    case EventKind::Logs:
        output.kind = static_cast<std::uint32_t>(Notification::Logs);
        log_rows.reserve(event.logs.entries.size());
        for (const auto &log : event.logs.entries)
            log_rows.push_back({log.title.c_str(), log.time_label.c_str(), log_level_label(log.level), unsigned(log.level)});
        output.logs = log_rows.data();
        output.log_count = log_rows.size();
        output.matching_count = event.logs.matching_count;
        break;
    case EventKind::PortalDetected:
        output.kind = unsigned(Notification::Portal);
        message = event.message + L" " + std::wstring(event.portal_origin.begin(), event.portal_origin.end());
        output.message = message.c_str();
        break;
    case EventKind::Campus:
        output.kind = unsigned(Notification::Campus);
        // A confirmed state can be displayed even without a fresh one-use ticket.
        output.flags = 0;
        output.success = false;
        if (event.campus.error == CampusError::None &&
            (event.campus_outcome == CampusOutcome::None || event.campus_outcome == CampusOutcome::Success)) {
            output.flags = event.campus.state == CampusState::Normal ? 1 :
                           event.campus.state == CampusState::Paused ? 2 : 0;
            output.success = !event.campus_ticket.empty() &&
                (output.flags == 1 ? event.campus.can_pause : event.campus.can_resume);
        }
        message = event.campus.error == CampusError::None ? campus_state_text(event.campus.state)
                                                          : campus_error_text(event.campus.error);
        if (event.campus_outcome == CampusOutcome::Unknown) message = L"结果未知，请重新查询";
        if (event.campus_outcome == CampusOutcome::Rejected) message = L"操作被拒绝 · " + message;
        output.message = message.c_str();
        break;
    case EventKind::ConnectionReady:
        output.kind = unsigned(Notification::Adapter);
        break;
    case EventKind::PortalTest:
        output.kind = unsigned(Notification::PortalTest);
        break;
    }

    output.rows = rows.data();
    output.row_count = rows.size();
    listener(context, &output);
}

// Thin thread-safe bridge between C++ Backend/Updater and the NSH Rust UI.
// Window chrome, tray, single-instance activation and event loop are all owned by NSH.
struct Host {
    std::mutex mutex;
    void *context{};
    Listener listener{};
    std::unique_ptr<Backend> backend;
    std::unique_ptr<updates::Manager> updater;
    updates::Snapshot demo;
    Settings settings;
    DailyReconnect reconnect;
    AccountCatalog accounts;
    std::string portal, campus, campus_id, billing_id;
    unsigned serial{}, campus_request{}, test_request{}, tick_count{};
    std::wstring update_text;
    Status status = Status::Loading;

    void emit(const std::wstring &msg, Notification kind = Notification::Notice, unsigned flags = 0) {
        NativeEvent e{};
        e.kind = unsigned(kind);
        e.flags = flags;
        e.message = msg.c_str();
        if (listener) listener(context, &e);
    }

    void check_reconnect_locked() {
        if (status == Status::Loading) return;
        SYSTEMTIME now{};
        GetLocalTime(&now);
        if (reconnect.due(settings, now) && accounts.first_account() &&
            (status == Status::Online || status == Status::Offline || status == Status::Error))
            backend->scheduled_reconnect();
    }

    void sync_update_locked(bool click) {
        using updates::Phase;
        auto snap = updater ? updater->snapshot() : demo;
        if (click) {
            if (!updater) {
                demo.phase = snap.phase == Phase::Available ? Phase::Ready
                             : launch.demo_update_available ? Phase::Available
                                                            : Phase::Current;
                demo.version = L"演示";
                snap = demo;
            } else if (snap.phase == Phase::Available) {
                updater->download_now();
            } else if (snap.phase == Phase::Ready && !launch.options.demo) {
                if (updates::can_install(snap.impact, backend->running() || status == Status::Online,
                                         status != Status::Online && status != Status::Offline &&
                                             status != Status::Error,
                                         false, true))
                    updater->install_now();
                else {
                    emit(L"请先断开连接再安装");
                    return;
                }
            } else {
                updater->check_now();
            }
        }
        static constexpr const wchar_t *names[] = {
            L"检查更新", L"检查中",   L"已是最新版本", L"下载更新",       L"下载中",
            L"安装更新", L"正在安装", L"安装中",       L"更新失败，重试", L"已更新，下次启动生效"};
        auto msg = std::wstring(updates::current_version) + L"   ·   " + names[unsigned(snap.phase)] + L" " +
                   snap.version;
        if (snap.phase == Phase::Ready || snap.phase == Phase::Available)
            msg += snap.impact == updates::Impact::PreserveConnection ? L" · 无需断网" : L" · 更新时可能断网";
        if (snap.phase == Phase::Downloading) msg += std::to_wstring(snap.progress) + L"%";
        if (snap.phase == Phase::Failed) msg += L" (" + std::to_wstring(snap.error) + L")";
        if (msg != update_text || snap.phase == Phase::InstallQueued) {
            update_text = msg;
            emit(msg, Notification::Update, unsigned(snap.phase));
        }
    }

    void receive(Event e) {
        std::lock_guard lock(mutex);
        if (e.kind == EventKind::Initialized || e.kind == EventKind::AccountsChanged) accounts = e.accounts;
        if (e.kind == EventKind::Initialized || (e.kind == EventKind::SettingsSaved && e.success)) {
            const bool compact = e.settings.mini || (e.kind == EventKind::Initialized && launch.options.mini);
            settings = e.settings;
            settings.mini = e.settings.mini = compact;
        }
        if (e.kind == EventKind::Initialized || e.kind == EventKind::State) {
            status = e.status;
            portal.clear();
            if (!e.account_id.empty()) billing_id = e.account_id;
            if (e.network_only) {
                auto account = accounts.find(billing_id);
                e.username = L"账号未确认";
                if (account) {
                    e.account_id = billing_id;
                    e.username += L" · 账务账号 " + account->username;
                }
            }
        }
        if (e.kind == EventKind::Package) {
            auto account = accounts.find(e.account_id);
            if (!account || account->portal_secret_id != e.package_secret) return;
        }
        if (e.kind == EventKind::PortalDetected) {
            if (!e.success && portal != e.portal_ticket) return;
            portal = e.portal_ticket;
        }
        if (e.kind == EventKind::PortalTest && e.portal_test_request != test_request) return;
        if (e.kind == EventKind::Campus) {
            if (e.campus_request != campus_request) return;
            campus = e.campus_ticket;
            campus_id = e.account_id;
        }
        if (listener) forward_event(context, listener, e);
        if (e.kind == EventKind::Initialized) {
            update_text.clear();
            sync_update_locked(false);
            check_reconnect_locked();
            if ((!launch.options.demo && e.credentials) || launch.options.demo_failure ||
                launch.options.demo_failover || launch.options.demo_network_only)
                backend->connect(launch.options.startup);
        }
    }

    void tick(bool window_visible) {
        std::lock_guard lock(mutex);
        check_reconnect_locked();
        if (updater && !launch.options.demo && status != Status::Loading) {
            const bool idle = updates::system_idle();
            updater->tick(idle);
            const auto snap = updater->snapshot();
            const bool busy = status != Status::Online && status != Status::Offline && status != Status::Error;
            if (snap.phase == updates::Phase::Ready &&
                updates::can_install(snap.impact, backend->running() || status == Status::Online, busy, window_visible,
                                     idle))
                updater->install_now();
        }
        // Periodic billing refresh every ~60s only when online and visible.
        if (++tick_count % 2 == 0 && status == Status::Online && window_visible && !billing_id.empty())
            backend->request_packages(billing_id);
    }

    ~Host() {
        {
            std::lock_guard lock(mutex);
            listener = nullptr;
        }
        updater.reset();
        backend.reset();
    }
};

// Fast startup INI flag read without triggering Task Scheduler COM RPC.
std::pair<bool, bool> read_launch_flags() noexcept {
    bool silent = launch.force_silent;
    bool mini = launch.options.mini;
    if (launch.options.demo) return {silent, mini};
    try {
        const auto file = (data_directory() / L"settings.ini").wstring();
        if (!silent) silent = GetPrivateProfileIntW(L"Desktop", L"SilentStartup", 0, file.c_str()) != 0;
        if (!mini) mini = GetPrivateProfileIntW(L"Desktop", L"MiniMode", 0, file.c_str()) != 0;
    } catch (...) {}
    return {silent, mini};
}
} // namespace

extern "C" Host *scau_nsh_backend(void *context, Listener listener) noexcept {
    try {
        auto h = std::make_unique<Host>();
        h->context = context;
        h->listener = listener;
        h->backend = std::make_unique<Backend>([host = h.get()](Event e) { host->receive(std::move(e)); }, launch.options);
        if (!launch.options.demo || launch.demo_update_live) {
            updates::Options o;
            o.directory = data_directory() / (launch.demo_update_live ? L"update-demo" : L"updates");
            o.installation = executable_path().parent_path();
            o.current = updates::current_version;
            o.allow_preview = updates::preview_channel;
            o.public_key = updates::signing_public_key;
            o.restart_silent = launch.force_silent;
            o.changed = [host = h.get()] {
                std::lock_guard lock(host->mutex);
                host->sync_update_locked(false);
            };
            h->updater = std::make_unique<updates::Manager>(std::move(o));
        } else if (launch.demo_update_ready) {
            h->demo.phase = updates::Phase::Ready;
        }
        return h.release();
    } catch (...) {
        return nullptr;
    }
}

extern "C" void scau_nsh_backend_free(Host *h) noexcept {
    delete h;
}

extern "C" void scau_nsh_binding(Host *h, const char *id, bool portal, void *context,
                                 void (*reply)(void *, const wchar_t *)) noexcept {
    struct Request {
        void *context;
        void (*reply)(void *, const wchar_t *);
        ~Request() {
            if (context) reply(context, nullptr);
        }
    };
    try {
        auto request = std::make_shared<Request>();
        request->context = std::exchange(context, nullptr);
        request->reply = reply;
        h->backend->read_binding(id, portal, [request](const Credential *saved) {
            request->reply(std::exchange(request->context, nullptr), saved ? saved->password.c_str() : nullptr);
        });
    } catch (...) {
        if (context) reply(context, nullptr);
    }
}

extern "C" bool scau_nsh_command(Host *h, Command cmd, unsigned flags, const char *key, const wchar_t *a,
                                 const wchar_t *b) noexcept {
    try {
        auto credential = [](const wchar_t *name, const wchar_t *password) {
            auto value = std::make_shared<Credential>();
            value->username = name;
            value->password = password;
            return value;
        };
        if (cmd == Command::Tick) {
            h->tick((flags & 1) != 0);
            return true;
        }
        std::lock_guard lock(h->mutex);
        auto &backend = *h->backend;
        const std::string id(key);
        switch (cmd) {
        case Command::Initialize:
            backend.initialize();
            return true;
        case Command::Connect:
            backend.connect();
            return true;
        case Command::Disconnect:
            backend.disconnect();
            return true;
        case Command::SetMode: {
            auto prefs = h->settings;
            prefs.mode = ConnectionMode(flags);
            backend.save_preferences(prefs);
            return true;
        }
        case Command::Preferences: {
            auto prefs = h->settings;
            prefs.auto_start = (flags & 1) != 0;
            prefs.silent = (flags & 2) != 0;
            prefs.mini = (flags & 4) != 0;
            prefs.daily_reconnect = (flags & 8) != 0;
            prefs.reconnect_minute = flags >> 16;
            if (prefs.reconnect_minute >= 1440) return false;
            prefs.startup_modes.clear();
            for (unsigned v = (flags >> 4) & 0xfff; v; v >>= 4) {
                if ((v & 15) < 1 || (v & 15) > 3) return false;
                prefs.startup_modes.push_back(ConnectionMode((v & 15) - 1));
            }
            backend.save_preferences(prefs);
            return true;
        }
        case Command::RequestPackage:
            backend.request_packages(id);
            return true;
        case Command::LoadLogs: {
            LogQuery q;
            q.search = a;
            q.level = LogLevel(flags & 15);
            q.range = LogRange((flags >> 4) & 15);
            q.order = LogOrder(flags >> 8);
            backend.load_logs(q);
            return true;
        }
        case Command::Save:
            backend.save_account(id, credential(a, b), (flags & 1) != 0);
            return true;
        case Command::SavePortal: {
            const auto *entry = h->accounts.find(id);
            if ((!entry && !id.empty()) || (!(flags & 2) && (!*a || !*b))) return false;
            backend.save_account(id, credential(entry ? entry->username.c_str() : L"", L""), false,
                                 (flags & 2) ? credential(L"", L"") : credential(a, b));
            return true;
        }
        case Command::Pin:
            backend.pin_account(id);
            return true;
        case Command::Remove:
            backend.remove_account(id);
            return true;
        case Command::Test:
            backend.test_portal(id, credential(a, b), h->test_request = ++h->serial);
            return true;
        case Command::Prepare:
            h->campus.clear();
            backend.prepare_campus(id, h->campus_request = ++h->serial);
            return true;
        case Command::Apply:
            if (h->campus.empty() || h->campus_id != id) return false;
            backend.change_campus(id, std::exchange(h->campus, {}),
                                  flags == 1 ? CampusAction::Pause : CampusAction::Resume,
                                  h->campus_request = ++h->serial);
            return true;
        case Command::Approve:
            if (h->portal.empty()) return false;
            backend.approve_portal(h->portal);
            return true;
        case Command::Update:
            h->sync_update_locked(true);
            return true;
        case Command::MoveTo: {
            std::vector<std::string> order;
            order.reserve(h->accounts.entries.size());
            for (const auto &account : h->accounts.entries) order.push_back(account.id);
            const auto it = std::find(order.begin(), order.end(), id);
            if (it == order.end() || flags >= order.size()) return false;
            order.erase(it);
            order.insert(order.begin() + flags, id);
            backend.reorder_accounts(std::move(order));
            return true;
        }
        case Command::Tick:
            return true;
        }
        return false;
    } catch (...) {
        return false;
    }
}

extern "C" bool scau_nsh_raise_window() noexcept {
    struct Target {
        DWORD pid;
        HWND hwnd{};
    } target{GetCurrentProcessId()};
    EnumWindows(
        [](HWND hwnd, LPARAM param) noexcept -> BOOL {
            auto &state = *reinterpret_cast<Target *>(param);
            DWORD pid = 0;
            GetWindowThreadProcessId(hwnd, &pid);
            if (pid != state.pid || !IsWindowVisible(hwnd)) return TRUE;
            wchar_t cls[32]{};
            if (GetClassNameW(hwnd, cls, 32) <= 0 || std::wstring_view(cls) != L"NshWindow") return TRUE;
            wchar_t title[64]{};
            if (GetWindowTextW(hwnd, title, 64) <= 0 || std::wstring_view(title) != L"SCAU Link") return TRUE;
            state.hwnd = hwnd;
            return FALSE;
        },
        reinterpret_cast<LPARAM>(&target));
    const HWND hwnd = target.hwnd;
    if (!hwnd) return false;
    if (IsIconic(hwnd)) ShowWindowAsync(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
    if (GetForegroundWindow() != hwnd) {
        const HWND foreground = GetForegroundWindow();
        const DWORD fg_tid = foreground ? GetWindowThreadProcessId(foreground, nullptr) : 0;
        const DWORD ui_tid = GetWindowThreadProcessId(hwnd, nullptr);
        const bool attached = fg_tid && ui_tid && fg_tid != ui_tid && AttachThreadInput(fg_tid, ui_tid, TRUE) != 0;
        constexpr UINT flags = SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        SetForegroundWindow(hwnd);
        if (attached) AttachThreadInput(fg_tid, ui_tid, FALSE);
    }
    return true;
}

extern "C" int scau_nsh_run(bool demo, bool silent, bool mini);

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    int argc = 0;
    LPWSTR *argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (argv && argc == 2 &&
        (std::wstring_view(argv[1]) == L"--repair-startup" ||
         std::wstring_view(argv[1]) == L"--remove-owned-startup")) {
        int result = 0;
        try {
            if (std::wstring_view(argv[1]) == L"--remove-owned-startup")
                remove_owned_startup_task(executable_path());
            else if (auto_start_enabled())
                set_auto_start(true, executable_path());
        } catch (const std::exception &) {
            result = 1;
        }
        LocalFree(argv);
        return result;
    }

    auto &app = launch;
    for (int i = 1; argv && i < argc; ++i) {
        const std::wstring_view argument = argv[i];
        if (argument == L"--demo") app.options.demo = true;
        else if (argument == L"--demo-first-run") { app.options.demo = app.options.demo_first_run = true; }
        else if (argument == L"--demo-web") { app.options.demo = app.options.demo_wireless = true; }
        else if (argument == L"--demo-network-only") {
            app.options.demo = app.options.demo_network_only = app.options.demo_wireless = true;
            app.options.demo_online = false;
        } else if (argument == L"--demo-web-portal") {
            app.options.demo = app.options.demo_wireless = app.options.demo_portal = true;
        } else if (argument == L"--demo-1x") { app.options.demo = app.options.demo_wireless_8021x = true; }
        else if (argument == L"--demo-package") {
            app.options.demo = app.options.demo_online = app.options.demo_packages = true;
        } else if (argument == L"--demo-online") { app.options.demo = app.options.demo_online = true; }
        else if (argument == L"--demo-failure") { app.options.demo = app.options.demo_failure = true; }
        else if (argument == L"--demo-failure-limit") {
            app.options.demo = app.options.demo_failure = true;
            app.options.demo_failure_reason = "已达到同时在线用户数量上限";
        } else if (argument == L"--demo-failover") { app.options.demo = app.options.demo_failover = true; }
        else if (argument == L"--demo-update") { app.options.demo = app.demo_update_available = true; }
        else if (argument == L"--demo-update-ready") { app.options.demo = app.demo_update_ready = true; }
        else if (argument == L"--demo-update-live") { app.options.demo = app.demo_update_live = true; }
        else if (argument == L"--mini") app.options.mini = true;
        else if (argument == L"--silent") app.force_silent = true;
        else if (argument == L"--startup") app.options.startup = true;
        else {
            LocalFree(argv);
            return 2;
        }
    }
    if (argv) LocalFree(argv);

    // Keep the installer-visible mutex held for the primary instance's lifetime.
    // A second silent launch exits immediately; a second interactive launch lets
    // NSH single_instance forward reopen to the running instance.
    HANDLE installer_mutex = nullptr;
    if (!app.options.demo) {
        installer_mutex = CreateMutexW(nullptr, FALSE, L"Local\\SCAULink.Desktop.v1");
        if (app.force_silent && (!installer_mutex || GetLastError() == ERROR_ALREADY_EXISTS)) {
            if (installer_mutex) CloseHandle(installer_mutex);
            return 0;
        }
    }

    const auto [silent, mini] = read_launch_flags();
    const int result = scau_nsh_run(app.options.demo, silent, mini);
    if (installer_mutex) CloseHandle(installer_mutex);
    return result;
}
