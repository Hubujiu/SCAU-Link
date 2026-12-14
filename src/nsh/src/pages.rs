use super::*;
use home::{Icon, icon, reactive_icon, styled_select};

fn field(name: &'static str, value: Signal<String>) -> impl IntoElement {
    view().gap_1().child(label(name, 13., MUTED)).child(
        nsh_core::element::input()
            .value(move || value.get())
            .on_change(move |text: &str| value.set(text.to_owned()))
            .h(px(40.))
            .px_3()
            .bg(rgb(0xffffff))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(LINE))
            .text_color(rgb(INK)),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Binding {
    Network,
    Portal,
}

impl Binding {
    fn title(self) -> &'static str {
        match self {
            Self::Network => "绑定校园网账号",
            Self::Portal => "绑定统一门户账号",
        }
    }

    fn badge(self) -> impl IntoElement {
        let (which, tint, bg) = match self {
            Self::Network => (Icon::Network, GREEN, 0xe6f2e9),
            Self::Portal => (Icon::Globe, 0x41678b, 0xeaf1f8),
        };
        view()
            .w(px(42.))
            .h(px(42.))
            .rounded(px(13.))
            .bg(rgb(bg))
            .items_center()
            .justify_center()
            .child(icon(which, 22., tint))
    }
}

fn editor(ui: &Ui) -> impl IntoElement + use<> {
    let notice = ui.notice;
    let edit = ui.editor;
    let selection = signal(None::<Binding>);
    let origin = signal((0f32, 0f32));
    let model = ui.clone();
    let mut menu = view().w_full().max_w(px(496.)).gap_3();
    for (kind, hint) in [
        (Binding::Network, "用于有线和无线校园网登录"),
        (Binding::Portal, "用于查询余额、套餐和在线设备"),
    ] {
        let name = move || {
            edit.with(|row| {
                row.as_ref()
                    .map(|a| match kind {
                        Binding::Network => a.name.clone(),
                        Binding::Portal => a.portal_name.clone(),
                    })
                    .unwrap_or_default()
            })
        };
        let bound = move || !name().is_empty();
        let anchor = element_ref();
        menu = menu.child(
            nsh_base::button()
                .accessibility_label(kind.title())
                .cursor_pointer()
                .element_ref(&anchor)
                .opacity(move || if selection.get() == Some(kind) { 0f32 } else { 1f32 })
                .flex_row()
                .items_center()
                .gap_4()
                .px_5()
                .h(px(88.))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(14.))
                .bg(rgb(0xffffff))
                .hover(|s| s.bg(rgb(0xf4faf5)).border_color(rgb(0xa7cbb6)))
                .active(|s| s.bg(rgb(0xe4f1e9)))
                .focus_visible(|s| s.border_color(rgb(GREEN)))
                .on_press(move || {
                    notice.set(String::new());
                    spawn(async move {
                        if let Some(m) = anchor.measure().await {
                            origin.set((
                                m.page.x.0 + m.frame.size.width.0 / 2.,
                                m.page.y.0 + m.frame.size.height.0 / 2.,
                            ));
                        }
                        selection.set(Some(kind));
                    });
                })
                .child(kind.badge())
                .child(
                    view()
                        .flex_1()
                        .gap_2()
                        .child(
                            text(kind.title())
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK)),
                        )
                        .child(label(
                            move || if bound() { name() } else { hint.to_owned() },
                            13.,
                            MUTED,
                        )),
                )
                .child(when(bound, || binding_tag("已绑定", GREEN, 0xe6f2e9)))
                .child(when(move || !bound(), || label("未绑定", 12., 0x819188)))
                .child(icon(Icon::ChevronRight, 17., MUTED)),
        );
    }
    view()
        .gap_6()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    nsh_base::button()
                        .accessibility_label("返回")
                        .cursor_pointer()
                        .w(px(34.))
                        .h(px(34.))
                        .rounded(px(9.))
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(rgb(SIDEBAR)))
                        .on_press(move || {
                            notice.set(String::new());
                            edit.set(None);
                        })
                        .child(icon(Icon::ArrowLeft, 20., GREEN)),
                )
                .child(
                    text(move || {
                        if edit.with(|row| row.as_ref().is_some_and(|a| !a.id.is_empty())) {
                            "管理账号"
                        } else {
                            "添加账号"
                        }
                    })
                    .text_size(px(24.))
                    .text_color(rgb(INK))
                    .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(view().items_center().pt_4().child(menu))
        .child(when(
            move || selection.get().is_some(),
            move || {
                binding_form(
                    &model,
                    &edit.get().unwrap_or_default(),
                    selection.get().unwrap(),
                    origin.get(),
                    selection,
                )
            },
        ))
        .into_element()
}

