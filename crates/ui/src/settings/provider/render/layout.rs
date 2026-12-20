//! 预设只需填写密钥，自定义服务商可配置协议、地址和兼容选项。
use super::{
    super::{ProviderEvent, panel::AddProviderPanel},
    action, fields, presets,
};
use crate::{
    chat::drag,
    icons::{IconName, icon},
    settings::provider_presets::preset,
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use gpui::{Context, Focusable, FontWeight, div, prelude::*, px};

pub(super) fn header(this: &AddProviderPanel, cx: &mut Context<AddProviderPanel>) -> gpui::Div {
    let c = cx.buddy_theme().colors;
    div()
        .flex_none()
        .h(px(m::SPACE_12))
        .px(px(m::SPACE_3))
        .flex()
        .items_center()
        .gap(px(m::SPACE_2))
        .border_b_1()
        .border_color(c.border_subtle)
        .child(
            action(this, "back", true, cx, |_, _, cx| {
                cx.emit(ProviderEvent::Back)
            })
            .size(px(m::SPACE_8))
            .text_color(c.text_muted)
            .child(icon(IconName::ArrowLeft, px(m::FONT_SIZE_LG))),
        )
        .child(
            div()
                .text_size(px(m::FONT_SIZE_LG))
                .font_weight(FontWeight(600.))
                .child("添加服务商"),
        )
        .child(
            drag::region_if(&this.drag_source, this.active)
                .h_full()
                .flex_1(),
        )
}

pub(super) fn content(
    this: &AddProviderPanel,
    compact: bool,
    cx: &mut Context<AddProviderPanel>,
) -> gpui::Stateful<gpui::Div> {
    let c = cx.buddy_theme().colors;
    let preset = this.form.preset.as_deref().and_then(preset);
    let mut form = div()
        .id("provider-content")
        .min_w_0()
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .track_scroll(&this.focus_nav.scroll)
        .flex()
        .flex_col()
        .gap(px(if compact { m::SPACE_2 } else { m::SPACE_3 }))
        .px(px(m::SPACE_5))
        .py(px(if compact { m::SPACE_2 } else { m::SPACE_4 }))
        .when(!compact || !this.custom(), |d| {
            d.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(m::SPACE_2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(m::FONT_SIZE_LG))
                            .font_weight(FontWeight(600.))
                            .child(preset.map_or("自定义服务商", |p| p.name)),
                    )
                    .when(preset.is_some(), |d| {
                        d.child(
                            action(this, "edit-url", true, cx, |this, window, cx| {
                                this.edit_url = !this.edit_url;
                                if this.edit_url {
                                    window.focus(&this.url_field.focus_handle(cx), cx);
                                }
                                cx.notify();
                            })
                            .child(if this.edit_url {
                                "收起地址"
                            } else {
                                "修改地址"
                            }),
                        )
                    }),
            )
        });
    if this.custom() {
        form = form.child(
            div()
                .flex_none()
                .flex()
                .gap(px(m::SPACE_3))
                .child(
                    fields::field(this, "name", "服务商名称", this.name_field.clone(), cx).flex_1(),
                )
                .child(
                    fields::field(this, "protocol", "接口协议", this.protocol.clone(), cx).flex_1(),
                ),
        );
    }
    if this.custom() || this.edit_url {
        form = form.child(
            fields::field(
                this,
                "url",
                "接口地址（Base URL）",
                this.url_field.clone(),
                cx,
            )
            .flex_none(),
        );
        if !this.form.url.trim().is_empty() && !this.form.valid_url() {
            form = form.child(
                div()
                    .text_color(c.state_error)
                    .text_size(px(m::FONT_SIZE_SM))
                    .child("请填写以 http:// 或 https:// 开头的接口地址，不含查询参数。"),
            );
        }
    } else {
        form = form.child(
            div()
                .flex_none()
                .min_w_0()
                .truncate()
                .text_size(px(m::FONT_SIZE_SM))
                .text_color(c.text_muted)
                .child(this.form.url.clone()),
        );
    }
    if this.custom() && this.form.protocol == "openai_compatible" {
        form = form.child(presets::compat(this, cx));
    }
    form.child(fields::key_row(this, cx))
        .when_some(this.form.error.clone(), |d, err| {
            d.child(
                div()
                    .flex_none()
                    .text_color(c.state_error)
                    .text_size(px(m::FONT_SIZE_SM))
                    .child(err),
            )
            .child(
                fields::field(
                    this,
                    "manual-id",
                    "模型 ID（可选）",
                    this.manual_id.clone(),
                    cx,
                )
                .flex_none(),
            )
        })
}
