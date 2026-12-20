use super::super::ModelListView;
use crate::{
    icons::{IconName, icon},
    theme_system::{
        BuddyTheme,
        tokens::{Palette, metrics as m},
    },
};

use gpui::{Context, Window, div, prelude::*, px};

pub(super) fn latency(value: Option<u32>, c: Palette) -> gpui::Div {
    let Some(value) = value else {
        return div();
    };
    let color = latency_color(value, c);
    div()
        .flex()
        .items_center()
        .gap(px(m::SPACE_1))
        .flex_none()
        .text_size(px(m::FONT_SIZE_XS))
        .text_color(c.text_muted)
        .child(div().size(px(6.)).rounded(px(m::RADIUS_FULL)).bg(color))
        .child(format!("{value}ms"))
}

fn latency_color(value: u32, c: Palette) -> gpui::Rgba {
    if value < 500 {
        c.state_success
    } else if value < 1500 {
        c.state_warning
    } else {
        c.state_error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_boundaries_use_each_theme_state_tokens() {
        for c in [
            crate::theme_system::tokens::LIGHT,
            crate::theme_system::tokens::DARK,
        ] {
            assert_eq!(latency_color(499, c), c.state_success);
            assert_eq!(latency_color(500, c), c.state_warning);
            assert_eq!(latency_color(1499, c), c.state_warning);
            assert_eq!(latency_color(1500, c), c.state_error);
        }
    }
}

/// 聚焦后由 GPUI 将 Enter / 空格统一为点击，避免一次按键切换两次。
pub(super) fn check_control<F>(
    id: &str,
    checked: bool,
    active: bool,
    size: f32,
    focus: gpui::FocusHandle,
    click: F,
    bounds: std::rc::Rc<
        std::cell::RefCell<std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>>>,
    >,
    cx: &mut Context<ModelListView>,
) -> gpui::Stateful<gpui::Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    let c = cx.buddy_theme().colors;
    let id_owned = id.to_owned();
    let mut control = div()
        .id(id.to_owned())
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(m::SPACE_1))
        .text_size(px(m::FONT_SIZE_XS))
        .text_color(c.text_muted)
        .when(active, |d| d.track_focus(&focus).cursor_pointer())
        .when(active, |d| d.on_click(click))
        .child(
            div()
                .size(px(size))
                .rounded(px(m::RADIUS_SM))
                .border_1()
                .border_color(if checked {
                    c.buddy_primary
                } else {
                    c.border_default
                })
                .bg(if checked {
                    c.buddy_primary
                } else {
                    c.bg_sunken
                })
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |d| {
                    d.text_color(c.text_on_primary)
                        .child(icon(IconName::Check, px(m::FONT_SIZE_XS)))
                }),
        );
    control = control.child(
        gpui::canvas(
            |_, _, _| {},
            move |rect, _, _, _| {
                bounds.borrow_mut().insert(id_owned.clone(), rect);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    );
    control
}