fn binding_form(
    ui: &Ui,
    item: &Account,
    kind: Binding,
    origin: (f32, f32),
    selection: Signal<Option<Binding>>,
) -> impl IntoElement + use<> {
    let portal = kind == Binding::Portal;
    let notice = ui.notice;
    let edit = ui.editor;
    let saving = ui.binding_save;
    let closing = signal(false);
    let id = item.id.clone();
    let original = if portal {
        item.portal_name.clone()
    } else {
        item.name.clone()
    };
    let bound = !original.is_empty();
    let name = signal(original);
    let pass = signal(String::new());
    let visible = signal(false);
    let loading = signal(bound);
    if bound {
        let backend = ui.backend.clone();
        let key = id.clone();
        spawn(async move {
            if let Some(saved) = backend.binding_password(&key, portal).await {
                pass.set(saved);
            } else {
                notice.set("无法读取已保存的密码，请重新输入".into());
            }
            loading.set(false);
        });
    }

    let progress = animated_value(0.);
    let spring = nsh_core::element::Spring::new(340.).damping_ratio(0.9);
    spawn(async move {
        next_frame().await;
        if !closing.get() {
            let _ = progress.spring(1., spring);
        }
    });
    let close = move || {
        if closing.get() || saving.get() == BindingSave::Pending {
            return;
        }
        closing.set(true);
        visible.set(false);
        notice.set(String::new());
        let done = progress.spring(0., nsh_core::element::Spring::new(420.).damping_ratio(0.95));
        spawn(async move {
            done.await;
            if let BindingSave::Saved(account) = saving.get() {
                edit.set(Some(account));
                saving.set(BindingSave::Idle);
            }
            selection.set(None);
        });
    };
    effect(move || {
        if matches!(saving.get(), BindingSave::Saved(_)) {
            untracked(close);
        }
    });
    let enabled = move || !loading.get() && !closing.get() && saving.get() == BindingSave::Idle;
    let (width, height) = current_window_size();
    let panel_h = if portal { 398. } else { 354. };
    let mut form = view()
        .gap_4()
        .bind_opacity(&progress.interpolate(&[0., 0.42, 1.], &[0., 0., 1.]))
        .child(field("账号", name))
        .child(
            view().gap_1().child(label("密码", 13., MUTED)).child(
                view()
                    .flex_row()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .px_2()
                    .child(
                        nsh_core::element::input()
                            .flex_1()
                            .h(px(40.))
                            .px_1()
                            .value(move || pass.get())
                            .masked(move || !visible.get())
                            .on_change(move |value: &str| {
                                if !loading.get() {
                                    pass.set(value.to_owned())
                                }
                            })
                            .text_color(rgb(INK)),
                    )
                    .child(
                        nsh_base::button()
                            .cursor_pointer()
                            .accessibility_label(move || {
                                Some(SharedString::from(if visible.get() {
                                    "隐藏密码"
                                } else {
                                    "显示密码"
                                }))
                            })
                            .w(px(32.))
                            .h(px(32.))
                            .rounded(px(7.))
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(rgb(SIDEBAR)))
                            .on_press(move || visible.set(!visible.get()))
                            .child(reactive_icon(
                                move || if visible.get() { Icon::EyeOff } else { Icon::Eye },
                                18.,
                                || MUTED,
                            )),
                    ),
            ),
        );
    let backend = ui.backend.clone();
    let key = id.clone();
    let submit = move |command| {
        let user = name.get().trim().to_owned();
        if user.is_empty() || pass.with(String::is_empty) {
            notice.set("请输入账号和密码".into());
            return;
        }
        notice.set("处理中…".into());
        if !pass.with(|v| backend.submit(command, 0, &key, [&user, v])) {
            notice.set("操作失败".into());
        } else if matches!(command, Command::Save | Command::SavePortal) {
            saving.set(BindingSave::Pending);
        }
    };
    let save = submit.clone();
    form = form.child(button("保存", enabled, true, move || {
        save(if portal { Command::SavePortal } else { Command::Save })
    }));
    if portal {
        let mut actions = view()
            .flex_row()
            .gap_2()
            .justify_between()
            .child(button("测试门户密码", enabled, false, move || {
                submit(Command::Test)
            }));
        if bound && !item.name.is_empty() {
            let confirm = signal(false);
            let backend = ui.backend.clone();
            actions = actions.child(button(
                move || if confirm.get() { "确认解除绑定" } else { "解除绑定" },
                enabled,
                false,
                move || {
                    if !confirm.get() {
                        confirm.set(true);
                        return;
                    }
                    if !backend.submit(Command::SavePortal, 2, &id, [""; 2]) {
                        notice.set("解除绑定失败".into());
                    } else {
                        saving.set(BindingSave::Pending);
                    }
                },
            ));
        }
        form = form.child(actions);
    }
    form = form.child(label(move || notice.get(), 13., GREEN));
    let dx = origin.0 - width / 2.;
    let dy = origin.1 - height / 2.;
    let modal = view()
        .flex_1()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(rgba(0x10291d55))
                .on_press(close)
                .bind_opacity(&progress),
        )
        .child(
            view()
                .w_full()
                .max_w(px(496.))
                .h(px(panel_h))
                .p_6()
                .gap_4()
                .bind_translate_x(&progress.interpolate(&[0., 1.], &[dx, 0.]))
                .bind_translate_y(&progress.interpolate(&[0., 1.], &[dy, 0.]))
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(LINE))
                        .rounded(px(15.))
                        .shadow_lg()
                        .bind_transform(
                            nsh_core::TransformKind::ScaleY,
                            &progress.interpolate(&[0., 1.], &[88. / panel_h, 1.]),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .bind_translate_y(&progress.interpolate(&[0., 1.], &[panel_h / 2. - 45., 0.]))
                        .child(kind.badge())
                        .child(
                            text(kind.title())
                                .flex_1()
                                .text_size(px(18.))
                                .text_color(rgb(INK))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            view()
                                .bind_opacity(&progress.interpolate(&[0.08, 0.55], &[0., 1.]))
                                .child(
                                    nsh_base::button()
                                        .accessibility_label("关闭")
                                        .cursor_pointer()
                                        .w(px(32.))
                                        .h(px(32.))
                                        .rounded(px(8.))
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(rgb(SIDEBAR)))
                                        .on_press(close)
                                        .child(icon(Icon::X, 18., MUTED)),
                                ),
                        ),
                )
                .child(form),
        );
    nsh_base::dialog()
        .animation(nsh_core::element::ModalAnimation::None)
        .on_cancel(close)
        .child(modal)
}

fn binding_tag(name: &'static str, color: u32, background: u32) -> impl IntoElement {
    view()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(rgb(background))
        .child(label(name, 11., color))
}

