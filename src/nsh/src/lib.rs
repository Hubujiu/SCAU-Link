mod backend;
mod home;
mod pages;

use std::{
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

use backend::{Account, Backend, Billing, Command, Connection, Event, Mode, Status};
use home::{Icon, home_page, icon};
use nsh_core::{
    desktop::{
        CloseReason, QuitMode, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrame,
        WindowPosition,
    },
    element::{
        ImageSrc, LayoutTransition, Spring,
        desktop::{self, MenuItem, WindowRef, current_window, tray},
        svg,
    },
    geometry::{Size, px},
    platform::Appearance,
    prelude::*,
};
use nsh_platform_windows::{AppOptions, AppSource, Root};
use pages::*;

const PAPER: u32 = 0xfcfdfb;
const SIDEBAR: u32 = 0xf1f6f0;
const INK: u32 = 0x202b27;
const MUTED: u32 = 0x516255;
const GREEN: u32 = 0x24745c;
const LINE: u32 = 0xd3ddd1;

const TRAY_ONLINE: &str = include_str!("../../../assets/tray-app.uri");
const TRAY_OFFLINE: &str = include_str!("../../../assets/tray-offline.uri");
const TRAY_CONNECTING: &str = include_str!("../../../assets/tray-connecting.uri");

#[derive(Clone, Default, PartialEq)]
struct Home {
    connection: Connection,
    mode: Mode,
    billing: Billing,
    online_since: Option<Instant>,
    pending: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Accounts,
    Settings,
    Logs,
}

#[derive(Clone, Default, PartialEq)]
enum Logs {
    #[default]
    Loading,
    Ready(Vec<backend::LogRow>, usize),
    Error(String),
}

#[derive(Clone, PartialEq)]
enum BindingSave {
    Idle,
    Pending,
    Saved(Account),
}

#[derive(Clone, Copy, PartialEq)]
enum PortalTest {
    Idle,
    Pending,
    Passed,
    Failed,
}

#[derive(Clone, PartialEq)]
enum Campus {
    Loading,
    Ready { running: bool, actionable: bool },
    Error(String),
}

#[derive(Clone)]
struct Ui {
    home: Signal<Home>,
    accounts: Signal<Vec<Account>>,
    bills: Signal<std::collections::BTreeMap<String, Billing>>,
    demo: bool,
    editor: Signal<Option<Account>>,
    binding_save: Signal<BindingSave>,
    notice: Signal<String>,
    portal: Signal<String>,
    campus: Signal<Option<(String, Campus)>>,
    portal_test: Signal<PortalTest>,
    saving: Signal<bool>,
    prefs: Signal<u32>,
    update: Signal<String>,
    update_phase: Signal<u32>,
    search: Signal<String>,
    filter: Signal<u32>,
    logs: Signal<Logs>,
    page: Signal<Page>,
    details: Signal<bool>,
    window_open: Signal<bool>,
    main_win: Signal<Option<WindowRef>>,
    backend: Rc<Backend>,
}

impl Home {
    fn allows_mode_change(&self) -> bool {
        !self.pending && matches!(self.connection.status, Status::Offline | Status::Error)
    }
}

impl Ui {
    fn ready(&self) -> bool {
        self.home.with(|home| home.connection.status != Status::Loading)
    }

    fn can_change_mode(&self) -> bool {
        !self.saving.get() && self.home.with(Home::allows_mode_change)
    }

    fn show_window(&self) {
        if self.window_open.get_untracked() {
            if let Some(win) = self.main_win.get_untracked() {
                win.restore();
                win.show();
                win.focus();
            }
            if !self.demo {
                backend::raise_main_window();
            }
        } else {
            self.window_open.set(true);
        }
    }

    fn command_result(&self, accepted: bool) {
        if accepted {
            self.home.update(|home| home.pending = true);
        } else {
            self.home.update(|home| home.connection.message = "操作失败".into());
        }
    }

    fn set_mode(&self, mode: Mode) {
        if self.can_change_mode() && self.home.with(|home| home.mode != mode) {
            self.command_result(self.backend.set_mode(mode));
        }
    }

    fn toggle_connection(&self) {
        let status = self.home.with(|home| home.connection.status);
        if self.home.with(|home| home.pending) || matches!(status, Status::Loading | Status::Stopping) {
            return;
        }
        if !status.session_active() && self.accounts.with(|rows| rows.iter().all(|a| a.name.is_empty())) {
            self.go_to(Page::Accounts);
            self.editor.set(Some(
                self.accounts
                    .with(|rows| rows.first().cloned().unwrap_or_default()),
            ));
            self.show_window();
            return;
        }
        let command = if status.session_active() {
            Command::Disconnect
        } else {
            Command::Connect
        };
        self.command_result(self.backend.command(command));
    }

    fn go_to(&self, page: Page) {
        if page == Page::Accounts {
            self.backend.request_package("");
        }
        if page == Page::Logs && self.page.get() != Page::Logs {
            self.load_logs();
        }
        if page != self.page.get() {
            self.editor.set(None);
            self.notice.set(String::new());
        }
        self.page.set(page);
    }

    fn load_logs(&self) {
        self.logs.set(
            if self.backend.submit(
                Command::LoadLogs,
                self.filter.get(),
                "",
                [&self.search.get(), ""],
            ) {
                Logs::Loading
            } else {
                Logs::Error("记录读取失败".into())
            },
        );
    }

    fn receive(&self, event: Event) {
        match event {
            Event::Preferences(value) => self.prefs.set(value),
            Event::Accounts(items, message, success, id) => {
                let changed = self.editor.get().is_some()
                    || self.accounts.with(|old| {
                        old.len() != items.len() || items.iter().any(|v| !old.contains(v))
                    });
                if success && changed {
                    let old = self.accounts.get();
                    let unchanged = |id: &str| {
                        items.iter().any(|item| {
                            item.id == id
                                && !item.portal_name.is_empty()
                                && old.iter().any(|prior| {
                                    prior.id == id && prior.portal_name == item.portal_name
                                })
                        })
                    };
                    self.bills.update(|bills| bills.retain(|id, _| unchanged(id)));
                    self.home.update(|home| {
                        if !unchanged(&home.connection.account_id) {
                            home.billing = Billing::default();
                        }
                    });
                    self.backend.request_package("");
                }
                if self.binding_save.get() == BindingSave::Pending {
                    if let Some(row) = items.iter().find(|row| success && row.id == id) {
                        self.binding_save.set(BindingSave::Saved(row.clone()));
                        self.notice.set(String::new());
                    } else {
                        self.binding_save.set(BindingSave::Idle);
                        self.notice.set(message);
                    }
                } else {
                    self.notice.set(message);
                }
                self.accounts.set(items);
            }
            Event::Notice(message) => self.notice.set(message),
            Event::Portal(origin) => {
                self.home.update(|v| {
                    v.pending = false;
                    v.connection.status = Status::Waiting;
                });
                self.portal.set(origin);
                self.page.set(Page::Home);
                self.show_window();
            }
            Event::PortalTest(success) => {
                if self.portal_test.get() == PortalTest::Pending {
                    self.portal_test.set(if success {
                        PortalTest::Passed
                    } else {
                        PortalTest::Failed
                    });
                }
            }
            Event::Campus(id, message, flags, actionable) => {
                if self
                    .campus
                    .with(|v| matches!(v, Some((key, Campus::Loading)) if *key == id))
                {
                    let state = match flags {
                        1 | 2 => Campus::Ready {
                            running: flags == 1,
                            actionable,
                        },
                        _ => Campus::Error(message),
                    };
                    self.campus.set(Some((id, state)));
                }
            }
            Event::Update(message, phase) => {
                if phase == 7 {
                    // Phase::InstallQueued: quit cleanly so scau-update can replace files.
                    desktop::quit();
                    return;
                }
                self.update_phase.set(phase);
                if self.update.get() != message {
                    self.update.set(message);
                }
            }
            Event::Adapter(adapter) => self.home.update(|v| v.connection.adapter = adapter),
            Event::Initialized {
                mode,
                connection,
                accounts,
            } => {
                if accounts.is_empty() {
                    self.editor.set(Some(Account::default()));
                    self.page.set(Page::Accounts);
                }
                self.accounts.set(accounts);
                self.home.update(|home| home.mode = mode);
                self.update_connection(connection);
            }
            Event::State(connection) => {
                if connection.status == Status::Connecting
                    && self.page.get() == Page::Accounts
                    && self.editor.get().is_none()
                {
                    self.go_to(Page::Home);
                }
                self.update_connection(connection);
            }
            Event::Mode(mode) => self.home.update(|home| home.mode = mode),
            Event::Settings(result) => {
                self.saving.set(false);
                if let Err(message) = &result {
                    self.notice.set(message.clone());
                } else {
                    self.notice.set(String::new());
                }
                self.home.update(|home| {
                    home.pending = false;
                    match result {
                        Ok(mode) => {
                            home.mode = mode;
                            home.connection.adapter = if mode == Mode::Wired {
                                "以太网"
                            } else {
                                "WLAN"
                            }
                            .into();
                            home.connection.message.clear();
                        }
                        Err(message) => home.connection.message = message,
                    }
                });
            }
            Event::Package {
                account_id,
                billing,
            } => {
                self.bills.update(|all| {
                    all.insert(account_id.clone(), billing.clone());
                });
                if self.home.with(|home| home.connection.account_id == account_id) {
                    self.home.update(|home| home.billing = billing);
                }
            }
            Event::Logs(result) => self.logs.set(match result {
                Ok((rows, total)) => Logs::Ready(rows, total),
                Err(message) => Logs::Error(message),
            }),
        }
    }

    fn update_connection(&self, mut connection: Connection) {
        self.portal.set(String::new());
        let online = connection.status == Status::Online;
        let request = online
            && !connection.account_id.is_empty()
            && self.home.with(|home| {
                home.connection.status != Status::Online
                    || home.connection.account_id != connection.account_id
            });
        if request {
            self.backend.request_package(&connection.account_id);
        }
        self.home.update(|home| {
            if !online || request {
                home.billing = Billing::default();
                home.online_since = online.then(Instant::now);
            }
            if connection.adapter.is_empty() {
                connection.adapter.clone_from(&home.connection.adapter);
            }
            home.connection = connection;
            home.pending = false;
        });
    }
}

fn current_window_size() -> (f32, f32) {
    current_window()
        .state()
        .map_or((960., 650.), |s| (s.content_bounds.size.width.0, s.content_bounds.size.height.0))
}

fn current_window_width() -> f32 {
    current_window_size().0
}

fn label(value: impl IntoReactive<SharedString>, size: f32, color: u32) -> impl IntoElement {
    text(value).text_size(px(size)).text_color(rgb(color))
}

fn title(value: &'static str) -> impl IntoElement {
    text(value)
        .text_size(px(24.0))
        .text_color(rgb(INK))
        .font_weight(FontWeight::SEMIBOLD)
}

fn button(
    caption: impl IntoReactive<SharedString>,
    enabled: impl IntoReactive<bool>,
    primary: bool,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button_content(
        label(caption, 14., if primary { 0xffffff } else { INK }),
        enabled,
        primary,
        press,
    )
}

fn button_content(
    content: impl IntoElement,
    enabled: impl IntoReactive<bool>,
    primary: bool,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    nsh_base::button()
        .disabled(enabled.into_reactive().map(|enabled| !enabled))
        .cursor_pointer()
        .min_h(px(36.0))
        .px_4()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(if primary { GREEN } else { LINE }))
        .bg(rgb(if primary { GREEN } else { 0xffffff }))
        .hover(move |style| style.bg(rgb(if primary { 0x195f49 } else { SIDEBAR })))
        .focus_visible(|style| style.border_color(rgb(0x163f8a)))
        .disabled_style(|style| style.opacity(0.5))
        .on_press(press)
        .child(content)
}

