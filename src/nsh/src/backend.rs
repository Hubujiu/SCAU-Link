use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{self, NonNull};

use nsh_platform_windows::windows::core::PCWSTR;
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Offline,
    Connecting,
    Online,
    Recovering,
    Waiting,
    Stopping,
    Error,
}

impl Status {
    fn from_native(value: u32) -> Self {
        match value {
            0 => Self::Loading,
            1 => Self::Offline,
            2 => Self::Connecting,
            3 => Self::Online,
            4 => Self::Recovering,
            5 => Self::Waiting,
            6 => Self::Stopping,
            _ => Self::Error,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Loading => "正在加载",
            Self::Offline => "未连接",
            Self::Connecting => "正在登录",
            Self::Online => "已连接",
            Self::Recovering => "正在重连",
            Self::Waiting => "等待网络",
            Self::Stopping => "正在断开",
            Self::Error => "连接失败",
        }
    }

    pub fn session_active(self) -> bool {
        matches!(
            self,
            Self::Online | Self::Connecting | Self::Recovering | Self::Waiting
        )
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Wired,
    Web,
    Wireless8021x,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Wired, Self::Web, Self::Wireless8021x];

    fn from_native(value: u32) -> Self {
        match value {
            1 => Self::Web,
            2 => Self::Wireless8021x,
            _ => Self::Wired,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wired => "有线 802.1X",
            Self::Web => "无线 Web",
            Self::Wireless8021x => "无线 802.1X",
        }
    }
}

#[derive(Default, Clone, PartialEq)]
pub struct Connection {
    pub status: Status,
    pub username: String,
    pub adapter: String,
    pub message: String,
    pub account_id: String,
}

#[derive(Clone, PartialEq)]
pub struct Billing {
    pub fee_label: String,
    pub fee: String,
    pub charge_label: String,
    pub charge: String,
    pub balance: String,
    pub expiry: String,
    pub devices: String,
}