#[derive(Clone, Copy, PartialEq)]
struct LiftedAccount {
    item: ReadSignal<Account>,
    top: f32,
    x: nsh_core::element::AnimatedValue,
    y: nsh_core::element::AnimatedValue,
    scale: nsh_core::element::AnimatedValue,
}

const ACCOUNT_GAP: f32 = 12.;

#[derive(Clone, Copy, PartialEq)]
struct AccountSlot {
    top: f32,
    height: f32,
    shift: nsh_core::element::AnimatedValue,
}

#[derive(Clone, PartialEq)]
struct AccountDrag {
    slots: Vec<AccountSlot>,
    from: usize,
    to: usize,
}

impl AccountDrag {
    fn offset(&self, index: usize) -> f32 {
        let source = self.slots[self.from];
        let target = self.slots[index];
        let delta = target.top - source.top;
        if index > self.from {
            delta + target.height - source.height
        } else {
            delta
        }
    }

    fn preview(&mut self, y: f32) {
        let to = (0..self.slots.len())
            .min_by(|&a, &b| {
                (self.offset(a) - y)
                    .abs()
                    .total_cmp(&(self.offset(b) - y).abs())
            })
            .unwrap_or(self.from);
        if to == self.to {
            return;
        }
        let step = self.slots[self.from].height + ACCOUNT_GAP;
        let shift = |i, end| {
            if self.from < i && i <= end {
                -step
            } else if end <= i && i < self.from {
                step
            } else {
                0.
            }
        };
        for (i, slot) in self.slots.iter().enumerate() {
            if shift(i, self.to) != shift(i, to) {
                let _ = slot.shift.spring(
                    shift(i, to),
                    nsh_core::element::Spring::new(245.).damping_ratio(0.82),
                );
            }
        }
        self.to = to;
    }
}

fn account_content(rows: &Ui, item: ReadSignal<Account>) -> impl IntoElement + use<> {
    let home = rows.home;
    let bills = rows.bills;
    let active = move || {
        home.with(|v| {
            v.connection.status == Status::Online
                && v.connection.account_id == item.get().id
                && v.connection.username == item.get().name
        })
    };
    let bill = move || bills.with(|all| all.get(&item.get().id).cloned().unwrap_or_default());
    let compact = move || current_window_width() < 800.;
    let handle = view()
        .flex_row()
        .gap_2()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .child(icon(Icon::GripVertical, 16., 0x8e9c94))
        .child(
            view()
                .w(px(38.))
                .h(px(38.))
                .rounded(px(10.))
                .bg(rgb(SIDEBAR))
                .items_center()
                .justify_center()
                .child(icon(Icon::User, 19., GREEN)),
        )
        .child(
            view()
                .gap_1()
                .flex_1()
                .min_w(px(0.))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .flex_wrap()
                        .child(
                            text(move || {
                                item.with(|a| {
                                    if a.name.is_empty() {
                                        a.portal_name.clone()
                                    } else {
                                        a.name.clone()
                                    }
                                })
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .text_color(rgb(INK)),
                        )
                        .child(when(
                            move || !item.get().name.is_empty(),
                            || binding_tag("校园网", GREEN, 0xe6f2e9),
                        ))
                        .child(when(
                            move || !item.get().portal_name.is_empty(),
                            || binding_tag("统一门户", 0x41678b, 0xeaf1f8),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .min_h(px(23.))
                        .child(when(active, || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(12.))
                                .bg(rgb(0xe6f2e6))
                                .child(view().w(px(5.)).h(px(5.)).rounded(px(3.)).bg(rgb(GREEN)))
                                .child(label("活跃中", 12., GREEN))
                        }))
                        .child(label(move || format!("在线 {}", bill().devices), 12., MUTED)),
                ),
        );
    let data = view()
        .flex_row()
        .gap_3()
        .items_center()
        .child(account_metric("余额", move || bill().balance, 86.))
        .child(account_metric(move || bill().fee_label, move || bill().fee, 108.))
        .child(account_metric(
            move || bill().charge_label,
            move || bill().charge,
            114.,
        ));
    view().child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(view().flex_row().items_center().gap_2().child(handle).flex_1().min_w(px(310.)))
            .child(data.style_when(compact, |s| s.w_full().justify_between())),
    )
}

fn empty_list(which: Icon) -> impl IntoElement {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .items_center()
        .justify_center()
        .gap_3()
        .child(
            view()
                .w(px(72.))
                .h(px(72.))
                .rounded(px(36.))
                .bg(rgb(0xeaf3eb))
                .items_center()
                .justify_center()
                .child(icon(which, 34., 0x5a8976)),
        )
        .child(label("暂无", 15., MUTED))
}