fn app_logo_src() -> ImageSrc {
    static LOGO: OnceLock<ImageSrc> = OnceLock::new();
    LOGO.get_or_init(|| ImageSrc::svg_markup(include_str!("../../../assets/app-icon.svg")))
        .clone()
}

fn window_header(demo: bool) -> impl IntoElement {
    view().flex_shrink(0.).child(
        nsh_base::title_bar().child(
            view()
                .h(px(44.))
                .pl_4()
                .gap_2()
                .flex_row()
                .items_center()
                .pointer_events(PointerEvents::None)
                .child(svg(app_logo_src()).w(px(22.)).h(px(22.)))
                .child(
                    text("SCAU Link")
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x1f483a)),
                )
                .child(view().w(px(1.)).h(px(14.)).mx_1().bg(rgb(0xd2dfd4)))
                .child(label(
                    if demo { "本地演示" } else { "华南农业大学" },
                    12.,
                    MUTED,
                )),
        ),
    )
}

fn navigation(ui: &Ui, returning: Signal<bool>) -> impl IntoElement + use<> {
    let prefs = ui.prefs;
    let sidebar = view()
        .z_index(move || i32::from(returning.get()))
        .w(move || px(if prefs.get() & 4 != 0 { 132. } else { 174. }))
        .p_4()
        .gap_3()
        .bg(rgb(SIDEBAR));
    let current = ui.page;
    let refs = [element_ref(), element_ref(), element_ref(), element_ref()];
    let mut nav = view().relative().gap_2().child(
        view()
            .absolute()
            .w_full()
            .h(px(41.))
            .flex_row()
            .items_center()
            .rounded(px(8.))
            .bg(rgb(0xe2eddf))
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true)
            .follow(move || Some(refs[current.get() as usize]))
            .follow_transition(Some(LayoutTransition::spring(
                Spring::new(280.).damping_ratio(0.84),
            )))
            .child(view().w(px(3.)).h(px(18.)).rounded(px(2.)).bg(rgb(GREEN))),
    );
    for (idx, (caption, page, which)) in [
        ("连接", Page::Home, Icon::Network),
        ("账号", Page::Accounts, Icon::Users),
        ("设置", Page::Settings, Icon::Settings),
        ("记录", Page::Logs, Icon::Logs),
    ]
    .into_iter()
    .enumerate()
    {
        let navigate = ui.clone();
        nav = nav.child(
            nsh_base::button()
                .element_ref(&refs[idx])
                .selected(move || current.get() == page)
                .cursor_pointer()
                .flex_row()
                .items_center()
                .h(px(41.))
                .gap_3()
                .px_4()
                .on_press(move || navigate.go_to(page))
                .child(icon(which, 18., GREEN))
                .child(
                    text(caption)
                        .text_size(px(15.))
                        .text_color(move || rgb(if current.get() == page { GREEN } else { INK }))
                        .hover(|s| s.text_color(rgb(GREEN))),
                ),
        );
    }
    let home = ui.home;
    let status = move || home.with(|h| h.connection.status);
    sidebar
        .child(nav)
        .child(view().flex_1())
        .child(view().h(px(1.)).bg(rgb(0xe3e9e1)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .child(view().w(px(5.)).h(px(5.)).rounded(px(3.)).bg(move || {
                    rgb(match status() {
                        Status::Online => 0x50956b,
                        Status::Offline | Status::Loading => 0x89968d,
                        Status::Error => 0xb24436,
                        _ => 0xba862c,
                    })
                }))
                .child(label(move || status().label(), 12., MUTED))
                .child(view().flex_1())
                .child(label(env!("SCAU_APP_VERSION"), 12., 0x78887e)),
        )
}