impl Default for Billing {
    fn default() -> Self {
        Self {
            fee_label: "周期费用".into(),
            fee: "未知".into(),
            charge_label: "下次扣费".into(),
            charge: "未知".into(),
            balance: "未知".into(),
            expiry: "到期时间 未知".into(),
            devices: "未知".into(),
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub portal_name: String,
}

#[derive(Clone, PartialEq)]
pub struct LogRow {
    pub title: String,
    pub time: String,
    pub label: String,
    pub level: u32,
}

#[repr(C)]
struct NativeLog {
    title: *const u16,
    time: *const u16,
    label: *const u16,
    level: u32,
}

pub enum Event {
    Accounts(Vec<Account>, String, bool, String),
    Notice(String),
    PortalTest(bool),
    Portal(String),
    Campus(String, String, u32, bool),
    Update(String, u32),
    Adapter(String),
    Preferences(u32),
    Initialized {
        mode: Mode,
        connection: Connection,
        accounts: Vec<Account>,
    },
    State(Connection),
    Mode(Mode),
    Settings(Result<Mode, String>),
    Package {
        account_id: String,
        billing: Billing,
    },
    Logs(Result<(Vec<LogRow>, usize), String>),
}

#[repr(C)]
struct NativeEvent {
    kind: u32,
    status: u32,
    mode: u32,
    success: bool,
    username: *const u16,
    adapter: *const u16,
    message: *const u16,
    account_id: *const c_char,
    balance: *const u16,
    expiry: *const u16,
    devices: *const u16,
    rows: *const *const u16,
    row_count: usize,
    ids: *const *const c_char,
    portal_names: *const *const u16,
    flags: u32,
    fee_label: *const u16,
    fee: *const u16,
    charge_label: *const u16,
    charge: *const u16,
    logs: *const NativeLog,
    log_count: usize,
    matching_count: usize,
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Command {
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
    Tick,
}

unsafe extern "C" {
    fn scau_nsh_backend(
        context: *mut c_void,
        listener: unsafe extern "C" fn(*mut c_void, *const NativeEvent),
    ) -> *mut c_void;
    fn scau_nsh_binding(
        host: *mut c_void,
        id: *const c_char,
        portal: bool,
        context: *mut c_void,
        reply: unsafe extern "C" fn(*mut c_void, *const u16),
    );
    fn scau_nsh_backend_free(backend: *mut c_void);
    fn scau_nsh_command(
        backend: *mut c_void,
        command: Command,
        flags: u32,
        account_id: *const c_char,
        a: *const u16,
        b: *const u16,
    ) -> bool;
    fn scau_nsh_raise_window() -> bool;
}

pub fn raise_main_window() -> bool {
    unsafe { scau_nsh_raise_window() }
}

unsafe extern "C" fn receive(context: *mut c_void, event: *const NativeEvent) {
    let sender = unsafe { &*context.cast::<mpsc::UnboundedSender<Event>>() };
    let event = unsafe { &*event };
    let text = |address| {
        if address == ptr::null() {
            return String::new();
        }
        let wide = PCWSTR(address);
        String::from_utf16_lossy(unsafe { wide.as_wide() })
    };
    let id = || {
        if event.account_id.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(event.account_id) }
            .to_string_lossy()
            .into_owned()
    };
    let accounts = || {
        if event.row_count == 0 {
            return Vec::new();
        }
        let rows = unsafe { std::slice::from_raw_parts(event.rows, event.row_count) };
        rows.iter()
            .enumerate()
            .map(|(i, &row)| Account {
                id: unsafe { CStr::from_ptr(*event.ids.add(i)) }
                    .to_string_lossy()
                    .into_owned(),
                name: text(row),
                portal_name: text(unsafe { *event.portal_names.add(i) }),
            })
            .collect()
    };
    if event.kind == 0 || (event.kind == 3 && event.success) {
        let _ = sender.send(Event::Preferences(event.flags));
    }
    let connection = || Connection {
        status: Status::from_native(event.status),
        username: text(event.username),
        adapter: text(event.adapter),
        message: text(event.message),
        account_id: id(),
    };
    let mode = Mode::from_native(event.mode);
    let copied = match event.kind {
        0 => Event::Initialized {
            mode,
            connection: connection(),
            accounts: accounts(),
        },
        1 => Event::State(connection()),
        2 => Event::Mode(mode),
        3 => Event::Settings(if event.success {
            Ok(mode)
        } else {
            Err(text(event.message))
        }),
        4 => Event::Package {
            account_id: id(),
            billing: Billing {
                fee_label: text(event.fee_label),
                fee: text(event.fee),
                charge_label: text(event.charge_label),
                charge: text(event.charge),
                balance: text(event.balance),
                expiry: text(event.expiry),
                devices: text(event.devices),
            },
        },
        5 => Event::Logs(if event.success {
            let entries = (0..event.log_count)
                .map(|i| {
                    let log = unsafe { &*event.logs.add(i) };
                    LogRow {
                        title: text(log.title),
                        time: text(log.time),
                        label: text(log.label),
                        level: log.level,
                    }
                })
                .collect();
            Ok((entries, event.matching_count))
        } else {
            Err(text(event.message))
        }),
        6 => Event::Accounts(accounts(), text(event.message), event.success, id()),
        7 => Event::Notice(text(event.message)),
        8 => Event::Portal(text(event.message)),
        9 => Event::Campus(id(), text(event.message), event.flags, event.success),
        10 => Event::Update(text(event.message), event.flags),
        11 => Event::Adapter(text(event.adapter)),
        12 => Event::PortalTest(event.success),
        _ => return,
    };
    let _ = sender.send(copied);
}

pub struct Backend {
    handle: NonNull<c_void>,
    _sender: Box<mpsc::UnboundedSender<Event>>,
}

impl Backend {
    pub fn new() -> Option<(Self, mpsc::UnboundedReceiver<Event>)> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut sender = Box::new(sender);
        let context = ptr::from_mut(sender.as_mut()).cast();
        let handle = NonNull::new(unsafe { scau_nsh_backend(context, receive) })?;
        Some((
            Self {
                handle,
                _sender: sender,
            },
            receiver,
        ))
    }

    pub async fn binding_password(&self, id: &str, portal: bool) -> Option<String> {
        use tokio::sync::oneshot;
        unsafe extern "C" fn reply(context: *mut c_void, password: *const u16) {
            let tx = unsafe { Box::from_raw(context.cast::<oneshot::Sender<String>>()) };
            if !password.is_null() && !tx.is_closed() {
                let wide = PCWSTR(password);
                let _ = tx.send(String::from_utf16_lossy(unsafe { wide.as_wide() }));
            }
        }
        let id = CString::new(id).ok()?;
        let (tx, rx) = oneshot::channel::<String>();
        unsafe {
            scau_nsh_binding(
                self.handle.as_ptr(),
                id.as_ptr(),
                portal,
                Box::into_raw(Box::new(tx)).cast(),
                reply,
            );
        }
        rx.await.ok()
    }

    pub fn command(&self, command: Command) -> bool {
        self.submit(command, 0, "", [""; 2])
    }

    pub fn set_mode(&self, mode: Mode) -> bool {
        self.submit(Command::SetMode, mode as u32, "", [""; 2])
    }

    pub fn request_package(&self, id: &str) -> bool {
        self.submit(Command::RequestPackage, 0, id, [""; 2])
    }

    pub fn tick(&self, window_visible: bool) -> bool {
        self.submit(Command::Tick, u32::from(window_visible), "", [""; 2])
    }

    pub fn submit(&self, command: Command, flags: u32, id: &str, fields: [&str; 2]) -> bool {
        let Ok(key) = CString::new(id) else {
            return false;
        };
        if fields.iter().any(|v| v.contains('\0')) {
            return false;
        }
        let mut data = fields.map(|v| v.encode_utf16().chain([0]).collect::<Vec<_>>());
        let result = unsafe {
            scau_nsh_command(
                self.handle.as_ptr(),
                command,
                flags,
                key.as_ptr(),
                data[0].as_ptr(),
                data[1].as_ptr(),
            )
        };
        for unit in data.iter_mut().flatten() {
            unsafe { std::ptr::write_volatile(unit, 0) }
        }
        result
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        unsafe { scau_nsh_backend_free(self.handle.as_ptr()) };
    }
}