pub(super) fn accounts_page(ui: &Ui) -> impl IntoElement + use<> {
    let edit = ui.editor;
    let accounts = ui.accounts;
    let notice = ui.notice;
    let list = ui.clone();
    let form = ui.clone();
    let lifted = signal(None::<LiftedAccount>);
    let scroll_y = signal(0f32);
    let overlay = ui.clone();
    let viewport = element_ref();
    let list_view = scroll()
        .element_ref(&viewport)
        .flex_1()
        .on_scroll(move |event: &nsh_core::element::ScrollEvent| scroll_y.set(event.offset.y.0))
        .child(
            view()
                .gap_3()
                .child(when(move || edit.get().is_some(), move || editor(&form)))
                .child(when(
                    move || edit.get().is_none(),
                    move || {
                        let rows = list.clone();
                        let positions =
                            signal(std::collections::BTreeMap::<String, AccountSlot>::new());
                        let frozen = signal(None::<Vec<Account>>);
                        let order = move || {
                            accounts.with(|items| (items.len(), items.first().map(|a| a.id.clone())))
                        };
                        let previous = std::cell::Cell::new(untracked(order));
                        effect(move || {
                            use nsh_core::element::{
                                LayoutAnimation, LayoutCurve, LayoutTransition, Spring,
                            };
                            let (count, first) = order();
                            let (old_count, old_first) = previous.replace((count, first.clone()));
                            if frozen.with_untracked(Option::is_some) {
                                return;
                            }
                            let removed = count < old_count;
                            let pinned = count == old_count && first != old_first;
                            if !removed && !pinned {
                                return;
                            }
                            if pinned && scroll_y.get_untracked() > 0. {
                                viewport.scroll_to(Default::default(), true);
                            }
                            animate_layout(LayoutAnimation {
                                update: Some(LayoutTransition::spring(
                                    Spring::new(320.).damping_ratio(0.82),
                                )),
                                delete: Some(LayoutTransition::new(
                                    LayoutCurve::EaseInEaseOut,
                                    105.,
                                )),
                                ..Default::default()
                            });
                        });
                        view()
                            .gap(px(ACCOUNT_GAP))
                            .child(
                                view()
                                    .flex_row()
                                    .justify_between()
                                    .items_center()
                                    .pb_6()
                                    .child(title("账号"))
                                    .child(button_content(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(icon(Icon::Plus, 16., GREEN))
                                            .child(label("新增", 14., INK)),
                                        true,
                                        false,
                                        move || {
                                            notice.set(String::new());
                                            edit.set(Some(Account::default()));
                                        },
                                    )),
                            )
                            .child(each(
                                move || frozen.get().unwrap_or_else(|| accounts.get()),
                                |a| a.id.clone(),
                                move |item, _| {
                                    account_row(&rows, item, positions, frozen, lifted, scroll_y)
                                },
                            ))
                    },
                )),
        );
    view()
        .relative()
        .flex_1()
        .child(list_view)
        .child(when(
            move || edit.get().is_none() && accounts.with(Vec::is_empty),
            || empty_list(Icon::Users),
        ))
        .child(when(
            move || lifted.get().is_some(),
            move || {
                let Some(row) = lifted.get() else {
                    return view().into_element();
                };
                view()
                    .absolute()
                    .top(px(row.top))
                    .w_full()
                    .pointer_events(PointerEvents::None)
                    .bind_translate_x(&row.x)
                    .bind_translate_y(&row.y)
                    .bind_scale(&row.scale)
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(GREEN))
                    .bg(rgb(0xffffff))
                    .p_3()
                    .shadow_lg()
                    .child(account_content(&overlay, row.item))
                    .into_element()
            },
        ))
}

fn delete_dialog(ui: &Ui, account: Account, open: Signal<bool>) -> impl IntoElement + use<> {
    let backend = ui.backend.clone();
    let home = ui.home;
    let notice = ui.notice;
    let id = account.id;
    let check_id = id.clone();
    let name = if account.name.is_empty() {
        account.portal_name
    } else {
        account.name
    };
    let progress = animated_value(0.);
    let closing = signal(false);
    spawn(async move {
        next_frame().await;
        if !closing.get() {
            let _ = progress.spring(1., nsh_core::element::Spring::new(280.).damping_ratio(0.9));
        }
    });
    let dismiss = move |confirmed: bool| {
        if closing.get() {
            return;
        }
        closing.set(true);
        let backend = backend.clone();
        let id = id.clone();
        let done = progress.spring(0., nsh_core::element::Spring::new(400.).damping_ratio(0.95));
        spawn(async move {
            done.await;
            open.set(false);
            if confirmed && !backend.submit(Command::Remove, 0, &id, [""; 2]) {
                notice.set("账号删除失败".into());
            }
        });
    };
    let confirm = dismiss.clone();
    let cancel = move || dismiss(false);
    let panel = view()
        .w_full()
        .max_w(px(400.))
        .p_6()
        .gap_4()
        .bg(rgb(0xffffff))
        .rounded(px(16.))
        .border_1()
        .border_color(rgb(LINE))
        .shadow_lg()
        .bind_scale(&progress.interpolate(&[0., 1.], &[0.88, 1.]))
        .bind_opacity(&progress)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .w(px(40.))
                        .h(px(40.))
                        .rounded(px(12.))
                        .bg(rgb(0xfbece8))
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Trash, 20., 0xab3d32)),
                )
                .child(
                    text("删除账号？")
                        .text_color(rgb(INK))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(19.)),
                ),
        )
        .child(
            view()
                .gap_2()
                .child(label(
                    format!("将从本机删除账号 {name} 和已保存的凭据。"),
                    14.,
                    INK,
                ))
                .child(label(
                    move || {
                        home.with(|h| {
                            if h.connection.status.session_active()
                                && h.connection.account_id == check_id
                            {
                                "当前连接会保留。下次使用此账号时需要重新绑定。"
                            } else {
                                "下次使用此账号时需要重新绑定。"
                            }
                        })
                    },
                    13.,
                    MUTED,
                )),
        )
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap_3()
                .child(button("取消", true, false, cancel.clone()))
                .child(
                    nsh_base::button()
                        .accessibility_label("确认删除")
                        .cursor_pointer()
                        .h(px(36.))
                        .px_4()
                        .rounded(px(7.))
                        .items_center()
                        .justify_center()
                        .bg(rgb(0xb43d32))
                        .hover(|s| s.bg(rgb(0x9c332a)))
                        .focus_visible(|s| s.border_1().border_color(rgb(INK)))
                        .on_press(move || confirm(true))
                        .child(label("确认删除", 14., 0xffffff)),
                ),
        );
    nsh_base::dialog()
        .animation(nsh_core::element::ModalAnimation::None)
        .on_cancel(cancel.clone())
        .child(
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x10291d55))
                        .bind_opacity(&progress)
                        .on_press(cancel),
                )
                .child(panel),
        )
}

