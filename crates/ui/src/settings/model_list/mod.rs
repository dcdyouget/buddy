//! 按服务商分组的模型目录和参数。
//!
//! 该实体只负责设置页中的编辑交互；配置写盘由 SettingsView/Router 串行完成。

mod page;
use page::{Filter, ModelPage};
mod refresh;
pub(crate) use refresh::request_error;
mod render;

use crate::settings::{
    model_config::{ModelEdit, context_options, format_context},
    select::{SettingsSelect, SettingsSelectChanged},
};
use crate::theme_system::tokens::metrics as m;
use buddy_engine::models::AppConfig;
use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Render,
    Subscription, Window,
};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// 只保留展开目录当前页的控件，订阅生命周期跟随模型 ID。
struct ModelControls {
    vision: FocusHandle,
    image: FocusHandle,
    default: FocusHandle,
    context: Entity<SettingsSelect>,
    values: Vec<u32>,
    _subscription: Subscription,
}

/// 服务商及其可编辑模型。
pub struct ModelListView {
    config: AppConfig,
    active: bool,
    saving: bool,
    error: Option<String>,
    catalogs: BTreeMap<String, refresh::Catalog>,
    controls: BTreeMap<String, ModelControls>,
    bounds: Rc<RefCell<BTreeMap<String, Bounds<Pixels>>>>,
}

impl EventEmitter<ModelEdit> for ModelListView {}

