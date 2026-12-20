//! 连接参数与凭据。密钥只在主动获取模型、测速或保存时使用。
use super::{super::panel::AddProviderPanel, action, bounds};
use crate::{
    icons::{IconName, icon},
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use gpui::{Context, FontWeight, div, prelude::*, px};

pub(super) fn label(title: &'static str, cx: &Context<AddProviderPanel>) -> gpui::Div {
    div()
        .text_color(cx.buddy_theme().colors.text_primary)
        .text_size(px(m::FONT_SIZE_BASE))
        .font_weight(FontWeight(500.))
        .child(title)
}

pub(super) fn field(
    this: &AddProviderPanel,
    id: &'static str,
    title: &'static str,
    input: impl IntoElement,
    cx: &Context<AddProviderPanel>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(m::SPACE_1))
        .child(label(title, cx))
        .child(div().child(input))
        .child(bounds(this, id))
}

pub(super) fn key_row(this: &AddProviderPanel, cx: &mut Context<AddProviderPanel>) -> gpui::Div {
    let c = cx.buddy_theme().colors;
    let show = this.form.show_key;
    div()
        .flex_none()
        .relative()
        .flex()
        .flex_col()
        .gap(px(m::SPACE_1))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(label("API Key", cx))
                .when_some(this.key_url(), |d, url| {
                    d.child(
                        action(this, "get-key", true, cx, move |_, _, cx| cx.open_url(url))
                            .child("获取密钥")
                            .child(icon(IconName::ExternalLink, px(m::FONT_SIZE_XS))),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(m::SPACE_1))
                .child(div().min_w_0().flex_1().child(this.key_field.clone()))
                .child(
                    action(this, "show-key", true, cx, |this, _, cx| {
                        this.toggle_key_visibility(cx)
                    })
                    .size(px(m::SPACE_8))
                    .text_color(c.text_muted)
                    .child(icon(
                        if show {
                            IconName::EyeOff
                        } else {
                            IconName::Eye
                        },
                        px(m::FONT_SIZE_LG),
                    ))
                    .tooltip(move |_, cx| {
                        crate::components::TextTooltip::view(
                            if show { "隐藏密钥" } else { "显示密钥" },
                            cx,
                        )
                    }),
                ),
        )
        .child(bounds(this, "key"))
}
