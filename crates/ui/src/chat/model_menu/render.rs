use super::*;
use crate::{
    components::TextTooltip,
    icons::{IconName, icon, provider_icon},
};
use gpui::{AnyElement, FontWeight, KeyDownEvent, Render, div, uniform_list};

const TAB_WIDTH: f32 = m::SPACE_8 + 2.;
const FULL_STRIP: usize = 8;
const SCROLLED_STRIP: usize = FULL_STRIP - 2;

/// 服务商多时预留两侧翻页按钮。键盘切换分组时保证当前分组可见。
pub(super) fn tab_start(count: usize, start: usize, index: usize) -> usize {
    if count <= FULL_STRIP {
        return 0;
    }
    start
        .min(index)
        .min(count - SCROLLED_STRIP)
        .max((index + 1).saturating_sub(SCROLLED_STRIP))
}

fn mark(id: &str, name: &str, size: f32, cx: &App) -> AnyElement {
    if let Some(logo) = provider_icon(id, px(size), cx.buddy_theme()) {
        logo.into_any_element()
    } else {
        div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size - m::SPACE_1))
            .font_weight(FontWeight(600.))
            .child(
                name.trim()
                    .chars()
                    .next()
                    .unwrap_or('·')
                    .to_uppercase()
                    .to_string(),
            )
            .into_any_element()
    }
}

