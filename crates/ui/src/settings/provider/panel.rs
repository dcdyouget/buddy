//! 添加 Provider 面板实体：事件、输入同步与 engine 请求桥接。

use super::focus::ProviderFocus;
use crate::chat::drag::DragSource;
use crate::settings::provider_form::{Busy, ProviderForm, ProviderSubmission};
use crate::settings::{controls::SettingsField, select::SettingsSelect};

use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Subscription,
};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// 添加 Provider 面板向 SettingsView 发出的事件。
#[derive(Clone, Debug)]
pub enum ProviderEvent {
    /// 返回设置页。
    Back,
    /// 提交完整配置快照；保存由 Router 负责。
    Submit(ProviderSubmission),
}

impl EventEmitter<ProviderEvent> for AddProviderPanel {}

/// v1 AddProviderPanel 的 GPUI 实体。
pub struct AddProviderPanel {
    pub(super) form: ProviderForm,
    pub(super) active: bool,
    pub(super) saving: bool,
    pub(super) focus: FocusHandle,
    pub(super) focus_nav: ProviderFocus,
    pub(super) provider_search: Entity<SettingsField>,
    pub(super) manual_id: Entity<SettingsField>,
    pub(super) name_field: Entity<SettingsField>,
    pub(super) configured: std::collections::BTreeSet<String>,
    pub(super) edit_url: bool,
    pub(super) url_field: Entity<SettingsField>,
    pub(super) key_field: Entity<SettingsField>,
    pub(super) protocol: Entity<SettingsSelect>,
    pub(super) thinking_select: Entity<SettingsSelect>,
    pub(super) max_tokens_select: Entity<SettingsSelect>,
    pub(super) compat_open: bool,
    pub(super) subscriptions: Vec<Subscription>,
    pub(super) bounds: Rc<RefCell<BTreeMap<String, Bounds<Pixels>>>>,
    pub(super) drag_source: DragSource,
}

impl Focusable for AddProviderPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AddProviderPanel {
    pub(crate) fn set_configured(&mut self, providers: &[buddy_engine::models::ProviderConfig]) {
        self.configured = providers.iter().map(|p| p.id.clone()).collect();
    }

    pub(super) fn updating(&self) -> bool {
        self.form
            .preset
            .as_ref()
            .is_some_and(|p| self.configured.contains(p))
    }

    pub(super) fn custom(&self) -> bool {
        self.form.preset.as_deref() == Some("custom")
    }

