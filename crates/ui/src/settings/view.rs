//! SettingsPage 编排与布局；外观、热键、Provider 和模型由各子实体承接。
//!
//! 设置层始终复用同一个实体；退出绘制不再注册鼠标 / 键盘处理，避免透明层吞掉底层点击。

use super::model_list::ModelListView;
use super::select::{SettingsSelect, SettingsSelectChanged};
use super::{
    panel::SlideMotion,
    provider::{AddProviderPanel, ProviderEvent},
    provider_form::ProviderSubmission,
};
use crate::text_area::SEND_KEYS;
use crate::{
    chat::drag::{self, DragSource},
    icons::{IconName, icon},
    theme_system::{BuddyTheme, tokens::metrics as m},
};

use buddy_engine::models::{AppConfig, Theme, WebSearchBackend};
use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Pixels,
    Render, ScrollHandle, Subscription, Window, canvas, div, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

/// 偏好设置项；保存中 / 失败状态按项回传到对应控件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceKind {
    /// 呼出快捷键。
    Hotkey,
    /// 发送快捷键。
    SendKey,
    /// 浅 / 深外观。
    Theme,
    /// 对话正文字号。
    FontSize,
    /// 网络搜索后端。
    WebSearchBackend,
}

/// 设置页向路由器发出的事件。
#[derive(Clone, Debug)]
pub enum SettingsEvent {
    /// 返回设置前的页面。
    Back,
    /// 完整提交交给 Router 串行保存，成功后才发布内存配置。
    AddProvider(ProviderSubmission),
    /// 已保存模型的编辑交给 Router 串行保存。
    EditModel(crate::settings::model_config::ModelEdit),
    /// 热键仅保存配置，系统注册由窗口外壳处理。
    HotkeyChanged(String),
    /// 对调发送与换行。
    SendKeyChanged(bool),
    /// 保存成功后发布浅 / 深主题。
    ThemeChanged(Theme),
    /// 保存成功后发布对话正文字号（px）。
    FontSizeChanged(u32),
    /// 保存成功后发布网络搜索后端。
    WebSearchBackendChanged(WebSearchBackend),
    /// 新版本已安装到磁盘，由 Router 选择重启时机。
    UpdateReady(buddy_update::Installed),
}

/// 作为原页面上的全尺寸覆盖层，保留底层输入草稿和生成任务。
pub struct SettingsView {
    config: AppConfig,
    back: FocusHandle,
    active: bool,
    focus_pending: bool,
    scroll: ScrollHandle,
    models_first: bool,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    add: FocusHandle,
    add_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    provider: gpui::Entity<AddProviderPanel>,
    model_list: gpui::Entity<ModelListView>,
    send_key: gpui::Entity<SettingsSelect>,
    send_key_saving: bool,
    send_key_error: Option<String>,
    hotkey: gpui::Entity<super::hotkey::HotkeyRecorder>,
    theme: gpui::Entity<super::theme_control::ThemeControl>,
    font_size: gpui::Entity<super::font_size_control::FontSizeControl>,
    web_search: gpui::Entity<super::web_search_control::WebSearchControl>,
    update: gpui::Entity<super::update::UpdateControl>,
    provider_motion: SlideMotion,
    drag_source: DragSource,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.back.clone()
    }
}

