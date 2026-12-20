//! 厂商列表固定在左侧，自定义入口始终可见。
use super::{super::panel::AddProviderPanel, action, bounds};
use crate::{
    icons::{IconName, icon},
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use gpui::{Context, FontWeight, div, prelude::*, px};

pub(super) fn sidebar(
    this: &AddProviderPanel,
    compact: bool,
    cx: &mut Context<AddProviderPanel>,
) -> gpui::Div {
    let c = cx.buddy_theme().colors;
    let mut list = div()
        .id("preset-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&this.focus_nav.sidebar);
    let mut empty = true;
    for item in this.filtered_presets(cx) {
        empty = false;
        let id = item.id;
        let selected = this.form.preset.as_deref() == Some(id);
        let configured = this.configured.contains(id);
        let row = action(
            this,
            &format!("preset-{id}"),
            true,
            cx,
            move |this, window, cx| this.choose_preset(id, window, cx),
        )
        .w_full()
        .h(px(if compact {
            m::SPACE_6 + m::SPACE_1
        } else {
            m::SPACE_8 + m::SPACE_1
        }))
        .px(px(m::SPACE_2))
        .mb(px(if compact { 1. } else { 2. }))
        .gap(px(m::SPACE_2))
        .text_size(px(m::FONT_SIZE_BASE))
        .text_color(if selected {
            c.buddy_primary
        } else {
            c.text_primary
        })
        .when(selected, |d| {
            d.bg(c.primary_tint_strong).font_weight(FontWeight(600.))
        })
        .child(
            div()
                .flex_none()
                .size(px(m::SPACE_5))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m::RADIUS_SM))
                .map(|badge| {
                    if let Some(mark) =
                        crate::icons::provider_icon(id, px(m::SPACE_4), cx.buddy_theme())
                    {
                        badge.child(mark)
                    } else {
                        badge
                            .bg(c.bg_elevated)
                            .text_size(px(m::FONT_SIZE_SM))
                            .font_weight(FontWeight(600.))
                            .child(item.letter)
                    }
                }),
        )
        .child(div().flex_1().min_w_0().truncate().child(item.name))
        .when(configured, |d| {
            d.child(icon(IconName::CircleCheck, px(m::FONT_SIZE_SM)))
        })
        .tooltip(move |_, cx| {
            crate::components::TextTooltip::view(
                if configured {
                    format!("{} · 已添加", item.name)
                } else {
                    item.url.to_owned()
                },
                cx,
            )
        });
        list = list.child(row);
    }
    if empty {
        list = list.child(
            div()
                .p(px(m::SPACE_2))
                .text_size(px(m::FONT_SIZE_SM))
                .text_color(c.text_muted)
                .child("没有匹配的预设，可使用下方自定义服务商。"),
        );
    }
    div()
        .flex_none()
        .w(px(208.))
        .h_full()
        .flex()
        .flex_col()
        .bg(c.bg_sunken)
        .border_r_1()
        .border_color(c.border_subtle)
        .p(px(m::SPACE_2))
        .gap(px(m::SPACE_2))
        .child(
            div()
                .flex_none()
                .relative()
                .child(this.provider_search.clone())
                .child(bounds(this, "provider-search")),
        )
        .child(list)
        .child(
            action(this, "custom", true, cx, |this, window, cx| {
                this.choose_preset("custom", window, cx)
            })
            .h(px(m::SPACE_8))
            .w_full()
            .when(this.custom(), |d| d.bg(c.primary_tint_strong))
            .child(icon(IconName::Plus, px(m::FONT_SIZE_MD)))
            .child("自定义服务商"),
        )
}

pub(super) fn compat(this: &AddProviderPanel, cx: &mut Context<AddProviderPanel>) -> gpui::Div {
    let c = cx.buddy_theme().colors;
    let mut section = div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(m::SPACE_2))
        .child(
            div().flex().child(
                action(this, "compat-toggle", true, cx, |this, _, cx| {
                    this.toggle_compat(cx)
                })
                .text_color(c.text_muted)
                .h(px(m::SPACE_5))
                .child(icon(
                    if this.compat_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    px(m::FONT_SIZE_SM),
                ))
                .child("高级兼容设置"),
            ),
        );
    if this.compat_open {
        for (label, select) in [
            ("思考格式", &this.thinking_select),
            ("最大输出字段", &this.max_tokens_select),
        ] {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(c.text_muted)
                    .text_size(px(m::FONT_SIZE_SM))
                    .child(label)
                    .child(select.clone()),
            );
        }
    }
    section.child(bounds(this, "compat"))
}