impl ModelMenu {
    fn tab(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.buddy_theme().colors;
        let group = &self.catalog.groups[index];
        let active = self.group == index;
        let label = group.name().to_owned();
        let glyph = match group {
            Group::All => icon(IconName::ModelGrid, px(m::SPACE_4)).into_any_element(),
            Group::Favorites => icon(
                if active {
                    IconName::FavoriteFilled
                } else {
                    IconName::Favorite
                },
                px(m::SPACE_4),
            )
            .into_any_element(),
            Group::Provider { id, name } => mark(id, name, m::SPACE_5, cx),
        };
        div()
            .id(("model-group", index))
            .flex_none()
            .relative()
            .w(px(TAB_WIDTH))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .group("model-tab")
            .cursor_pointer()
            .text_color(if active {
                c.buddy_primary
            } else {
                c.text_muted
            })
            .child(
                div()
                    .size(px(m::SPACE_8))
                    .rounded(px(m::RADIUS_MD))
                    .flex()
                    .items_center()
                    .justify_center()
                    .group_hover("model-tab", |s| {
                        s.bg(c.bg_sunken).text_color(c.buddy_primary)
                    })
                    .child(glyph),
            )
            .when(active, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .w(px(m::SPACE_5))
                        .h(px(2.))
                        .rounded_full()
                        .bg(c.buddy_primary),
                )
            })
            .tooltip(move |_, cx| TextTooltip::view(label.clone(), cx))
            .on_click(cx.listener(move |this, _, window, cx| this.choose_group(index, window, cx)))
    }

    fn more_tabs(&self, next: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.buddy_theme().colors;
        let last = self.catalog.groups.len().saturating_sub(SCROLLED_STRIP);
        let start = if next {
            (self.tab_start + SCROLLED_STRIP).min(last)
        } else {
            self.tab_start.saturating_sub(SCROLLED_STRIP)
        };
        div()
            .id(if next { "next-groups" } else { "prev-groups" })
            .size(px(m::SPACE_6))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m::RADIUS_SM))
            .text_color(c.text_tertiary)
            .when(start != self.tab_start, |d| {
                d.cursor_pointer()
                    .text_color(c.text_primary)
                    .hover(|s| s.bg(c.bg_sunken))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab_start = start;
                        cx.notify();
                    }))
            })
            .child(
                icon(IconName::ChevronRight, px(m::FONT_SIZE_MD)).when(!next, |i| {
                    i.with_transformation(gpui::Transformation::rotate(gpui::radians(
                        std::f32::consts::PI,
                    )))
                }),
            )
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.buddy_theme().colors;
        let count = self.catalog.groups.len();
        let overflow = count > FULL_STRIP;
        let end = if overflow {
            self.tab_start + SCROLLED_STRIP
        } else {
            count
        };
        div()
            .w_full()
            .flex_none()
            .h(px(TAB_HEIGHT))
            .px(px(m::SPACE_2))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c.border_subtle)
            .when(overflow, |d| d.child(self.more_tabs(false, cx)))
            .children((self.tab_start..end).map(|i| self.tab(i, cx)))
            .when(overflow, |d| d.child(self.more_tabs(true, cx)))
            .child(div().flex_1())
            .child(
                div()
                    .id("manage-models")
                    .size(px(m::SPACE_8))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m::RADIUS_MD))
                    .cursor_pointer()
                    .text_color(c.text_muted)
                    .when(self.cursor == Some(self.visible.len()), |d| {
                        d.bg(c.primary_tint_soft).text_color(c.buddy_primary)
                    })
                    .hover(|s| s.bg(c.bg_sunken).text_color(c.text_primary))
                    .child(icon(IconName::Settings, px(m::SPACE_4)))
                    .tooltip(|_, cx| TextTooltip::view("管理服务商", cx))
                    .on_click(cx.listener(|this, _, window, cx| this.manage(window, cx))),
            )
    }

    fn search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.buddy_theme().colors;
        let has_text = !self.search.read(cx).text().is_empty();
        div()
            .flex()
            .items_center()
            .gap(px(m::SPACE_2))
            .flex_none()
            .w_full()
            .h(px(SEARCH_HEIGHT))
            .pl(px(m::SPACE_4))
            .pr(px(m::SPACE_2))
            .border_b_1()
            .border_color(c.border_subtle)
            .text_color(c.text_tertiary)
            .child(icon(IconName::Search, px(m::FONT_SIZE_MD)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.search.clone()),
            )
            .when(self.favorite_error, |d| {
                d.child(
                    div()
                        .text_size(px(m::FONT_SIZE_XS))
                        .text_color(c.state_error)
                        .child("收藏保存失败，请重试"),
                )
            })
            .when(has_text, |d| {
                d.child(
                    div()
                        .id("clear-model-search")
                        .size(px(m::SPACE_6))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c.bg_sunken).text_color(c.text_primary))
                        .child(icon(IconName::Close, px(m::FONT_SIZE_BASE)))
                        .tooltip(|_, cx| TextTooltip::view("清空搜索", cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search.update(cx, |field, cx| field.set_text("", cx));
                            window.focus(&this.search.focus_handle(cx), cx);
                        })),
                )
            })
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = &self.catalog.rows[self.visible[index]];
        let c = cx.buddy_theme().colors;
        let selected = row.id == self.highlighted();
        let current = self.cursor == Some(index);
        let starred = self.catalog.favorites.contains(&row.id);
        let tip = if row.detail.is_empty() {
            row.name.clone()
        } else {
            format!("{}\n{}", row.name, row.detail)
        };
        let select_id = row.id.clone();
        let favorite_id = row.id.clone();
        let favorite_tip = if starred {
            "取消收藏"
        } else {
            "收藏模型"
        };
        let shortcut = if cfg!(target_os = "macos") {
            "⌘D"
        } else {
            "Ctrl+D"
        };
        div()
            .id(format!("model-row-{}", row.id))
            .group("model-row")
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .rounded(px(m::RADIUS_SM))
            .when(current, |d| d.bg(c.primary_tint_soft))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.cursor != Some(index) {
                    this.cursor = Some(index);
                    cx.notify();
                }
            }))
            // 收藏按钮和选择区域是相邻的命中区域，点星标不会切换模型。
            .child(
                div()
                    .id("select-model")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(m::SPACE_2))
                    .pl(px(m::SPACE_3))
                    .cursor_pointer()
                    .text_color(if selected {
                        c.buddy_primary
                    } else {
                        c.text_muted
                    })
                    .child(mark(&row.provider_id, &row.provider_name, m::SPACE_4, cx))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(m::SPACE_2))
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_none()
                                    .max_w_full()
                                    .truncate()
                                    .text_size(px(m::FONT_SIZE_BASE))
                                    .text_color(if selected {
                                        c.buddy_primary
                                    } else {
                                        c.text_primary
                                    })
                                    .font_weight(FontWeight(if selected { 600. } else { 500. }))
                                    .child(row.name.clone()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(m::FONT_SIZE_SM))
                                    .text_color(c.text_tertiary)
                                    .child(row.provider_name.clone()),
                            ),
                    )
                    .when(selected, |d| {
                        d.child(icon(IconName::Check, px(m::FONT_SIZE_MD)))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select(select_id.clone(), window, cx)
                    }))
                    .tooltip(move |_, cx| TextTooltip::view(tip.clone(), cx)),
            )
            .child(
                div()
                    .id("star-model")
                    .size(px(m::SPACE_8))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(if starred {
                        c.buddy_primary
                    } else {
                        c.text_tertiary
                    })
                    .when(!starred && !current, |d| {
                        d.opacity(0.).group_hover("model-row", |s| s.opacity(1.))
                    })
                    .hover(|s| s.text_color(c.buddy_primary))
                    .child(icon(
                        if starred {
                            IconName::FavoriteFilled
                        } else {
                            IconName::Favorite
                        },
                        px(m::FONT_SIZE_MD),
                    ))
                    .tooltip(move |_, cx| {
                        TextTooltip::view(format!("{favorite_tip}  {shortcut}"), cx)
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.favorite(favorite_id.clone(), cx)),
                    ),
            )
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.visible.is_empty() {
            let msg = if self.catalog.rows.is_empty() {
                "请先添加服务商"
            } else if self.catalog.groups[self.group] == Group::Favorites
                && self.catalog.favorites.is_empty()
            {
                "点击模型右侧的星标即可收藏"
            } else {
                "没有匹配的模型"
            };
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.buddy_theme().colors.text_muted)
                .text_size(px(m::FONT_SIZE_SM))
                .child(msg)
                .into_any_element();
        }
        uniform_list(
            "model-menu",
            self.visible.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .w_full()
        .min_h_0()
        .flex_1()
        .into_any_element()
    }
}