impl SettingsView {
    /// 构建设置覆盖层。
    pub fn new(config: AppConfig, cx: &mut Context<Self>) -> Self {
        let provider = cx.new(AddProviderPanel::new);
        let model_list = cx.new(|cx| ModelListView::new(config.clone(), cx));
        let send_key = cx.new(|cx| {
            SettingsSelect::new(
                "send-key",
                SEND_KEYS,
                usize::from(config.send_with_modifier),
                cx,
            )
        });
        let hotkey = cx.new(|cx| super::hotkey::HotkeyRecorder::new(config.hotkey.clone(), cx));
        let theme = cx.new(|cx| super::theme_control::ThemeControl::new(config.theme.clone(), cx));
        let font_size =
            cx.new(|cx| super::font_size_control::FontSizeControl::new(config.font_size, cx));
        let web_search = cx.new(|cx| {
            super::web_search_control::WebSearchControl::new(config.websearch_backend, cx)
        });
        let update = cx.new(super::update::UpdateControl::new);
        let subscriptions = vec![
            cx.subscribe(
                &provider,
                |this, _, event: &ProviderEvent, cx| match event {
                    ProviderEvent::Back => this.close_provider(cx),
                    ProviderEvent::Submit(submission)
                        if this.active && this.provider_motion.interactive() =>
                    {
                        cx.emit(SettingsEvent::AddProvider(submission.clone()));
                    }
                    ProviderEvent::Submit(_) => {}
                },
            ),
            cx.subscribe(
                &model_list,
                |this, _, event: &crate::settings::model_config::ModelEdit, cx| {
                    if matches!(event, super::model_config::ModelEdit::SyncCatalog(_))
                        || (this.active && !this.provider_motion.interactive())
                    {
                        cx.emit(SettingsEvent::EditModel(event.clone()));
                    }
                },
            ),
            cx.subscribe(
                &hotkey,
                |this, _, event: &super::hotkey::HotkeyChanged, cx| {
                    if this.active && !this.provider_motion.interactive() {
                        cx.emit(SettingsEvent::HotkeyChanged(event.0.clone()));
                    }
                },
            ),
            cx.subscribe(
                &theme,
                |this, _, event: &super::theme_control::ThemeChanged, cx| {
                    if this.active && !this.provider_motion.interactive() {
                        cx.emit(SettingsEvent::ThemeChanged(event.0.clone()));
                    }
                },
            ),
            cx.subscribe(
                &font_size,
                |this, _, event: &super::font_size_control::FontSizeChanged, cx| {
                    if this.active && !this.provider_motion.interactive() {
                        cx.emit(SettingsEvent::FontSizeChanged(event.0));
                    }
                },
            ),
            cx.subscribe(&send_key, |this, select, _: &SettingsSelectChanged, cx| {
                if this.active && !this.provider_motion.interactive() && !this.send_key_saving {
                    cx.emit(SettingsEvent::SendKeyChanged(
                        select.read(cx).selected_index() == 1,
                    ));
                }
            }),
            cx.subscribe(
                &web_search,
                |this, _, event: &super::web_search_control::WebSearchBackendChanged, cx| {
                    if this.active && !this.provider_motion.interactive() {
                        cx.emit(SettingsEvent::WebSearchBackendChanged(event.0));
                    }
                },
            ),
            // 安装由用户在本页发起，完成时设置页可能已关闭：重启事件无条件上交
            cx.subscribe(&update, |_, _, event: &super::update::UpdateReady, cx| {
                cx.emit(SettingsEvent::UpdateReady(event.0.clone()));
            }),
        ];
        Self {
            config,
            back: cx.focus_handle(),
            active: false,
            focus_pending: false,
            models_first: false,
            scroll: ScrollHandle::new(),
            bounds: Rc::new(Cell::new(None)),
            add: cx.focus_handle(),
            add_bounds: Rc::new(Cell::new(None)),
            provider,
            model_list,
            hotkey,
            send_key,
            send_key_saving: false,
            send_key_error: None,
            theme,
            font_size,
            web_search,
            update,
            provider_motion: SlideMotion::default(),
            drag_source: drag::default_drag_source(),
            _subscriptions: subscriptions,
        }
    }

    /// Replace the callback used by structural blank-area drag regions.
    pub fn set_drag_source(&mut self, source: DragSource) {
        self.drag_source = source;
    }

    /// 路由器外部变更配置时同步显示。
    pub fn set_config(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.config = config;
        self.model_list
            .update(cx, |models, cx| models.set_config(self.config.clone(), cx));
        self.sync_preferences(cx);
        cx.notify();
    }

    /// 只同步选择器修改的字段。只有当前模型变化才会改变设置行的默认标记。
    pub(crate) fn sync_menu_preferences(&mut self, config: &AppConfig, cx: &mut Context<Self>) {
        self.config
            .selected_model_id
            .clone_from(&config.selected_model_id);
        self.config
            .favorite_model_ids
            .clone_from(&config.favorite_model_ids);
        self.model_list
            .update(cx, |models, cx| models.sync_menu_preferences(config, cx));
    }