fn account_row(
    rows: &Ui,
    item: ReadSignal<Account>,
    positions: Signal<std::collections::BTreeMap<String, AccountSlot>>,
    frozen: Signal<Option<Vec<Account>>>,
    lifted: Signal<Option<LiftedAccount>>,
    scroll_y: Signal<f32>,
) -> impl IntoElement + use<> {
    let accounts = rows.accounts;
    let notice = rows.notice;
    let edit = rows.editor;
    let shift = animated_value(0.);
    let drag = signal(None::<AccountDrag>);
    let id = item.get().id;
    let x = animated_value(0.);
    let y = animated_value(0.);
    let lift = animated_value(1.);
    let dragging = signal(false);
    let model = rows.clone();
    let remove = signal(false);
    let apply = signal(false);
    let campus = rows.campus;
    let key = id.clone();
    let backend = rows.backend.clone();
    let dialog_model = rows.clone();
    let body = view().gap_3().pt_3().child(when(
        move || campus.with(|v| v.0 == key),
        move || {
            let host = backend.clone();
            let account = id.clone();
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(label(move || campus.get().1, 14., INK))
                .child(button(
                    move || {
                        format!(
                            "{}{}",
                            if apply.get() { "确认" } else { "" },
                            match campus.get().2 {
                                1 => "暂停服务",
                                2 => "恢复服务",
                                _ => "不可操作",
                            }
                        )
                    },
                    move || campus.get().2 != 0,
                    false,
                    move || {
                        if !apply.get() {
                            apply.set(true);
                            return;
                        }
                        apply.set(false);
                        if !host.submit(Command::Apply, campus.get().2, &account, [""; 2]) {
                            notice.set("请重新查询服务".into());
                        }
                        campus.set(Default::default());
                    },
                ))
        },
    ));
    let menu_open = signal(false);
    let flash = signal(false);
    let last_left = signal(None::<(Instant, f32, f32)>);
    let selected = move || flash.get() || menu_open.get();
    let card = view()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(0xffffff))
        .hover(|s| s.bg(rgb(0xf5f9f5)).border_color(rgb(0xc8ddcd)))
        .active(|s| s.bg(rgb(0xe4f1e9)))
        .style_when(selected, |s| s.bg(rgb(0xedf6ef)).border_color(rgb(0xb7d9bf)))
        .on_mouse_up(move |e: &nsh_core::element::MouseEvent| {
            if e.button == Some(nsh_core::element::MouseButton::Left) && !dragging.get() {
                let (px_x, px_y) = (e.page_position.x.0, e.page_position.y.0);
                if last_left.get().is_some_and(|(t, ox, oy)| {
                    t.elapsed() < Duration::from_millis(330) && (px_x - ox).hypot(px_y - oy) <= 6.
                }) {
                    notice.set(String::new());
                    edit.set(Some(item.get()));
                    return;
                }
                last_left.set(Some((Instant::now(), px_x, px_y)));
            } else {
                last_left.set(None);
            }
            flash.set(true);
            set_timeout(Duration::from_millis(320), move || flash.set(false));
        })
        .p_3()
        .pan_values(Some(&x), Some(&y))
        .on_pan_start(move |_: &PanEvent| {
            last_left.set(None);
            if lifted.get().is_some() {
                return;
            }
            let items = accounts.get();
            let Some(from) = items.iter().position(|a| a.id == item.get().id) else {
                return;
            };
            let Some(slots) = positions.with(|map| {
                items
                    .iter()
                    .map(|a| map.get(&a.id).copied())
                    .collect::<Option<Vec<_>>>()
            }) else {
                return;
            };
            frozen.set(Some(items));
            lifted.set(Some(LiftedAccount {
                item,
                top: slots[from].top - scroll_y.get(),
                x,
                y,
                scale: lift,
            }));
            drag.set(Some(AccountDrag {
                slots,
                from,
                to: from,
            }));
            dragging.set(true);
            let _ = lift.spring(1.018, nsh_core::element::Spring::new(180.));
            spawn(async move {
                while drag.with(Option::is_some) {
                    next_frame().await;
                    let delta = y.value().await;
                    drag.update(|state| {
                        if let Some(state) = state {
                            state.preview(delta);
                        }
                    });
                }
            });
        })
        .on_pan_end(move |e: &PanEvent| {
            let Some(mut state) = drag.get() else {
                return;
            };
            drag.set(None);
            state.preview(if e.cancelled || !model.ready() {
                0.
            } else {
                e.translation.y.0
            });
            let spring = nsh_core::element::Spring::new(280.).damping_ratio(0.82);
            let scale_end = lift.spring(1., spring);
            let x_end = x.spring(0., spring);
            let y_end = y.spring(state.offset(state.to), spring);
            if state.to != state.from {
                model
                    .backend
                    .submit(Command::MoveTo, state.to as u32, &item.get().id, [""; 2]);
            }
            spawn(async move {
                y_end.await;
                x_end.await;
                scale_end.await;
                for slot in state.slots {
                    slot.shift.set(0.);
                }
                y.set(0.);
                x.set(0.);
                dragging.set(false);
                lifted.set(None);
                frozen.set(None);
            });
        })
        .child(account_content(rows, item));
    let mut menu = nsh_base::context_menu()
        .trigger(card)
        .on_open_change(move |e: &nsh_base::ContextMenuEvents| {
            if let nsh_base::ContextMenuEvents::OpenChange(open, _) = e {
                menu_open.set(*open);
                last_left.set(None);
            }
        })
        .popup_class("w-[184px] p-1 bg-white rounded-lg border border-[#d3ddd1] shadow-lg transition-all ease-spring-[540,40]")
        .popup_starting_class("opacity-0 scale-95");
    for (caption, which) in [
        ("置顶", Icon::ArrowUpToLine),
        ("管理", Icon::User),
        ("校园网", Icon::Network),
        ("删除", Icon::Trash),
    ] {
        let (icon_color, text_color, highlight) = if caption == "删除" {
            (0xb43d32, 0xb43d32, 0xfbece8)
        } else {
            (GREEN, INK, SIDEBAR)
        };
        let host = rows.backend.clone();
        menu = menu.child(when(
            move || {
                caption != "置顶"
                    || accounts.with(|a| a.first().is_some_and(|v| v.id != item.get().id))
            },
            move || {
                let host = host.clone();
                nsh_base::menu_item()
                    .accessibility_label(caption)
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .h(px(38.))
                    .rounded(px(6.))
                    .hover(move |s| s.bg(rgb(highlight)))
                    .focus_visible(move |s| s.bg(rgb(highlight)))
                    .child(icon(which, 17., icon_color))
                    .child(label(caption, 14., text_color))
                    .on_select(move || {
                        remove.set(false);
                        apply.set(false);
                        notice.set(String::new());
                        campus.set(Default::default());
                        match caption {
                            "管理" => edit.set(Some(item.get())),
                            "校园网" => {
                                notice.set("查询中…".into());
                                host.submit(Command::Prepare, 0, &item.get().id, [""; 2]);
                            }
                            "删除" => remove.set(true),
                            "置顶" => {
                                host.submit(Command::Pin, 0, &item.get().id, [""; 2]);
                            }
                            _ => {}
                        }
                    })
            },
        ));
    }
    view()
        .z_index(move || {
            i32::from(accounts.with(|all| all.first().is_some_and(|a| a.id == item.get().id)))
        })
        .opacity(move || if dragging.get() { 0f32 } else { 1f32 })
        .bind_translate_y(&shift)
        .on_layout(move |bounds: &nsh_core::Bounds<nsh_core::Points>| {
            positions.update(|map| {
                map.insert(
                    item.get().id,
                    AccountSlot {
                        top: bounds.origin.y.0,
                        height: bounds.size.height.0,
                        shift,
                    },
                );
            });
        })
        .child(menu)
        .child(when(
            move || remove.get(),
            move || delete_dialog(&dialog_model, item.get(), remove),
        ))
        .child(
            nsh_base::collapsible()
                .open(move || campus.with(|v| v.0 == item.get().id))
                .reveal(true)
                .content(body),
        )
}

