use std::sync::OnceLock;

use super::*;
use nsh_core::element::{ImageSrc, svg};

macro_rules! kubai {
    ($name:literal) => {
        include_str!(concat!("../../../assets/kubai/", $name, ".svg"))
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Icon {
    AppWindow,
    ArrowLeft,
    ArrowUpToLine,
    Check,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    CircleX,
    Clock,
    EthernetPort,
    Eye,
    EyeOff,
    Globe,
    GripVertical,
    Info,
    LogIn,
    LogOut,
    Logs,
    Monitor,
    Moon,
    Network,
    Plus,
    Power,
    RotateCw,
    Search,
    Settings,
    ShieldAlert,
    ShieldCheck,
    Trash,
    User,
    Users,
    Wifi,
    X,
}

impl Icon {
    const ALL_RAW: [&'static str; 33] = [
        kubai!("app-window"),
        kubai!("arrow-left"),
        kubai!("arrow-up-to-line"),
        kubai!("check"),
        kubai!("chevron-down"),
        kubai!("chevron-right"),
        kubai!("chevron-up"),
        kubai!("circle-x"),
        kubai!("clock"),
        kubai!("ethernet-port"),
        kubai!("eye"),
        kubai!("eye-off"),
        kubai!("globe"),
        kubai!("grip-vertical"),
        kubai!("info"),
        kubai!("log-in"),
        kubai!("log-out"),
        kubai!("logs"),
        kubai!("monitor"),
        kubai!("moon"),
        kubai!("network"),
        kubai!("plus"),
        kubai!("power"),
        kubai!("rotate-cw"),
        kubai!("search"),
        kubai!("settings"),
        kubai!("shield-alert"),
        kubai!("shield-check"),
        kubai!("trash"),
        kubai!("user"),
        kubai!("users"),
        kubai!("wifi"),
        kubai!("x"),
    ];

    pub(super) fn src(self) -> ImageSrc {
        static CACHE: OnceLock<[ImageSrc; 33]> = OnceLock::new();
        CACHE.get_or_init(|| Self::ALL_RAW.map(ImageSrc::svg_markup))[self as usize].clone()
    }
}

pub(super) fn icon(which: Icon, size: f32, tint: u32) -> impl IntoElement {
    svg(which.src())
        .w(px(size))
        .h(px(size))
        .text_color(rgb(tint))
}

pub(super) fn reactive_icon(
    which: impl Fn() -> Icon + 'static,
    size: f32,
    tint: impl Fn() -> u32 + 'static,
) -> impl IntoElement {
    svg(move || which().src())
        .w(px(size))
        .h(px(size))
        .text_color(move || rgb(tint()))
}

pub(super) fn glyph(mode: Mode) -> Icon {
    match mode {
        Mode::Wired => Icon::EthernetPort,
        Mode::Web => Icon::Globe,
        Mode::Wireless8021x => Icon::Wifi,
    }
}

pub(super) fn styled_select(offset: f32, opened: Signal<bool>) -> nsh_base::SelectElement {
    nsh_base::select()
        .offset(px(offset))
        .popup_class("origin-top transition-all ease-spring-[540,40]")
        .popup_starting_class("opacity-0 scale-y-90 -translate-y-1")
        .popup_ending_class("opacity-0 scale-y-95 -translate-y-1")
        .list_class("bg-white p-1 rounded-lg border border-[#d3ddd1]")
        .item_class("px-3 py-2 rounded-md text-[#202b27] focus:bg-[#dceadd] hover:bg-[#f1f6f0]")
        .on_open_change(move |event: &nsh_base::SelectEvent| {
            if let nsh_base::SelectEvent::OpenChange(value, _) = event {
                opened.set(*value);
            }
        })
}

fn picker(ui: &Ui) -> impl IntoElement + use<> {
    let home = ui.home;
    let saving = ui.saving;
    let disabled = move || saving.get() || !home.with(Home::allows_mode_change);
    let tint = move || if disabled() { 0x888e8c } else { MUTED };
    let model = ui.clone();
    let mode = move || home.with(|h| h.mode);
    let opened = signal(false);
    styled_select(9., opened)
        .items(
            Mode::ALL
                .iter()
                .map(|m| nsh_base::SelectItem::new(m.label(), m.label()))
                .collect::<Vec<_>>(),
        )
        .value(move || nsh_base::SelectValue::from(mode().label()))
        .accessibility_label("连接方式")
        .disabled(disabled)
        .item_class("rounded-md focus:bg-[#dceadd] hover:bg-[#f1f6f0]")
        .render_item(move |entry: &nsh_base::SelectEntry| {
            let item = Mode::ALL[entry.index as usize];
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .h(px(38.))
                .px_3()
                .child(icon(glyph(item), 17., GREEN))
                .child(label(item.label(), 14., INK))
        })
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_3()
                .w(px(182.))
                .h(px(36.))
                .border_1()
                .border_color(move || rgb(if disabled() { 0xe0e3e2 } else { LINE }))
                .rounded(px(8.))
                .bg(move || rgb(if disabled() { 0xeff1f0 } else { 0xffffff }))
                .child(reactive_icon(move || glyph(mode()), 17., tint))
                .child(
                    text(move || mode().label())
                        .text_size(px(14.))
                        .text_color(move || rgb(tint())),
                )
                .child(view().flex_1())
                .child(reactive_icon(
                    move || if opened.get() { Icon::ChevronUp } else { Icon::ChevronDown },
                    15.,
                    tint,
                )),
        )
        .on_change(move |value: &Option<SharedString>| {
            if let Some(mode) = Mode::ALL
                .into_iter()
                .find(|m| Some(m.label()) == value.as_deref())
            {
                model.set_mode(mode);
            }
        })
}

fn status_card(ui: &Ui) -> impl IntoElement + use<> {
    let home = ui.home;
    let accounts = ui.accounts;
    let action = ui.clone();
    let compact = move || current_window_width() < 800.;
    let online = move || home.with(|h| h.connection.status == Status::Online);
    let active = move || home.with(|h| h.connection.status.session_active());
    let color = move || {
        home.with(|h| match h.connection.status {
            Status::Online => GREEN,
            Status::Error => 0xb24436,
            Status::Offline => 0x52685a,
            _ => 0x946116,
        })
    };
    view()
        .p(move || px(if compact() { 18. } else { 28. }))
        .gap_4()
        .rounded(px(12.))
        .bg(rgb(0xeef5eb))
        .border_1()
        .border_color(rgb(0xd7e6d3))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_1()
                        .gap_3()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    view()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded(px(3.))
                                        .bg(move || rgb(color())),
                                )
                                .child(label("校园网认证", 13., MUTED)),
                        )
                        .child(
                            text(move || home.with(|h| h.connection.status.label()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(32.))
                                .text_color(move || rgb(color())),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(icon(Icon::User, 16., MUTED))
                                .child(label(
                                    move || {
                                        home.with(|h| {
                                            if online() && !h.connection.username.is_empty() {
                                                h.connection.username.clone()
                                            } else {
                                                accounts.with(|items| {
                                                    items
                                                        .iter()
                                                        .find(|a| !a.name.is_empty())
                                                        .map_or_else(
                                                            || "尚未绑定校园网".into(),
                                                            |item| masked(&item.name),
                                                        )
                                                })
                                            }
                                        })
                                    },
                                    14.,
                                    MUTED,
                                )),
                        )
                        .child(when(
                            move || home.with(|h| !h.connection.message.is_empty()),
                            move || {
                                label(
                                    move || home.with(|h| h.connection.message.clone()),
                                    13.,
                                    MUTED,
                                )
                            },
                        )),
                )
                .child(
                    view()
                        .p_3()
                        .bg(rgb(0xf3f8ef))
                        .rounded(px(66.))
                        .items_center()
                        .justify_center()
                        .child(
                            view()
                                .w(move || px(if compact() { 76. } else { 100. }))
                                .h(move || px(if compact() { 76. } else { 100. }))
                                .items_center()
                                .justify_center()
                                .rounded(px(50.))
                                .border_1()
                                .border_color(rgb(0xcfe0ca))
                                .bg(rgb(0xf9fbf7))
                                .child(reactive_icon(
                                    move || {
                                        home.with(|h| {
                                            if h.mode == Mode::Wired {
                                                Icon::Network
                                            } else {
                                                glyph(h.mode)
                                            }
                                        })
                                    },
                                    46.,
                                    || GREEN,
                                )),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .justify_between()
                .items_center()
                .gap_3()
                .min_h(px(54.))
                .child(
                    nsh_base::button()
                        .disabled(move || {
                            home.with(|h| {
                                h.pending
                                    || matches!(
                                        h.connection.status,
                                        Status::Loading | Status::Stopping
                                    )
                            })
                        })
                        .on_press(move || action.toggle_connection())
                        .cursor_pointer()
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .justify_center()
                        .h(px(42.))
                        .w(px(150.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(0xffffff))
                        .hover(|s| s.bg(rgb(0xf7fcf7)))
                        .focus_visible(|s| s.border_color(rgb(GREEN)))
                        .disabled_style(|s| s.opacity(0.55))
                        .child(reactive_icon(
                            move || if active() { Icon::LogOut } else { Icon::LogIn },
                            17.,
                            || GREEN,
                        ))
                        .child(label(
                            move || if active() { "断开连接" } else { "连接校园网" },
                            14.,
                            INK,
                        )),
                )
                .child(when(online, move || {
                    view()
                        .flex_1()
                        .items_end()
                        .gap_2()
                        .child(label(
                            move || home.with(|h| format!("余额 {}", h.billing.balance)),
                            15.,
                            INK,
                        ))
                        .child(label(
                            move || home.with(|h| h.billing.expiry.clone()),
                            13.,
                            MUTED,
                        ))
                })),
        )
}

fn metric(
    which: impl Fn() -> Icon + 'static,
    caption: &'static str,
    value: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(0.))
        .gap_3()
        .px_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(reactive_icon(which, 16., || MUTED))
                .child(label(caption, 13., MUTED)),
        )
        .child(label(value, 15., INK))
}

