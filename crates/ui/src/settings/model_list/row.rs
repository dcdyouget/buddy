use super::{
    ModelListView,
    helpers::{check_control, latency},
};
use crate::{
    components::TextTooltip,
    icons::{IconName, icon},
    settings::model_config::ModelEdit,
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use buddy_engine::models::{ModelInfo, raw_model_id};
use gpui::{Context, FontWeight, div, prelude::*, px};

pub(super) fn render_row(
    this: &ModelListView,
    model: &ModelInfo,
    can_generate: bool,
    cx: &mut Context<ModelListView>,
) -> gpui::Stateful<gpui::Div> {
    let c = cx.buddy_theme().colors;
    let id = &model.id;
    let controls = &this.controls[id];
    let selected = *id == this.config.selected_model_id;
    let raw = raw_model_id(model);
    let name = if model.display_name.trim().is_empty() {
        raw
    } else {
        &model.display_name
    };
    let tip = if raw == name {
        name.to_owned()
    } else {
        format!("{name} · {raw}")
    };
    let toggle = |vision: bool, cx: &mut Context<ModelListView>| {
        let (prefix, title, checked, focus) = if vision {
            ("vision", "识图", model.supports_vision, &controls.vision)
        } else {
            (
                "image",
                "生图",
                can_generate && model.supports_image_generation,
                &controls.image,
            )
        };
        let available = vision || can_generate;
        let mid = id.clone();
        let handle = focus.clone();
        check_control(
            &format!("{prefix}-{id}"),
            checked,
            this.active && !this.saving && available,
            m::FONT_SIZE_MD,
            focus.clone(),
            cx.listener(move |this, _, window, cx| {
                if !this.active || this.saving {
                    return;
                }
                window.focus(&handle, cx);
                cx.emit(if vision {
                    ModelEdit::SetVision(mid.clone(), !checked)
                } else {
                    ModelEdit::SetImageGeneration(mid.clone(), !checked)
                });
            }),
            this.bounds(),
            cx,
        )
        .h(px(m::SPACE_8))
        .justify_center()
        .px(px(m::SPACE_1))
        .rounded(px(m::RADIUS_SM))
        .when(available, |d| {
            d.focus_visible(|s| s.bg(c.primary_tint_strong))
                .hover(|s| s.bg(c.primary_tint_soft))
        })
        .when(!available, |d| {
            d.opacity(0.5)
                .tooltip(|_, cx| TextTooltip::view("Anthropic 协议不支持生图", cx))
        })
        .child(title)
    };
    let mid = id.clone();
    let default = this
        .action(
            format!("default-{id}"),
            &controls.default,
            !selected,
            cx,
            move |_, _, cx| {
                cx.emit(ModelEdit::SetDefault(mid.clone()));
            },
        )
        .flex_none()
        .w(px(m::SPACE_8 * 2. + m::SPACE_2))
        .justify_center()
        .when(!selected, |d| d.text_color(c.text_muted))
        .when(selected, |d| {
            d.bg(c.primary_tint_soft)
                .font_weight(FontWeight(500.))
                .child(icon(IconName::Check, px(m::FONT_SIZE_SM)))
        })
        .child(if selected { "默认" } else { "设为默认" });
    div()
        .id(format!("model-row-{id}"))
        .relative()
        .flex()
        .items_center()
        .gap(px(m::SPACE_2))
        .py(px(m::SPACE_1))
        .border_t_1()
        .border_color(c.border_subtle)
        .child(
            div()
                .id(format!("model-name-{id}"))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(m::FONT_SIZE_BASE))
                .font_weight(FontWeight(500.))
                .text_color(if selected {
                    c.buddy_primary
                } else {
                    c.text_primary
                })
                .child(name.to_owned())
                .tooltip(move |_, cx| TextTooltip::view(tip.clone(), cx)),
        )
        .child(latency(model.latency_ms, *c))
        .child(
            div()
                .flex_none()
                .text_size(px(m::FONT_SIZE_XS))
                .text_color(c.text_muted)
                .child("上下文"),
        )
        .child(
            div()
                .relative()
                .flex_none()
                .w(px(m::SPACE_10 * 2.))
                .child(controls.context.clone())
                .child(this.record(format!("context-{id}"))),
        )
        .child(toggle(true, cx))
        .child(toggle(false, cx))
        .child(default)
        .child(this.record(format!("row-{id}")))
}