fn account_metric(
    caption: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
    width: f32,
) -> impl IntoElement {
    view()
        .w(px(width))
        .items_end()
        .gap_2()
        .child(label(caption, 12., MUTED))
        .child(
            text(value)
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK)),
        )
}

fn panel() -> nsh_core::element::View {
    view()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(0xffffff))
}

fn header(
    title_text: &'static str,
    caption: impl IntoReactive<SharedString>,
    enabled: impl IntoReactive<bool>,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .child(title(title_text))
        .child(button_content(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(icon(Icon::RotateCw, 16., GREEN))
                .child(label(caption, 14., INK)),
            enabled,
            false,
            press,
        ))
}

fn option_row(ui: &Ui, caption: &'static str, which: Icon, bit: u32) -> impl IntoElement + use<> {
    let prefs = ui.prefs;
    let saving = ui.saving;
    let home = ui.home;
    let backend = ui.backend.clone();
    nsh_base::switch()
        .accessibility_label(caption)
        .disabled(move || saving.get() || home.with(|v| v.pending))
        .checked(move || prefs.get() & bit != 0)
        .on_change(move |&on: &bool| {
            let flags = if on {
                prefs.get() | bit
            } else {
                prefs.get() & !bit
            };
            saving.set(backend.submit(Command::Preferences, flags, "", [""; 2]));
        })
        .flex_row_reverse()
        .items_center()
        .justify_between()
        .px_3()
        .h(px(52.))
        .cursor_pointer()
        .track_class("w-10 rounded-full bg-[#dfe6dc] p-0.5 transition-colors checked:bg-[#24745c]")
        .thumb_class("size-4 rounded-full bg-white transition-transform checked:translate-x-5 ease-spring-[540,40]")
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_4()
                .child(icon(which, 18., MUTED))
                .child(label(caption, 14., INK)),
        )
}

