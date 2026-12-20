//! 服务商目录和连接表单各自滚动，共用一条与可见控件顺序相同的 Tab 路径。
use super::panel::AddProviderPanel;
use crate::settings::provider_presets::visible_presets;
use gpui::{App, Context, FocusHandle, Focusable, ScrollHandle, Window, px};
use std::collections::BTreeMap;

pub(super) struct ProviderFocus {
    controls: BTreeMap<String, FocusHandle>,
    pub scroll: ScrollHandle,
    pub sidebar: ScrollHandle,
    pending: bool,
}

impl ProviderFocus {
    pub(super) fn new(cx: &mut Context<AddProviderPanel>) -> Self {
        let ids = [
            "back",
            "custom",
            "show-key",
            "get-key",
            "compat-toggle",
            "cancel",
            "add",
            "edit-url",
        ];
        let controls = ids
            .into_iter()
            .map(str::to_owned)
            .chain(visible_presets().map(|p| format!("preset-{}", p.id)))
            .map(|id| (id, cx.focus_handle()))
            .collect();
        Self {
            controls,
            scroll: ScrollHandle::new(),
            sidebar: ScrollHandle::new(),
            pending: true,
        }
    }

    pub(super) fn reset(&mut self) {
        self.pending = true;
        self.scroll.set_offset(gpui::Point::default());
        self.sidebar.set_offset(gpui::Point::default());
    }

    pub(super) fn take_pending(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }

    pub(super) fn handle(&self, id: &str) -> Option<FocusHandle> {
        self.controls.get(id).cloned()
    }

    fn order(&self, panel: &AddProviderPanel, cx: &App) -> Vec<(String, FocusHandle)> {
        let mut order = Vec::new();
        let mut push = |id: &str, handle: Option<FocusHandle>| {
            if let Some(handle) = handle.or_else(|| self.handle(id)) {
                order.push((id.to_owned(), handle));
            }
        };
        push("back", None);
        push(
            "provider-search",
            Some(panel.provider_search.focus_handle(cx)),
        );
        for preset in panel.filtered_presets(cx) {
            push(&format!("preset-{}", preset.id), None);
        }
        push("custom", None);
        if panel.custom() {
            push("name", Some(panel.name_field.focus_handle(cx)));
            push("protocol", Some(panel.protocol.focus_handle(cx)));
        } else {
            push("edit-url", None);
        }
        if panel.custom() || panel.edit_url {
            push("url", Some(panel.url_field.focus_handle(cx)));
        }
        if panel.custom() && panel.form.protocol == "openai_compatible" {
            push("compat-toggle", None);
            if panel.compat_open {
                push("thinking", Some(panel.thinking_select.focus_handle(cx)));
                push("max-tokens", Some(panel.max_tokens_select.focus_handle(cx)));
            }
        }
        if panel.key_url().is_some() {
            push("get-key", None);
        }
        push("key", Some(panel.key_field.focus_handle(cx)));
        push("show-key", None);
        if panel.form.error.is_some() {
            push("manual-id", Some(panel.manual_id.focus_handle(cx)));
        }
        push("cancel", None);
        if panel.form.ready() {
            push("add", None);
        }
        order
    }

    pub(super) fn focus_next(
        &self,
        panel: &AddProviderPanel,
        window: &mut Window,
        cx: &mut App,
        reverse: bool,
    ) {
        if panel.saving {
            return;
        }
        let order = self.order(panel, cx);
        let current = order
            .iter()
            .position(|(_, handle)| handle.is_focused(window));
        let next = match (current, reverse) {
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
            (None, false) => 0,
            (None, true) => order.len() - 1,
        };
        let (id, handle) = &order[next];
        window.focus(handle, cx);
        self.scroll_to(id, panel);
    }

    pub(super) fn scroll_to(&self, id: &str, panel: &AddProviderPanel) {
        if matches!(id, "back" | "cancel" | "add" | "provider-search" | "custom") {
            return;
        }
        let bounds_id = match id {
            "get-key" | "show-key" => "key",
            "thinking" | "max-tokens" | "compat-toggle" => "compat",
            _ => id,
        };
        let Some(target) = panel.control_bounds(bounds_id) else {
            return;
        };
        let scroll = if id.starts_with("preset-") {
            &self.sidebar
        } else {
            &self.scroll
        };
        let viewport = scroll.bounds();
        if viewport.size.height <= px(0.) {
            return;
        }
        let offset = scroll.offset();
        let mut next = offset;
        if target.top() < viewport.top() {
            next.y += viewport.top() - target.top();
        } else if target.bottom() > viewport.bottom() {
            next.y -= target.bottom() - viewport.bottom();
        }
        next.y = next.y.max(-scroll.max_offset().y).min(px(0.));
        if next != offset {
            scroll.set_offset(next);
        }
    }
}