impl Render for ModelMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.buddy_theme().colors;
        div()
            .id("model-menu-root")
            .capture_action(cx.listener(|this, _: &crate::text_area::Up, _, cx| {
                if !this.search.read(cx).is_composing() {
                    this.step(false, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &crate::text_area::Down, _, cx| {
                if !this.search.read(cx).is_composing() {
                    this.step(true, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(
                cx.listener(|this, _: &crate::text_area::Submit, window, cx| {
                    if !this.search.read(cx).is_composing() {
                        this.accept(window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.search.read(cx).is_composing() {
                    return;
                }
                let mods = event.keystroke.modifiers;
                let command = if cfg!(target_os = "macos") {
                    mods.platform
                } else {
                    mods.control
                };
                match event.keystroke.key.as_str() {
                    "escape" => this.finish_key_action(None, window, cx),
                    "tab" if !command && !mods.alt => {
                        let n = this.catalog.groups.len();
                        let next = (this.group + if mods.shift { n - 1 } else { 1 }) % n;
                        this.choose_group(next, window, cx);
                    }
                    "d" if command && !mods.shift && !mods.alt => {
                        if let Some(id) = this.cursor_id() {
                            this.favorite(id, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(m::RADIUS_LG))
            .border_1()
            .border_color(c.border_default)
            .bg(c.composer_surface)
            .child(self.tabs(cx))
            .child(self.search_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .p(px(m::SPACE_1))
                    .child(self.list(cx)),
            )
    }
}
