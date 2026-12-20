#[path = "helpers.rs"]
mod helpers;
#[path = "row.rs"]
mod row;

use super::{
    ModelListView,
    refresh::{Catalog, State},
};
use crate::{
    icons::{IconName, icon},
    theme_system::{BuddyTheme, tokens::metrics as m},
};
use buddy_engine::models::ProviderConfig;
use gpui::{Context, FocusHandle, Focusable, FontWeight, Window, div, prelude::*, px};

impl ModelListView {
    fn record(&self, id: String) -> impl IntoElement + use<> {
        let bounds = self.bounds();
        gpui::canvas(
            |_, _, _| {},
            move |rect, _, _, _| {
                bounds.borrow_mut().insert(id, rect);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    fn action(
        &self,
        id: String,
        focus: &FocusHandle,
        available: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let c = cx.buddy_theme().colors;
        let handle = focus.clone();
        div()
            .id(id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(m::SPACE_1))
            .h(px(m::SPACE_8))
            .rounded(px(m::RADIUS_MD))
            .text_color(c.buddy_primary)
            .text_size(px(m::FONT_SIZE_SM))
            .when(self.active, |d| {
                d.track_focus(focus)
                    .focus_visible(|s| s.bg(c.primary_tint_strong))
            })
            .when(self.active && !self.saving && available, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(c.primary_tint_soft).text_color(c.buddy_primary))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.active && !this.saving {
                            window.focus(&handle, cx);
                            run(this, window, cx);
                        }
                    }))
            })
            .child(self.record(id))
    }

    fn header(
        &self,
        provider: &ProviderConfig,
        catalog: &Catalog,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let c = cx.buddy_theme().colors;
        let (hint, failed) = match catalog.state {
            State::Idle | State::Loading(_) => ("", false),
            State::Saving => ("同步中…", false),
            State::Updated => ("已同步", false),
            State::Failed(e) => (e, true),
        };
        let busy = matches!(catalog.state, State::Loading(_) | State::Saving);
        let id = provider.id.clone();
        let toggle = self.action(
            format!("provider-{id}"),
            &catalog.toggle,
            true,
            cx,
            move |this, _, cx| {
                if let Some(catalog) = this.catalogs.get_mut(&id) {
                    catalog.expanded = !catalog.expanded;
                    this.sync_models(cx);
                    cx.notify();
                }
            },
        );
        let id = provider.id.clone();
        let refresh = self.action(
            format!("refresh-{id}"),
            &catalog.refresh,
            !busy,
            cx,
            move |this, _, cx| this.refresh(&id, cx),
        );
        div()
            .flex()
            .items_center()
            .gap(px(m::SPACE_2))
            .py(px(m::SPACE_2))
            .border_t_1()
            .border_color(c.border_subtle)
            .child(
                toggle
                    .flex_1()
                    .min_w_0()
                    .h(px(m::SPACE_10))
                    .gap(px(m::SPACE_2))
                    .px(px(m::SPACE_1))
                    .child(icon(
                        if catalog.expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        px(m::FONT_SIZE_MD),
                    ))
                    .child(
                        div()
                            .flex_none()
                            .size(px(m::SPACE_6))
                            .flex()
                            .items_center()
                            .justify_center()
                            .map(|badge| {
                                if let Some(mark) = crate::icons::provider_icon(
                                    &provider.id,
                                    px(m::SPACE_5),
                                    cx.buddy_theme(),
                                ) {
                                    badge.child(mark)
                                } else {
                                    badge
                                        .rounded(px(m::RADIUS_SM))
                                        .bg(c.primary_tint_soft)
                                        .text_color(c.buddy_primary)
                                        .font_weight(FontWeight(600.))
                                        .child(
                                            provider
                                                .name
                                                .chars()
                                                .next()
                                                .unwrap_or('•')
                                                .to_uppercase()
                                                .to_string(),
                                        )
                                }
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(m::FONT_SIZE_BASE))
                            .font_weight(FontWeight(600.))
                            .text_color(c.text_primary)
                            .child(provider.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c.text_muted)
                            .child(format!("{} 个模型", catalog.page.total)),
                    ),
            )
            .when(!hint.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(m::FONT_SIZE_XS))
                        .text_color(if failed { c.state_error } else { c.text_muted })
                        .child(hint),
                )
            })
            .child(
                refresh
                    .flex_none()
                    .px(px(m::SPACE_2))
                    .child(icon(IconName::RefreshCw, px(m::FONT_SIZE_SM)))
                    .child(if busy { "刷新中…" } else { "刷新模型" }),
            )
    }

    fn toolbar(&self, id: &str, catalog: &Catalog, cx: &mut Context<Self>) -> gpui::Div {
        let c = cx.buddy_theme().colors;
        let page = &catalog.page;
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(m::SPACE_2))
            .pb(px(m::SPACE_2))
            .text_size(px(m::FONT_SIZE_SM))
            .text_color(c.text_muted);
        if let Some(filter) = &catalog.filter {
            bar = bar.child(
                div()
                    .flex_1()
                    .relative()
                    .min_w_0()
                    .child(filter.field.clone())
                    .child(self.record(format!("filter-{id}"))),
            );
            if filter.has_text(cx) {
                let field = filter.field.clone();
                bar = bar.child(format!("{} 个匹配", page.matched)).child(
                    self.action(
                        format!("clear-{id}"),
                        &filter.clear,
                        true,
                        cx,
                        move |_, window, cx| {
                            window.focus(&field.focus_handle(cx), cx);
                            field.update(cx, |field, cx| field.set_text("", cx));
                        },
                    )
                    .px(px(m::SPACE_2))
                    .child("清空"),
                );
            }
        }
        if page.pages() > 1 {
            let button = |next: bool, cx: &mut Context<Self>| {
                let (key, handle, available, label) = if next {
                    ("next", &catalog.next, page.has_next(), "下一页")
                } else {
                    ("prev", &catalog.previous, page.index > 0, "上一页")
                };
                let provider = id.to_owned();
                self.action(
                    format!("{key}-{id}"),
                    handle,
                    available,
                    cx,
                    move |this, _, cx| {
                        if let Some(catalog) = this.catalogs.get_mut(&provider) {
                            let index = catalog.page.index;
                            catalog.page.index = if next {
                                index + 1
                            } else {
                                index.saturating_sub(1)
                            };
                            this.sync_models(cx);
                            cx.notify();
                        }
                    },
                )
                .px(px(m::SPACE_2))
                .when(!available, |d| d.text_color(c.text_tertiary))
                .child(label)
            };
            bar = bar
                .child(button(false, cx))
                .child(format!("{} / {}", page.index + 1, page.pages()))
                .child(button(true, cx));
        }
        bar
    }

    pub(super) fn render_list(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let c = cx.buddy_theme().colors;
        self.bounds.borrow_mut().clear();
        let mut list = div().id("settings-providers").w_full().flex().flex_col();
        for provider in &self.config.providers {
            let catalog = &self.catalogs[&provider.id];
            list = list.child(self.header(provider, catalog, cx));
            if !catalog.expanded {
                continue;
            }
            let mut table = div()
                .flex()
                .flex_col()
                .pl(px(m::SPACE_6))
                .pb(px(m::SPACE_2));
            if catalog.filter.is_some() {
                table = table.child(self.toolbar(&provider.id, catalog, cx));
            }
            if catalog.page.rows.is_empty() {
                table = table.child(
                    div()
                        .py(px(m::SPACE_3))
                        .text_color(c.text_muted)
                        .text_size(px(m::FONT_SIZE_SM))
                        .child(if catalog.page.total == 0 {
                            "暂无模型，可点击右侧「刷新模型」"
                        } else {
                            "没有匹配的模型"
                        }),
                );
            }
            for &index in &catalog.page.rows {
                table = table.child(row::render_row(
                    self,
                    &self.config.models[index],
                    provider.provider_type == "openai_compatible",
                    cx,
                ));
            }
            list = list.child(table);
        }
        if let Some(error) = self.error.clone() {
            list = list.child(
                div()
                    .text_color(c.state_error)
                    .text_size(px(m::FONT_SIZE_SM))
                    .child(error),
            );
        }
        list
    }
}