fn startup_slot(ui: &Ui, slot: usize) -> impl IntoElement + use<> {
    let prefs = ui.prefs;
    let saving = ui.saving;
    let host = ui.backend.clone();
    let opened = signal(false);
    let prefix = ["开机连接", "备用方式一", "备用方式二"][slot];
    let values = [
        if slot == 0 { "跟随上次选择" } else { "不使用" },
        Mode::Wired.label(),
        Mode::Web.label(),
        Mode::Wireless8021x.label(),
    ];
    let selected = move || ((prefs.get() >> (4 * (slot + 1))) & 15) as usize;
    styled_select(9., opened)
        .w_full()
        .accessibility_label(prefix)
        .disabled(move || saving.get())
        .items(move || {
            values
                .iter()
                .enumerate()
                .map(|(i, &name)| {
                    let used = i != 0
                        && (0..slot).any(|j| ((prefs.get() >> (4 * (j + 1))) & 15) as usize == i);
                    nsh_base::SelectItem::new(name, name).disabled(used)
                })
                .collect::<Vec<_>>()
        })
        .value(move || nsh_base::SelectValue::from(values[selected()]))
        .item_class("rounded-md focus:bg-[#edf4ea] hover:bg-[#edf4ea] disabled:opacity-40")
        .render_item(move |entry: &nsh_base::SelectEntry| {
            let i = entry.index as usize;
            let which = if i == 0 {
                Icon::Network
            } else {
                home::glyph(Mode::ALL[i - 1])
            };
            view()
                .flex_row()
                .h(px(38.))
                .px_3()
                .items_center()
                .gap_3()
                .child(icon(which, 16., GREEN))
                .child(label(values[i], 14., INK))
                .child(view().flex_1())
                .child(when(move || i == selected(), || icon(Icon::Check, 16., GREEN)))
        })
        .trigger(
            panel()
                .h(px(40.))
                .w_full()
                .px_3()
                .flex_row()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .border_color(move || rgb(if opened.get() { GREEN } else { LINE }))
                .child(label(move || format!("{prefix}：{}", values[selected()]), 14., INK))
                .child(reactive_icon(
                    move || if opened.get() { Icon::ChevronUp } else { Icon::ChevronDown },
                    16.,
                    || MUTED,
                )),
        )
        .on_change(move |value: &Option<SharedString>| {
            let Some(index) = values.iter().position(|&v| Some(v) == value.as_deref()) else {
                return;
            };
            let mut order: Vec<_> = (1..=3)
                .map(|i| (prefs.get() >> (4 * i)) & 15)
                .take_while(|v| *v != 0)
                .collect();
            if index == 0 {
                order.truncate(slot);
            } else {
                order.retain(|v| *v != index as u32);
                if order.len() > slot {
                    order.remove(slot);
                }
                order.insert(slot, index as u32);
            }
            let flags = order
                .iter()
                .enumerate()
                .fold(prefs.get() & !0xfff0, |v, (i, m)| v | (m << (4 * (i + 1))));
            saving.set(host.submit(Command::Preferences, flags, "", [""; 2]));
        })
}

fn time_part(ui: &Ui, hour: bool) -> impl IntoElement + use<> {
    let prefs = ui.prefs;
    let saving = ui.saving;
    let backend = ui.backend.clone();
    let current = move || {
        let minute = prefs.get() >> 16;
        format!("{:02}", if hour { minute / 60 } else { minute % 60 })
    };
    let opened = signal(false);
    let count = if hour { 24 } else { 60 };
    styled_select(8., opened)
        .accessibility_label(if hour { "重连小时" } else { "重连分钟" })
        .disabled(move || saving.get())
        .items(
            (0..count)
                .map(|i| {
                    let value = format!("{i:02}");
                    nsh_base::SelectItem::new(value.clone(), value)
                })
                .collect::<Vec<_>>(),
        )
        .value(move || nsh_base::SelectValue::from(current()))
        .list_class("max-h-56 bg-white p-1 rounded-lg border border-[#d3ddd1]")
        .trigger(
            panel()
                .w(px(72.))
                .h(px(36.))
                .px_3()
                .flex_row()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .border_color(move || rgb(if opened.get() { GREEN } else { LINE }))
                .child(label(current, 14., INK))
                .child(reactive_icon(
                    move || if opened.get() { Icon::ChevronUp } else { Icon::ChevronDown },
                    15.,
                    || MUTED,
                )),
        )
        .on_change(move |value: &Option<SharedString>| {
            let Some(v) = value
                .as_deref()
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|v| *v < count)
            else {
                return;
            };
            let old = prefs.get() >> 16;
            let minute = if hour {
                v * 60 + old % 60
            } else {
                old / 60 * 60 + v
            };
            let flags = (prefs.get() & 0xffff) | (minute << 16);
            saving.set(backend.submit(Command::Preferences, flags, "", [""; 2]));
        })
}

pub(super) fn settings_page(ui: &Ui) -> impl IntoElement + use<> {
    let prefs = ui.prefs;
    let update = ui.update;
    let phase = ui.update_phase;
    let host = ui.backend.clone();
    let mut startup = panel()
        .px_4()
        .pt_1()
        .pb_3()
        .child(option_row(ui, "开机启动", Icon::Power, 1))
        .child(view().h(px(1.)).bg(rgb(LINE)))
        .child(option_row(ui, "静默启动", Icon::Moon, 2))
        .child(view().h(px(1.)).bg(rgb(LINE)));
    for slot in 0..3 {
        let model = ui.clone();
        startup = startup.child(when(
            move || slot == 0 || ((prefs.get() >> (slot * 4)) & 15) != 0,
            move || view().pt_2().child(startup_slot(&model, slot)),
        ));
    }
    scroll().flex_1().child(
        view()
            .gap_4()
            .child(
                view()
                    .gap_2()
                    .child(header(
                        "设置",
                        move || match phase.get() {
                            3 => "下载更新",
                            4 => "正在下载",
                            5 => "安装更新",
                            6 | 7 => "安装中",
                            1 => "检查中",
                            9 => "已更新",
                            _ => "检查更新",
                        },
                        move || !matches!(phase.get(), 1 | 4 | 6 | 7 | 9),
                        move || {
                            host.command(Command::Update);
                        },
                    ))
                    .child(label(move || update.get(), 13., MUTED)),
            )
            .child(
                panel()
                    .px_4()
                    .py_3()
                    .child(option_row(ui, "小窗模式", Icon::AppWindow, 4)),
            )
            .child(
                text("启动方式")
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK))
                    .pt_3(),
            )
            .child(startup)
            .child(
                panel()
                    .px_4()
                    .py_1()
                    .child(option_row(ui, "定时重连", Icon::Clock, 8))
                    .child(view().h(px(1.)).bg(rgb(LINE)))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .px_3()
                            .h(px(60.))
                            .gap_2()
                            .child(view().flex_1().child(label("每天（电脑本地时间）", 14., MUTED)))
                            .child(time_part(ui, true))
                            .child(label(":", 16., INK))
                            .child(time_part(ui, false)),
                    ),
            ),
    )
}