fn masked(name: &str) -> String {
    let head: String = name.chars().take(4).collect();
    let mut tail: Vec<char> = name.chars().rev().take(2).collect();
    tail.reverse();
    format!("{head}••••{}", tail.iter().collect::<String>())
}

fn main_window_content(ui: Ui) -> impl IntoElement {
    let win = current_window();
    let main_win = ui.main_win;
    main_win.set(Some(win.clone()));
    cleanup(move || main_win.set(None));

    if !ui.demo {
        let raised = std::cell::Cell::new(false);
        let raise_win = win.clone();
        effect(move || {
            if !raised.get() && raise_win.state().is_some_and(|s| s.visible) {
                raised.set(true);
                backend::raise_main_window();
            }
        });
    }

    // Resize natively when MiniMode changes while the window is open.
    let prefs = ui.prefs;
    let last_mini = std::cell::Cell::new((prefs.get_untracked() & 4) != 0);
    effect(move || {
        let mini = (prefs.get() & 4) != 0;
        if last_mini.replace(mini) != mini {
            let (w, h) = if mini { (690., 530.) } else { (960., 650.) };
            win.set_bounds(WindowFrame {
                width: Some(px(w)),
                height: Some(px(h)),
                ..Default::default()
            });
        }
    });

    let page = ui.page;
    let edit = ui.editor;
    let returning = signal(false);
    let horizontal = animated_value(0.);
    let vertical = animated_value(0.);
    let opacity = animated_value(1.);
    let previous = std::cell::Cell::new((page.get_untracked(), false));
    effect(move || {
        let next = page.get();
        let in_editor = next == Page::Accounts && edit.with(Option::is_some);
        let (from, was_editor) = previous.replace((next, in_editor));
        if from == next && in_editor == was_editor {
            return;
        }
        let spring = Spring::new(320.).damping_ratio(0.88);
        returning.set(from == next && was_editor);
        if from == next {
            vertical.set(0.);
            horizontal.set(if in_editor { 52. } else { -52. });
            let end = horizontal.spring(0., spring);
            if was_editor {
                spawn(async move {
                    if end.await {
                        returning.set(false);
                    }
                });
            }
        } else {
            horizontal.set(0.);
            vertical.set(if (next as u8) > (from as u8) { 32. } else { -32. });
            let _ = vertical.spring(0., spring);
        }
        opacity.set(0.12);
        let _ = opacity.spring(1., Spring::new(280.));
    });

    let home = ui.clone();
    let accounts = ui.clone();
    let notice = ui.notice;
    let settings = ui.clone();
    let logs = ui.clone();
    let content = view()
        .flex_1()
        .flex_row()
        .child(navigation(&ui, returning))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .mr_3()
                .mb_3()
                .rounded(px(18.))
                .bg(rgb(PAPER))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.))
                        .bind_translate_x(&horizontal)
                        .bind_translate_y(&vertical)
                        .bind_opacity(&opacity)
                        .p(move || px(if prefs.get() & 4 != 0 { 12. } else { 24. }))
                        .gap_2()
                        .child(when(
                            move || edit.get().is_none() && !notice.get().is_empty(),
                            move || label(move || notice.get(), 14., GREEN),
                        ))
                        .child(when(
                            move || page.get() == Page::Home,
                            move || scroll().flex_1().child(home_page(&home)),
                        ))
                        .child(when(
                            move || page.get() == Page::Accounts,
                            move || accounts_page(&accounts),
                        ))
                        .child(when(
                            move || page.get() == Page::Settings,
                            move || settings_page(&settings),
                        ))
                        .child(when(
                            move || page.get() == Page::Logs,
                            move || logs_page(&logs),
                        )),
                ),
        );
    view()
        .flex_1()
        .bg(rgb(SIDEBAR))
        .child(window_header(ui.demo))
        .child(content)
}