fn details_panel(ui: &Ui) -> impl IntoElement + use<> {
    let open = ui.details;
    let home = ui.home;
    let ready = ui.clone();
    let now = signal(Instant::now());
    // Run the 1-second timer only while online and expanded on screen; zero idle wakeups otherwise.
    effect(move || {
        if open.get() && home.with(|h| h.connection.status == Status::Online) {
            now.set(Instant::now());
            set_interval(Duration::from_secs(1), move || now.set(Instant::now()));
        }
    });
    let divider = || view().w(px(1.)).bg(rgb(LINE));
    nsh_base::collapsible()
        .open(move || open.get())
        .reveal(true)
        .child(
            nsh_base::button()
                .expanded(move || Some(open.get()))
                .disabled(move || !ready.ready())
                .cursor_pointer()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(46.))
                .px_4()
                .bg(rgb(0xffffff))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(LINE))
                .hover(|s| s.bg(rgb(SIDEBAR)))
                .focus_visible(|s| s.border_color(rgb(GREEN)))
                .on_press(move || {
                    now.set(Instant::now());
                    open.set(!open.get());
                })
                .child(label(
                    move || if open.get() { "收起详情" } else { "连接详情" },
                    14.,
                    MUTED,
                ))
                .child(reactive_icon(
                    move || if open.get() { Icon::ChevronUp } else { Icon::ChevronDown },
                    16.,
                    || MUTED,
                )),
        )
        .content(
            view().pt_4().child(
                view()
                    .flex_row()
                    .py_5()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded(px(9.))
                    .child(metric(
                        || Icon::Clock,
                        "在线时长",
                        move || {
                            home.with(|h| {
                                let secs = h.online_since.map_or(0, |start| {
                                    now.get().saturating_duration_since(start).as_secs()
                                });
                                format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
                            })
                        },
                    ))
                    .child(divider())
                    .child(metric(
                        move || home.with(|h| glyph(h.mode)),
                        "认证网卡",
                        move || home.with(|h| h.connection.adapter.clone()),
                    ))
                    .child(divider())
                    .child(metric(
                        || Icon::Monitor,
                        "在线设备",
                        move || home.with(|h| h.billing.devices.clone()),
                    )),
            ),
        )
}

pub(super) fn home_page(ui: &Ui) -> impl IntoElement + use<> {
    let portal = ui.portal;
    let approve = ui.backend.clone();
    view()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .pb_3()
                .child(title("连接"))
                .child(picker(ui)),
        )
        .child(status_card(ui))
        .child(when(
            move || !portal.get().is_empty(),
            move || {
                let backend = approve.clone();
                view()
                    .gap_2()
                    .child(label(
                        move || format!("请核对认证地址  {}", portal.get()),
                        14.,
                        INK,
                    ))
                    .child(button("确认认证地址并继续", true, true, move || {
                        backend.command(Command::Approve);
                        portal.set(String::new());
                    }))
            },
        ))
        .child(details_panel(ui))
}
