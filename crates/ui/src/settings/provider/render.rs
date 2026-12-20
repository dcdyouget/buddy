//! 固定标题、服务商侧栏和底部操作，连接表单可独立滚动。

use super::panel::{AddProviderPanel, ProviderEvent};
use crate::{
    chat::drag,
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use gpui::{
    App, Context, Focusable, FontWeight, KeyDownEvent, Render, Window, canvas, div, prelude::*, px,
};

mod fields;
mod layout;
mod presets;

fn bounds<S: Into<String>>(this: &AddProviderPanel, id: S) -> impl IntoElement + use<S> {
    let id = id.into();
    let map = this.bounds.clone();
    canvas(
        |_, _, _| {},
        move |rect, _, _, _| {
            map.borrow_mut().insert(id, rect);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn action(
    this: &AddProviderPanel,
    id: &str,
    enabled: bool,
    cx: &mut Context<AddProviderPanel>,
    run: impl Fn(&mut AddProviderPanel, &mut Window, &mut Context<AddProviderPanel>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let c = cx.buddy_theme().colors;
    let primary = id == "add";
    let highlight = if primary {
        c.buddy_primary_600
    } else {
        c.primary_tint_soft
    };
    let handle = this.focus_handle(id).expect("registered provider control");
    div()
        .id(id.to_owned())
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(m::SPACE_1))
        .rounded(px(m::RADIUS_MD))
        .text_color(c.buddy_primary)
        .text_size(px(m::FONT_SIZE_SM))
        .font_weight(FontWeight(500.))
        .when(this.active, |d| {
            d.track_focus(&handle).focus_visible(|s| {
                s.bg(if primary {
                    c.buddy_primary_600
                } else {
                    c.primary_tint_strong
                })
            })
        })
        .when(primary, |d| {
            if enabled {
                d.bg(c.buddy_primary).text_color(c.text_on_primary)
            } else {
                d.bg(c.primary_tint_soft).text_color(c.text_muted)
            }
        })
        .when(!primary && (!enabled || this.saving), |d| d.opacity(0.6))
        .when(this.active && !this.saving && enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(highlight))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.active && !this.saving {
                        window.focus(&handle, cx);
                        run(this, window, cx);
                    }
                }))
        })
        .child(bounds(this, id))
}

fn footer(this: &AddProviderPanel, cx: &mut Context<AddProviderPanel>) -> gpui::Div {
    let c = cx.buddy_theme().colors;
    let ready = this.form.ready();
    let label = if this.saving {
        "保存中…"
    } else if this.form.busy == super::Busy::Fetch {
        "连接中…"
    } else if this.updating() {
        "更新服务商"
    } else {
        "添加服务商"
    };
    let status = if this.using_manual_id(cx) {
        "将使用指定的模型 ID"
    } else if this.form.busy == super::Busy::Fetch {
        "正在同步服务商的全部模型…"
    } else if this.updating() {
        "将更新连接并同步全部模型"
    } else {
        "添加后，可在对话中直接切换全部模型"
    };
    div()
        .flex_none()
        .h(px(m::SPACE_12 + m::SPACE_2))
        .px(px(m::SPACE_4))
        .flex()
        .items_center()
        .gap(px(m::SPACE_2))
        .border_t_1()
        .border_color(c.border_subtle)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(m::FONT_SIZE_SM))
                .text_color(c.text_muted)
                .child(status),
        )
        .child(
            action(this, "cancel", true, cx, |_, _, cx| {
                cx.emit(ProviderEvent::Back)
            })
            .h(px(m::SPACE_8))
            .px(px(m::SPACE_3))
            .text_color(c.text_primary)
            .child("取消"),
        )
        .child(
            action(this, "add", ready, cx, |this, _, cx| this.submit(cx))
                .h(px(m::SPACE_8))
                .px(px(m::SPACE_4))
                .child(label),
        )
}

impl Render for AddProviderPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.active && self.take_focus_pending() {
            window.focus(&self.provider_search.focus_handle(cx), cx);
        }
        self.bounds.borrow_mut().clear();
        let compact = window.viewport_size().height < px(600.);
        let c = cx.buddy_theme().colors;
        div()
            .id("provider-panel")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(c.bg_surface)
            .text_color(c.text_primary)
            .when(self.active, |d| {
                d.occlude()
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.key == "tab" {
                            this.focus_next(window, cx, key.modifiers.shift);
                            cx.notify();
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(
                        |this, _: &crate::text_area::Submit, window, cx| {
                            if !this.composing(window, cx) && this.input_enter(window, cx) {
                                cx.stop_propagation();
                            }
                        },
                    ))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" && !this.saving {
                            cx.emit(ProviderEvent::Back);
                            cx.stop_propagation();
                        }
                    }))
            })
            .child(
                drag::region_if(&self.drag_source, self.active)
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(m::SPACE_2)),
            )
            .child(layout::header(self, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(presets::sidebar(self, compact, cx))
                    .child(layout::content(self, compact, cx)),
            )
            .child(footer(self, cx))
    }
}

impl AddProviderPanel {
    fn composing(&self, window: &Window, cx: &App) -> bool {
        [
            &self.provider_search,
            &self.url_field,
            &self.name_field,
            &self.key_field,
            &self.manual_id,
        ]
        .iter()
        .any(|field| {
            field.focus_handle(cx).is_focused(window)
                && field.read(cx).input().read(cx).is_composing()
        })
    }
}