    /// 每次打开优先展示尚未连接的服务商，旧请求失效。
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        let next_revision = self.form.revision.wrapping_add(1).max(1);
        self.form = ProviderForm::new();
        self.form.revision = next_revision;
        self.provider_search
            .update(cx, |field, cx| field.set_text("", cx));
        self.focus_nav.reset();
        self.saving = false;
        self.url_field.update(cx, |field, cx| {
            field.set_text("", cx);
            field.set_masked(false, cx);
        });
        self.key_field.update(cx, |field, cx| {
            field.set_text("", cx);
            field.set_masked(true, cx);
        });
        self.protocol
            .update(cx, |select, cx| select.set_selected(0, cx));
        self.thinking_select
            .update(cx, |select, cx| select.set_selected(0, cx));
        self.max_tokens_select
            .update(cx, |select, cx| select.set_selected(0, cx));
        let initial = crate::settings::provider_presets::visible_presets()
            .find(|p| !self.configured.contains(p.id))
            .map_or("custom", |p| p.id);
        self.select_preset(initial, cx);
    }

    /// 设置覆盖层是否接收输入；退出时仍保留绘制。
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if active && !self.active {
            self.focus_nav.reset();
        }
        if !active && self.form.busy == Busy::Fetch {
            self.form.revision = self.form.revision.wrapping_add(1);
            self.form.busy = Busy::Idle;
        }
        self.active = active;
        let enabled = active && !self.saving;
        for field in [&self.provider_search, &self.manual_id, &self.name_field] {
            field.update(cx, |field, cx| field.set_active(enabled, cx));
        }
        self.url_field.update(cx, |field, cx| {
            field.set_active(enabled, cx);
            field.set_masked(false, cx);
        });
        let show_key = self.form.show_key;
        self.key_field.update(cx, |field, cx| {
            field.set_active(enabled, cx);
            field.set_masked(!show_key, cx);
        });
        self.protocol
            .update(cx, |select, cx| select.set_active(enabled, cx));
        self.thinking_select
            .update(cx, |select, cx| select.set_active(enabled, cx));
        self.max_tokens_select
            .update(cx, |select, cx| select.set_active(enabled, cx));
        cx.notify();
    }

    /// Router 开始或结束保存。
    pub fn set_saving(&mut self, saving: bool, cx: &mut Context<Self>) {
        self.saving = saving;
        self.form.busy = if saving { Busy::Save } else { Busy::Idle };
        self.set_active(self.active, cx);
    }

    /// 保存失败时回到可编辑状态并保留 draft。
    pub fn save_failed(&mut self, error: String, cx: &mut Context<Self>) {
        self.form.receive_save(Err(error));
        self.set_saving(false, cx);
    }

    /// 当前表单只读快照。
    pub fn form(&self) -> &ProviderForm {
        &self.form
    }
    /// URL 字段实体（自测与外层焦点编排使用）。
    pub fn url_field(&self) -> Entity<SettingsField> {
        self.url_field.clone()
    }
    /// Key 字段实体（自测与外层焦点编排使用）。
    pub fn key_field(&self) -> Entity<SettingsField> {
        self.key_field.clone()
    }
    /// 稳定控件的上一帧真实 bounds。
    pub fn control_bounds(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.bounds.borrow().get(id).copied()
    }

    /// 选择预设并同步 draft 字段。
    pub fn select_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.form.preset.as_deref() == Some(id) {
            return;
        }
        self.form.select_preset(id);
        self.compat_open = false;
        self.edit_url = false;
        self.focus_nav.scroll.set_offset(gpui::Point::default());
        for field in [&self.name_field, &self.manual_id] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        if self.form.key.is_empty() {
            self.key_field.update(cx, |field, cx| {
                field.set_text("", cx);
                field.set_masked(!self.form.show_key, cx);
            });
        }
        let index = usize::from(self.form.protocol == "anthropic");
        self.protocol
            .update(cx, |select, cx| select.set_selected(index, cx));
        let url = self.form.url.clone();
        self.url_field
            .update(cx, |field, cx| field.set_text(&url, cx));
        self.sync_compat_selects(cx);
        cx.notify();
    }

    pub(super) fn key_url(&self) -> Option<&'static str> {
        self.form
            .preset
            .as_deref()
            .and_then(crate::settings::provider_presets::key_url)
    }

    pub(super) fn choose_preset(
        &mut self,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active || self.saving {
            return;
        }
        self.select_preset(id, cx);
        if id == "custom" {
            self.provider_search
                .update(cx, |field, cx| field.set_text("", cx));
        }
        let (field, target) = if id == "custom" {
            (&self.url_field, "url")
        } else {
            (&self.key_field, "key")
        };
        let handle = field.focus_handle(cx);
        window.focus(&handle, cx);
        // 自定义协议控件会改变字段位置，等布局完成后再滚动。
        cx.on_next_frame(window, move |this, window, cx| {
            if this.active && handle.is_focused(window) {
                this.focus_nav.scroll_to(target, this);
                cx.notify();
            }
        });
    }

    /// 显示或隐藏 API Key。
    pub fn toggle_key_visibility(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.saving {
            return;
        }
        self.form.show_key = !self.form.show_key;
        self.key_field
            .update(cx, |field, cx| field.set_masked(!self.form.show_key, cx));
        cx.notify();
    }

    /// 展开或收起 Compat 区域。
    pub fn toggle_compat(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.saving {
            return;
        }
        self.compat_open = !self.compat_open;
        cx.notify();
    }

    /// 下次绘制时将焦点放在服务商搜索框。
    pub(super) fn take_focus_pending(&mut self) -> bool {
        self.focus_nav.take_pending()
    }

    /// 按可见控件顺序循环焦点；方向由 Shift+Tab 决定。
    pub(super) fn focus_next(&self, window: &mut gpui::Window, cx: &mut gpui::App, reverse: bool) {
        self.focus_nav.focus_next(self, window, cx, reverse);
    }

    pub(super) fn filtered_presets(
        &self,
        cx: &App,
    ) -> impl Iterator<Item = &'static crate::settings::provider_presets::ProviderPreset> + use<>
    {
        crate::settings::provider_presets::matching_presets(&self.provider_search.read(cx).text(cx))
    }

    pub(super) fn input_enter(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.saving {
            return false;
        }
        if self.provider_search.focus_handle(cx).is_focused(window) {
            let id = if self.provider_search.read(cx).text(cx).trim().is_empty() {
                self.form
                    .preset
                    .clone()
                    .unwrap_or_else(|| "custom".to_owned())
            } else {
                self.filtered_presets(cx)
                    .next()
                    .map_or("custom", |item| item.id)
                    .to_owned()
            };
            self.choose_preset(&id, window, cx);
        } else if self.name_field.focus_handle(cx).is_focused(window) {
            window.focus(&self.url_field.focus_handle(cx), cx);
        } else if self.url_field.focus_handle(cx).is_focused(window) {
            window.focus(&self.key_field.focus_handle(cx), cx);
        } else if self.key_field.focus_handle(cx).is_focused(window)
            || self.manual_id.focus_handle(cx).is_focused(window)
        {
            self.submit(cx);
        } else {
            return false;
        }
        true
    }

    /// 稳定焦点句柄，供 provider 各渲染模块给控件绑定 track_focus。
    pub(super) fn focus_handle(&self, id: &str) -> Option<FocusHandle> {
        self.focus_nav.handle(id)
    }
}