fn log_filters(ui: &Ui) -> impl IntoElement + use<> {
    let filter = ui.filter;
    let search = ui.search;
    let model = ui.clone();
    let generation = signal(0u64);
    let input = nsh_core::element::input()
        .flex_1()
        .min_w(px(0.))
        .h(px(38.))
        .text_size(px(14.))
        .placeholder("搜索记录")
        .value(move || search.get())
        .on_change(move |v: &str| {
            search.set(v.to_string());
            let token = generation.get() + 1;
            generation.set(token);
            let model = model.clone();
            set_timeout(Duration::from_millis(120), move || {
                if generation.get() == token {
                    model.load_logs();
                }
            });
        });
    let available = signal(720f32);
    let narrow = move || available.get() < 550.;
    let mut row = view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .on_layout(move |frame: &nsh_core::Bounds<nsh_core::Points>| {
            available.set(frame.size.width.0)
        })
        .child(
            panel()
                .flex_1()
                .min_w(move || px(if narrow() { available.get() } else { 158. }))
                .flex_row()
                .gap_2()
                .items_center()
                .px_3()
                .child(icon(Icon::Search, 16., MUTED))
                .child(input),
        );
    for (shift, values, width) in [
        (0, &["全部状态", "成功", "提醒", "失败", "其他"][..], 108.),
        (4, &["全部时间", "近一小时", "近一天", "今天", "近一周"][..], 126.),
        (8, &["最新在前", "最早在前", "失败优先"][..], 126.),
    ] {
        let model = ui.clone();
        let current = move || values[((filter.get() >> shift) & 15) as usize];
        let opened = signal(false);
        row = row.child(
            styled_select(9., opened)
                .items(
                    values
                        .iter()
                        .map(|&v| nsh_base::SelectItem::new(v, v))
                        .collect::<Vec<_>>(),
                )
                .value(move || nsh_base::SelectValue::from(current()))
                .accessibility_label(values[0])
                .trigger(
                    panel()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w(move || {
                            px(if narrow() {
                                ((available.get() - 16.) / 3.).floor()
                            } else {
                                width
                            })
                        })
                        .h(px(40.))
                        .px_3()
                        .cursor_pointer()
                        .border_color(move || rgb(if opened.get() { GREEN } else { LINE }))
                        .child(label(current, 14., INK))
                        .child(reactive_icon(
                            move || if opened.get() { Icon::ChevronUp } else { Icon::ChevronDown },
                            15.,
                            || MUTED,
                        )),
                )
                .on_change(move |value: &Option<SharedString>| {
                    if let Some(index) = values.iter().position(|&v| Some(v) == value.as_deref()) {
                        filter.set((filter.get() & !(15 << shift)) | ((index as u32) << shift));
                        model.load_logs();
                    }
                }),
        );
    }
    row
}

fn log_row(logs: Signal<Logs>, at: nsh_core::element::Position) -> impl IntoElement {
    let field = move |extract: fn(&backend::LogRow) -> &str| {
        logs.with(|state| match state {
            Logs::Ready(rows, _) => rows
                .get(at.index())
                .map(|r| extract(r).to_owned())
                .unwrap_or_default(),
            _ => String::new(),
        })
    };
    let tone = move || {
        let level = logs.with(|state| match state {
            Logs::Ready(rows, _) => rows.get(at.index()).map_or(0, |r| r.level),
            _ => 0,
        });
        match level {
            1 => (Icon::ShieldCheck, GREEN, 0xeaf4ed),
            2 => (Icon::ShieldAlert, 0x916414, 0xfff5d9),
            3 => (Icon::CircleX, 0xb04335, 0xffedeb),
            _ => (Icon::Info, MUTED, 0xeff3f0),
        }
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .pr_4()
        .child(
            view()
                .w(px(31.))
                .h(px(31.))
                .rounded(px(11.))
                .items_center()
                .justify_center()
                .bg(move || rgb(tone().2))
                .child(reactive_icon(move || tone().0, 16., move || tone().1)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.))
                .flex_row()
                .items_center()
                .gap_3()
                .py_3()
                .min_h(px(68.))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(
                    view()
                        .flex_1()
                        .gap_1()
                        .child(label(move || field(|r| &r.title), 14., INK))
                        .child(label(move || field(|r| &r.time), 12., MUTED)),
                )
                .child(
                    view()
                        .px_3()
                        .py_1()
                        .rounded(px(14.))
                        .bg(move || rgb(tone().2))
                        .child(
                            text(move || field(|r| &r.label))
                                .text_size(px(12.))
                                .text_color(move || rgb(tone().1)),
                        ),
                ),
        )
}

pub(super) fn logs_page(ui: &Ui) -> impl IntoElement + use<> {
    let refresh = ui.clone();
    let logs = ui.logs;
    let count = move || {
        logs.with(|v| match v {
            Logs::Ready(rows, _) => rows.len(),
            _ => 0,
        })
    };
    view()
        .flex_1()
        .gap_3()
        .child(view().pb_4().child(header("记录", "刷新", true, move || {
            refresh.load_logs()
        })))
        .child(log_filters(ui))
        .child(label(
            move || {
                logs.with(|v| match v {
                    Logs::Ready(rows, total) => format!("{} / {} 条", rows.len(), total),
                    Logs::Loading => "正在读取记录".into(),
                    Logs::Error(message) => message.clone(),
                })
            },
            13.,
            MUTED,
        ))
        .child(
            panel()
                .flex_1()
                .px_4()
                .py_2()
                .relative()
                .child(when(
                    move || {
                        logs.with(|state| matches!(state, Logs::Ready(rows, _) if rows.is_empty()))
                    },
                    || empty_list(Icon::Logs),
                ))
                .child(
                    nsh_core::element::list(count, move |at| log_row(logs, at))
                        .flex_1()
                        .estimated_item_size(px(68.)),
                ),
        )
}