impl ModelListView {
    /// 创建已保存模型列表实体。
    pub fn new(config: AppConfig, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            catalogs: config
                .providers
                .iter()
                .map(|p| (p.id.clone(), refresh::Catalog::new(cx)))
                .collect(),
            config,
            active: false,
            saving: false,
            error: None,
            controls: BTreeMap::new(),
            bounds: Rc::new(RefCell::new(BTreeMap::new())),
        };
        // 老版本的本地配置只有用户曾选中的子集。首次运行异步补齐，首屏仍可使用本地模型。
        let pending: Vec<_> = this
            .config
            .providers
            .iter()
            .filter(|p| !p.catalog_synced && !p.api_key.trim().is_empty())
            .map(|p| p.id.clone())
            .collect();
        for id in pending {
            this.refresh(&id, cx);
        }
        this.sync_models(cx);
        this
    }

    /// 同步 Router 发布的新配置，同时保留已有控件实体与焦点。
    pub fn set_config(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.sync_catalogs(&config, cx);
        self.config = config;
        self.sync_models(cx);
        self.error = None;
        cx.notify();
    }

    pub(super) fn sync_menu_preferences(&mut self, config: &AppConfig, cx: &mut Context<Self>) {
        self.config
            .favorite_model_ids
            .clone_from(&config.favorite_model_ids);
        if self.config.selected_model_id != config.selected_model_id {
            self.config
                .selected_model_id
                .clone_from(&config.selected_model_id);
            if self.active {
                cx.notify();
            }
        }
    }

    /// 设置列表是否接受输入；关闭时同步释放子选择器。
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        let enabled = active && !self.saving;
        self.set_controls_active(enabled, cx);
        if !active {
            self.error = None;
        }
        cx.notify();
    }

    /// 切换配置保存中的交互锁定状态。
    pub fn set_saving(&mut self, saving: bool, cx: &mut Context<Self>) {
        self.saving = saving;
        if saving {
            self.error = None;
        }
        let enabled = self.active && !saving;
        self.set_controls_active(enabled, cx);
        cx.notify();
    }

    /// 保存失败后恢复交互并显示错误信息。
    pub fn model_save_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.saving = false;
        self.error = Some(message);
        // Selects update their displayed selection on user input. Restore the
        // committed value after a failed write, just as controlled v1 inputs do.
        self.sync_models(cx);
        cx.notify();
    }

    /// 当前是否正在等待配置写盘。
    pub fn saving(&self) -> bool {
        self.saving
    }

    /// 当前保存错误（若有）。
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// 读取上一帧控件的真实窗口边界。
    pub fn control_bounds(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.bounds.borrow().get(id).copied()
    }

    /// 读取模型的上下文选择器实体，供真实输入自测使用。
    pub fn model_context(&self, model_id: &str) -> Option<Entity<SettingsSelect>> {
        self.controls.get(model_id).map(|row| row.context.clone())
    }

    /// 当前列表显示的配置快照。
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// 从对话菜单直接进入管理时，单个服务商的模型可以直接查看。
    pub(crate) fn show_only_provider(&mut self, cx: &mut Context<Self>) {
        if let [provider] = self.config.providers.as_slice() {
            self.catalogs.get_mut(&provider.id).unwrap().expanded = true;
            self.sync_models(cx);
            cx.notify();
        }
    }

    fn set_controls_active(&self, enabled: bool, cx: &mut Context<Self>) {
        for catalog in self.catalogs.values() {
            if let Some(filter) = &catalog.filter {
                filter
                    .field
                    .update(cx, |field, cx| field.set_active(enabled, cx));
            }
        }
        for row in self.controls.values() {
            row.context
                .update(cx, |select, cx| select.set_active(enabled, cx));
        }
    }

    /// Tab 顺序跟随服务商和当前可见的模型行，外层 SettingsView 负责滚动。
    pub fn focus_order(&self, cx: &App) -> Vec<(String, FocusHandle)> {
        let mut order = Vec::new();
        if !self.active || self.saving {
            return order;
        }
        for provider in &self.config.providers {
            let id = &provider.id;
            let catalog = &self.catalogs[id];
            order.push((format!("provider-{id}"), catalog.toggle.clone()));
            order.push((format!("refresh-{id}"), catalog.refresh.clone()));
            if !catalog.expanded {
                continue;
            }
            if let Some(filter) = &catalog.filter {
                order.push((format!("filter-{id}"), filter.field.focus_handle(cx)));
                if filter.has_text(cx) {
                    order.push((format!("clear-{id}"), filter.clear.clone()));
                }
            }
            if catalog.page.index > 0 {
                order.push((format!("prev-{id}"), catalog.previous.clone()));
            }
            if catalog.page.has_next() {
                order.push((format!("next-{id}"), catalog.next.clone()));
            }
            for &i in &catalog.page.rows {
                let mid = &self.config.models[i].id;
                let controls = &self.controls[mid];
                order.push((
                    format!("context-{mid}"),
                    controls.context.read(cx).focus_handle(cx),
                ));
                order.push((format!("vision-{mid}"), controls.vision.clone()));
                if provider.provider_type == "openai_compatible" {
                    order.push((format!("image-{mid}"), controls.image.clone()));
                }
                if mid != &self.config.selected_model_id {
                    order.push((format!("default-{mid}"), controls.default.clone()));
                }
            }
        }
        order
    }

    fn sync_models(&mut self, cx: &mut Context<Self>) {
        let mut previous = std::mem::take(&mut self.controls);
        let active = self.active && !self.saving;
        for (id, catalog) in &mut self.catalogs {
            let query = catalog
                .filter
                .as_ref()
                .map(|filter| filter.field.read(cx).text(cx))
                .unwrap_or_default();
            catalog.page = ModelPage::build(
                &self.config.models,
                id,
                catalog.expanded,
                &query,
                catalog.page.index,
            );
            if catalog.expanded && (catalog.page.total >= page::SEARCH_AT || !query.is_empty()) {
                catalog
                    .filter
                    .get_or_insert_with(|| Filter::new(id, active, cx));
            } else {
                catalog.filter = None;
            }
            for &i in &catalog.page.rows {
                let model = &self.config.models[i];
                let mid = &model.id;
                let values = context_options(model.context_window);
                let selected = values
                    .iter()
                    .position(|&v| v == model.context_window)
                    .unwrap_or(0);
                let labels = values.iter().copied().map(format_context);
                let row = if let Some(mut row) = previous.remove(mid) {
                    row.context.update(cx, |select, cx| {
                        select.reset_options(labels, selected, cx);
                        select.set_active(active, cx);
                    });
                    row.values = values;
                    row
                } else {
                    let context = cx.new(|cx| {
                        SettingsSelect::new(format!("context-{mid}"), labels, selected, cx)
                    });
                    context.update(cx, |select, cx| {
                        select.set_width(gpui::px(m::SPACE_10 * 2.), cx);
                        select.set_active(active, cx);
                    });
                    let model_id = mid.clone();
                    let subscription = cx.subscribe(
                        &context,
                        move |this, entity, _: &SettingsSelectChanged, cx| {
                            if this.active
                                && !this.saving
                                && let Some(row) = this.controls.get(&model_id)
                                && let Some(&value) =
                                    row.values.get(entity.read(cx).selected_index())
                            {
                                cx.emit(ModelEdit::SetContext(model_id.clone(), value));
                            }
                        },
                    );
                    ModelControls {
                        vision: cx.focus_handle(),
                        image: cx.focus_handle(),
                        default: cx.focus_handle(),
                        context,
                        values,
                        _subscription: subscription,
                    }
                };
                self.controls.insert(mid.clone(), row);
            }
        }
    }

    pub(super) fn bounds(&self) -> Rc<RefCell<BTreeMap<String, Bounds<Pixels>>>> {
        self.bounds.clone()
    }
}

impl Render for ModelListView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        self.render_list(window, cx)
    }
}