    /// 打开时将焦点移到返回按钮；关闭立即释放事件，退出动画仅绘制。
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        self.focus_pending = active;
        if active {
            self.models_first = false;
        }
        if !active {
            self.close_provider(cx);
        }
        self.model_list
            .update(cx, |models, cx| models.set_active(active, cx));
        self.sync_preference_active(cx);
        cx.notify();
    }

    /// 配置保存期间禁用模型列表交互。
    pub fn set_model_saving(&mut self, saving: bool, cx: &mut Context<Self>) {
        self.model_list
            .update(cx, |models, cx| models.set_saving(saving, cx));
        cx.notify();
    }

    /// 保存失败时恢复交互并在列表底部显示错误。
    pub fn model_save_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.model_list
            .update(cx, |models, cx| models.model_save_failed(message, cx));
        cx.notify();
    }

    /// 获取已保存模型列表实体，供 Router 和真实输入自测访问。
    pub fn model_list(&self) -> &gpui::Entity<ModelListView> {
        &self.model_list
    }

    /// 二层添加 Provider 面板（真实输入自检用）。
    pub fn provider_panel(&self) -> &gpui::Entity<AddProviderPanel> {
        &self.provider
    }

    /// 在当前设置页打开新增面板；每次打开与 v1 挂载新表单一致。
    pub fn open_provider(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.provider_motion.interactive() {
            return;
        }
        self.provider.update(cx, |panel, cx| {
            panel.set_configured(&self.config.providers);
            panel.reset(cx);
            panel.set_active(true, cx);
        });
        self.model_list
            .update(cx, |models, cx| models.set_active(false, cx));
        self.provider_motion.set_shown(true);
        self.sync_preference_active(cx);
        cx.notify();
    }

    fn close_provider(&mut self, cx: &mut Context<Self>) {
        self.provider_motion.set_shown(false);
        self.provider
            .update(cx, |panel, cx| panel.set_active(false, cx));
        self.model_list
            .update(cx, |models, cx| models.set_active(self.active, cx));
        self.focus_pending = self.active;
        self.sync_preference_active(cx);
        cx.notify();
    }

    /// 内容滚动位置（真实滚轮自检）。
    pub fn scroll_offset(&self) -> gpui::Point<gpui::Pixels> {
        self.scroll.offset()
    }

    /// 是否接受输入。
    pub fn active(&self) -> bool {
        self.active
    }

    /// 将服务商管理移到首屏。
    pub(crate) fn focus_models(&mut self, cx: &mut Context<Self>) {
        self.models_first = true;
        self.model_list
            .update(cx, |list, cx| list.show_only_provider(cx));
        self.focus_pending = true;
        self.scroll.set_offset(gpui::Point::default());
        cx.notify();
    }

    /// 把 Tab 导航选中的模型控件或添加入口滚入设置内容视口。
    pub(super) fn scroll_to_model_control(&self, id: &str, cx: &App) {
        let target = if id == "add" {
            self.add_bounds.get()
        } else if id == "send-key" {
            self.send_key.read(cx).painted_bounds_for_test()
        } else if id == "hotkey" {
            self.hotkey.read(cx).button_bounds_for_test()
        } else if id.starts_with("theme-") {
            self.theme.read(cx).control_bounds(id)
        } else if id.starts_with("update-") {
            self.update.read(cx).control_bounds(id)
        } else if id == "web-search-backend" {
            self.web_search.read(cx).control_bounds_for_test(cx)
        } else {
            self.model_list.read(cx).control_bounds(id)
        };
        let Some(target) = target else {
            return;
        };
        let viewport = self.scroll.bounds();
        if viewport.size.height <= gpui::px(0.) {
            return;
        }
        let offset = self.scroll.offset();
        let mut next = offset;
        if target.top() < viewport.top() {
            next.y += viewport.top() - target.top();
        } else if target.bottom() > viewport.bottom() {
            next.y -= target.bottom() - viewport.bottom();
        }
        let max = self.scroll.max_offset();
        next.y = next.y.max(-max.y).min(gpui::px(0.));
        if next != offset {
            self.scroll.set_offset(next);
        }
    }
}

#[path = "view/models.rs"]
mod models;
#[path = "view/preferences.rs"]
mod preferences;
#[path = "view/render.rs"]
mod render;