#[derive(Clone, PartialEq, Props)]
struct DesktopProps {
    #[prop(default)]
    demo: bool,
    #[prop(default)]
    silent: bool,
    #[prop(default)]
    initial_mini: bool,
}

struct Desktop;
impl Component for Desktop {
    type Props = DesktopProps;
    type Event = NoEvent;

    fn view(props: DesktopProps, _: Scope<NoEvent>) -> impl IntoElement {
        desktop::set_quit_mode(if props.demo {
            QuitMode::LastWindowClosed
        } else {
            QuitMode::Explicit
        });
        let Some((backend, mut events)) = Backend::new() else {
            return view().into_element();
        };
        if !backend.command(Command::Initialize) {
            return view().into_element();
        }
        let ui = Ui {
            home: signal(Home::default()),
            accounts: signal(Vec::new()),
            bills: signal(Default::default()),
            demo: props.demo,
            editor: signal(None),
            binding_save: signal(BindingSave::Idle),
            notice: signal(String::new()),
            portal: signal(String::new()),
            campus: signal(None),
            portal_test: signal(PortalTest::Idle),
            saving: signal(false),
            prefs: signal(if props.initial_mini { 4 } else { 0 }),
            update: signal(String::new()),
            update_phase: signal(0),
            search: signal(String::new()),
            filter: signal(0),
            logs: signal(Logs::Loading),
            page: signal(Page::Home),
            details: signal(true),
            window_open: signal(!props.silent),
            main_win: signal(None),
            backend: Rc::new(backend),
        };
        let listeners = ui.clone();
        spawn(async move {
            while let Some(event) = events.recv().await {
                listeners.receive(event);
            }
        });

        let reopen = ui.clone();
        desktop::on_reopen(move || reopen.show_window());

        // Single coarse background tick (30s): daily reconnect, idle update check, visible billing refresh.
        let tick_backend = ui.backend.clone();
        let tick_open = ui.window_open;
        set_interval(Duration::from_secs(30), move || {
            tick_backend.tick(tick_open.get_untracked());
        });

        // Native NSH system tray with color PNG icons, left-click show and native context menu.
        // Memoize the tray state so unrelated Home updates (e.g. billing refresh) do not re-run
        // the effect and wipe tray click/menu handlers via NSH's per-effect set_tray cleanup.
        if !props.demo {
            let tray_home = ui.home;
            let tray_state = computed(move || {
                let status = tray_home.with(|h| h.connection.status);
                let icon_kind = match status {
                    Status::Online => 0u8,
                    Status::Connecting | Status::Recovering | Status::Waiting => 1u8,
                    _ => 2u8,
                };
                (icon_kind, status.session_active(), status == Status::Online)
            });
            let tray_ui = ui.clone();
            effect(move || {
                let (icon_kind, active, online) = tray_state.get();
                let icon_uri = match icon_kind {
                    0 => TRAY_ONLINE,
                    1 => TRAY_CONNECTING,
                    _ => TRAY_OFFLINE,
                };
                let tip = if online {
                    "SCAU Link · 已连接"
                } else {
                    "SCAU Link"
                };
                let show_click = tray_ui.clone();
                let show_menu = tray_ui.clone();
                let toggle_menu = tray_ui.clone();
                desktop::set_tray(
                    tray()
                        .icon(icon_uri)
                        .tooltip(tip)
                        .on_click(move |_| show_click.show_window())
                        .menu([
                            MenuItem::new("打开 SCAU Link")
                                .on_select(move || show_menu.show_window()),
                            MenuItem::new(if active { "断开连接" } else { "连接校园网" })
                                .on_select(move || toggle_menu.toggle_connection()),
                            MenuItem::new("退出").on_select(desktop::quit),
                        ]),
                );
            });
            cleanup(|| desktop::set_tray(None));
        }

        let mut title_bar = TitleBarOptions::default();
        title_bar.style = TitleBarStyle::Hidden;
        title_bar.height = Some(px(44.));
        let mut attrs = WindowAttributes::default();
        attrs.min_size = Some(Some(Size::new(px(650.), px(490.))));
        attrs.title_bar = Some(title_bar);
        attrs.close_on_press = Some(props.demo);

        let initial_size = if props.initial_mini {
            Size::new(px(690.), px(530.))
        } else {
            Size::new(px(960.), px(650.))
        };
        let demo = props.demo;
        let window_open = ui.window_open;
        let content_ui = ui.clone();

        desktop::window()
            .id("main")
            .title("SCAU Link")
            .default_size(initial_size)
            .default_position(WindowPosition::Center)
            .attributes(attrs)
            .open(window_open)
            .on_close_press(move |reason| {
                if demo || reason == CloseReason::System {
                    desktop::quit();
                } else {
                    window_open.set(false);
                }
            })
            .on_open_change(move |change| {
                if !change.open {
                    window_open.set(false);
                    if demo {
                        desktop::quit();
                    }
                }
            })
            .content(move || main_window_content(content_ui.clone()))
            .into_element()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn scau_nsh_run(demo: bool, silent: bool, initial_mini: bool) -> i32 {
    // Pure Rust app: skip registering unused nsh/base JS component schemas so LTO strips them.
    nsh_platform_windows::set_ui_sets(Vec::new());
    const APP_ID: &str = "SCAULink.Desktop";
    let root = Root::new::<Desktop>(move || DesktopProps {
        demo,
        silent,
        initial_mini,
    })
    .app_id(APP_ID);
    let code = nsh_platform_windows::run_app(
        AppSource::Rust(root),
        AppOptions {
            title: "SCAU Link".into(),
            appearance: Appearance::Light,
            app_id: APP_ID.into(),
            single_instance: !demo,
            ..AppOptions::default()
        },
    );
    if code == std::process::ExitCode::SUCCESS {
        0
    } else {
        1
    }
}
