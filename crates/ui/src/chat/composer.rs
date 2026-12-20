//! 输入区—— 对应 v1 `src/components/chat/InputDock.tsx` 与 `global.css` 的 `.input-dock`
//!
//! | v1 | 本模块 |
//! |----|------|
//! | Enter 与 Command / Alt + Enter 的功能可在设置中互换 | [`TextArea`] 的 `Submit` / `Newline` |
//! | 输入框自动撑高，最高 120px 后滚动；行高 20px（`--space-5`）；最小高 32px | `TextAreaStyle` |
//! | 有文字时右侧显示清除按钮（20px 圆，`--bg-sunken`，X 12px） | [`Composer`] |
//! | 可发送：有文字，或（模型支持图片且有图片）；图片不被支持时不可发送 | [`can_send`] |
//! | 流式中保留下一条草稿，发送键原位变为停止键 | [`Composer`] |
//! | 容器：圆角 lg、`--composer-surface`、双层描边 + `--shadow-composer` | 同（外描边改用 `--border-default`） |
//!
//! | 空态页的独立气泡（`hideBorder` → `.is-standalone`）：无外边距、圆角 xl、`--window-outline` 描边 +
//! 内侧 `--window-inner-highlight` + `--shadow-floating-md`；输入框聚焦也不加底色；不自动撑高（`disableAutoResize`）；
//! 紧凑窗口中撑满高度 | [`Composer::set_standalone`] |
//!
//! 模型选择（菜单见 [`super::model_menu`]）、图片附件、设置入口只提供回调位置。

use crate::components::{IconButtonVariant, TextTooltip, icon_button};
use super::drag::{self, DragSource};
use crate::icons::{IconName, icon};
use crate::text_area::{Paste, TextArea, TextAreaEvent, TextAreaStyle};
use crate::theme_system::{BuddyTheme, Theme, box_shadows, tokens::metrics as m};
use buddy_engine::chat::ChatEngine;
use gpui::{
    App, Bounds, BoxShadow, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, Hsla, ImageSource, KeyDownEvent, Render, SharedString, Subscription, Task, Window, div, img,
    point, prelude::*, px, Pixels,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// 占位文字（v1 原文）
pub const PLACEHOLDER: &str = "问点什么…";
/// 输入框最大高度（v1 `Math.min(scrollHeight, 120)`）
pub const MAX_TEXT_HEIGHT: f32 = 120.0;

/// v1 `@media (max-height: 180px)` 的阈值：不高于它即为紧凑窗口
pub(super) const COMPACT_MAX_HEIGHT: f32 = 180.0;

/// v1 `canSend`
pub fn can_send(text: &str, image_count: usize, supports_vision: bool, saving_images: bool) -> bool {
    let has_text = !text.trim().is_empty();
    let unsupported_images = image_count > 0 && !supports_vision;
    !saving_images && !unsupported_images && (has_text || (supports_vision && image_count > 0))
}

/// 输入区发出的事件
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerEvent {
    /// 发送当前草稿
    Send(String),
    /// 停止生成
    Stop,
    /// 打开设置
    OpenSettings,
    /// 还没有可用模型，保留草稿并开始设置。
    ConnectModel,
    /// 打开模型选择
    PickModel,
    /// 打开历史搜索（紧凑页也可用快捷键进入）。
    SearchHistory,
}

/// 输入区
pub struct Composer {
    pub(super) send_motion: Option<Rc<super::send_motion::SendMotion>>,
    streaming_body_height: Rc<Cell<Pixels>>,
    text: Entity<TextArea>,
    /// 是否在流式中（由会话决定）
    streaming: bool,
    model_name: Option<SharedString>,
    has_models: bool,
    more_selection: usize,
    /// 流式中显示的模型名
    streaming_model: Option<SharedString>,
    /// 当前模型是否支持图片
    supports_vision: bool,
    /// 当前服务商的单张图片上限（字节），选择 / 粘贴 / 拖入时按它拒绝。
    pub(super) max_image_bytes: usize,
    pub(super) images: Vec<super::attachments::DraftImage>,
    pub(super) saving_images: bool,
    pub(super) attachment_error: Option<SharedString>,
    pub(super) engine: Option<Arc<ChatEngine>>,
    pub(super) save_tasks: Vec<Task<()>>,
    focused: bool,
    hovered: bool,
    /// 空态页的独立气泡
    standalone: bool,
    history_search: bool,
    enabled: bool,
    more_open: bool,
    more_focus: FocusHandle,
    more_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 上一帧绘制的模型按钮边界（窗口坐标；模型菜单据此定位，流式中按钮不存在时为 `None`）
    model_button: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 上一帧绘制的 Composer 整体边界（窗口坐标；空态根拖动区据此排除输入控件）
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
    drag_source: DragSource,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

fn text_style(theme: &Theme, standalone: bool) -> TextAreaStyle {
    let c = theme.colors;
    TextAreaStyle {
        font_size: px(m::FONT_SIZE_MD),
        line_height: px(m::SPACE_5),
        // 独立气泡不撑高（v1 `disableAutoResize`：保持一行高，多行在框内滚动）
        max_height: Some(px(if standalone { m::SPACE_8 - 2.0 * m::SPACE_1 } else { MAX_TEXT_HEIGHT - 2.0 * m::SPACE_1 })),
        min_height: px(m::SPACE_8 - 2.0 * m::SPACE_1),
        text_color: c.text_primary.into(),
        placeholder_color: c.text_tertiary.into(),
        caret_color: c.text_primary.into(),
        selection_color: Hsla::from(c.buddy_primary).opacity(crate::markdown::SELECTION_ALPHA),
    }
}

impl Composer {
    /// 新建
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_engine(None, window, cx)
    }

    /// 创建带 engine 的输入区；正式路由器使用此构造器以持久化草稿图片。
    pub fn new_with_engine(engine: Option<Arc<ChatEngine>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(engine, false, window, cx)
    }

    pub(super) fn for_history_search(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(None, true, window, cx)
    }

    fn build(engine: Option<Arc<ChatEngine>>, history_search: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = *cx.buddy_theme();
        let placeholder = if history_search { "搜索你问过的问题，按 Enter 查询…" } else { PLACEHOLDER };
        let text = cx.new(|cx| TextArea::new(placeholder, text_style(&theme, false), cx));
        let subscriptions = vec![
            cx.subscribe(&text, |this: &mut Self, _, event: &TextAreaEvent, cx| match event {
                TextAreaEvent::Submit => this.send(cx),
                TextAreaEvent::Changed => {
                    // 下一问立即接管输入框，已发出的气泡独立完成入场。
                    if !this.text.read(cx).text().is_empty() {
                        this.send_motion = None;
                    }
                    cx.notify();
                }
            }),
            cx.on_focus_in(&text.focus_handle(cx), window, |this: &mut Self, _, cx| {
                this.focused = true;
                cx.notify();
            }),
            cx.on_focus_out(&text.focus_handle(cx), window, |this: &mut Self, _, _, cx| {
                this.focused = false;
                cx.notify();
            }),
        ];
        Self {
            send_motion: None,
            streaming_body_height: Rc::new(Cell::new(px(m::SPACE_8))),
            text,
            streaming: false,
            streaming_model: None,
            model_name: None,
            has_models: false,
            more_selection: 0,
            supports_vision: false,
            max_image_bytes: buddy_engine::models::DEFAULT_IMAGE_BYTES,
            images: Vec::new(),
            saving_images: false,
            attachment_error: None,
            engine,
            save_tasks: Vec::new(),
            focused: false,
            hovered: false,
            standalone: false,
            history_search,
            enabled: true,
            more_open: false,
            more_focus: cx.focus_handle().tab_stop(true),
            more_bounds: Rc::default(),
            model_button: Rc::default(),
            bounds: Rc::default(),
            _subscriptions: subscriptions,
            drag_source: drag::default_drag_source(),
        }
    }

    /// 模型选择入口在窗口中的边界（上一帧；流式中为 `None`）
    pub fn model_button_bounds(&self) -> Option<Bounds<Pixels>> {
        self.model_button.get()
    }

    /// Composer 整体边界（窗口坐标；供空态页排除输入区拖动）。
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds.get()
    }

    /// 只有展开页的输入框高度需要过渡，紧凑窗口由外壳负责展开。
    pub(super) fn expanded_height(&self) -> Option<Pixels> {
        self.bounds().filter(|_| !self.standalone).map(|b| b.size.height)
    }

    /// 输入框实体
    pub fn text_area(&self) -> &Entity<TextArea> {
        &self.text
    }

    /// 当前草稿
    pub fn draft(&self, cx: &App) -> String {
        self.text.read(cx).text().to_string()
    }

    /// 设置草稿（v1 `draftInput`；切页后恢复）
    pub fn set_draft(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text.update(cx, |t, cx| t.set_text(text, cx));
    }

    pub(super) fn setup_label(&self) -> Option<&'static str> {
        if self.history_search || self.model_name.is_some() {
            return None;
        }
        Some(if self.has_models { "选择模型" } else { "添加服务商" })
    }

    pub(super) fn set_model(&mut self, name: Option<SharedString>, has_models: bool, cx: &mut Context<Self>) {
        self.has_models = has_models;
        self.model_name = name;
        cx.notify();
    }

    /// 保留输入焦点与新草稿。上一条结束时不会自动发送下一条。
    pub fn set_streaming(&mut self, streaming: bool, model: Option<SharedString>, cx: &mut Context<Self>) {
        self.streaming = streaming;
        self.streaming_model = model;
        if !streaming && let Some(motion) = &self.send_motion {
            motion.cancel();
        }
        self.text.update(cx, |t, cx| t.set_placeholder(
            if streaming { "可以先写下一问…" } else { PLACEHOLDER }, cx
        ));
        cx.notify();
    }

    /// 切换为空态页的独立气泡（v1 `hideBorder`）
    pub fn set_standalone(&mut self, standalone: bool, cx: &mut Context<Self>) {
        self.standalone = standalone;
        if standalone { self.more_open = false; }
        cx.notify();
    }

    pub(super) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.enabled = enabled;
        if !enabled { self.more_open = false; }
        self.text.update(cx, |text, cx| text.set_enabled(enabled, cx));
        cx.notify();
    }

    /// Share the page-level drag callback with the composer and its empty field.
    pub fn set_drag_source(&mut self, source: DragSource) {
        self.drag_source = source;
    }

    /// 当前模型是否支持图片
    pub fn set_supports_vision(&mut self, supports: bool, cx: &mut Context<Self>) {
        self.supports_vision = supports;
        cx.notify();
    }

    /// 当前服务商的单张图片上限（字节）
    pub fn set_max_image_bytes(&mut self, max_bytes: usize) {
        self.max_image_bytes = max_bytes;
    }

    fn can_send(&self, cx: &App) -> bool {
        can_send(self.text.read(cx).text(), self.images.len(), self.supports_vision, self.saving_images)
    }

    /// v1 `handleSend`：流式中或不可发送时忽略；发送后由上层清空草稿
    fn send(&mut self, cx: &mut Context<Self>) {
        if !self.enabled || self.streaming {
            return;
        }
        if self.setup_label().is_some() {
            cx.emit(ComposerEvent::ConnectModel);
            return;
        }
        if !self.can_send(cx) {
            return;
        }
        cx.emit(ComposerEvent::Send(self.draft(cx)));
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dock_frame = self.send_motion.as_ref().and_then(|motion| {
            motion.composer(self.streaming_body_height.get() + px(m::SPACE_1 * 2.0 + 2.0))
        });
        if dock_frame.is_some() { window.request_animation_frame(); }
        let held_height = dock_frame.map(|frame| frame.height);
        let status_opacity = dock_frame.map_or(1., |frame| frame.opacity);
        let theme = *cx.buddy_theme();
        let c = theme.colors;
        let standalone = self.standalone;
        self.text.update(cx, |t, cx| t.set_style(text_style(&theme, standalone), cx));
        let has_text = !self.text.read(cx).text().trim().is_empty();
        let can_send = self.can_send(cx);
        let active = self.focused || self.hovered;
        let show_sheen = standalone && self.focused && !self.streaming;
        let compact = window.viewport_size().height <= px(COMPACT_MAX_HEIGHT);
        let unsupported_images = !self.images.is_empty() && !self.supports_vision;
        let drag_source = self.drag_source.clone();
        self.text.update(cx, |text, _| {
            text.set_window_drag_when_empty(standalone, drag_source.clone());
        });

        // 聚焦时只着色内描边，保持输入区域尺寸稳定。
        let rest_inset = if standalone { c.window_inner_highlight } else { c.border_subtle };
        let mut shadows = vec![BoxShadow {
            color: if active { Hsla::from(c.buddy_primary).opacity(0.32) } else { rest_inset.into() },
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.0),
            inset: true,
        }];
        shadows.extend(box_shadows(if standalone { theme.shadows.shadow_floating_md } else { theme.shadows.shadow_composer }));

        let model = self.streaming_model.clone().or_else(|| self.model_name.clone());
        self.model_button.set(None);
        let body = {
            let text_box = div()
                .opacity(status_opacity)
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .child(
                    div()
                        .w_full()
                        .py(px(m::SPACE_1))
                        .pl(px(m::SPACE_2))
                        // 有文字时给清除按钮留位（v1 paddingRight 28px）
                        .pr(px(if has_text { 28.0 } else { m::SPACE_2 }))
                        .rounded(px(m::RADIUS_MD))
                        .child(self.text.clone()),
                )
                .when(has_text, |d| {
                    d.child(
                        div().absolute().right(px(6.0)).top_0().bottom_0().flex().items_center().child(
                            div()
                                .id("composer-clear")
                                .tooltip(|_, cx| TextTooltip::view("清空输入", cx))
                                .size(px(m::SPACE_5))
                                .rounded(px(m::RADIUS_FULL))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(c.bg_sunken)
                                .text_color(c.text_muted)
                                .cursor_pointer()
                                .hover(|s| s.text_color(c.text_primary))
                                .active(|s| s.bg(c.bg_sunken).opacity(crate::theme_system::tokens::motion::BUTTON_PRESS_OPACITY))
                                .child(icon(IconName::Close, px(12.0)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if !this.enabled { return; }
                                    this.set_draft("", cx);
                                    window.focus(&this.text.focus_handle(cx), cx);
                                })),
                        ),
                    )
                });
            div()
                .flex()
                .items_center()
                .gap(px(m::SPACE_1))
                .w_full()
                .child(text_box)
                .when(self.supports_vision, |d| {
                    d.child(
                        icon_button("composer-image", IconName::ImagePlus, 24.0, 14.0, IconButtonVariant::Default, self.saving_images || self.images.len() >= super::attachments::MAX_IMAGE_COUNT, cx)
                            .tooltip(|_, cx| TextTooltip::view("添加图片", cx))
                            .on_click(cx.listener(|this, _, _, cx| this.pick_images(cx))),
                    )
                })
                .when(!self.history_search && standalone, |d| d.child(
                    icon_button("composer-settings", IconName::Settings, 26.0, 15.0, IconButtonVariant::Default, false, cx)
                        .tooltip(|_, cx| TextTooltip::view("设置", cx))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ComposerEvent::OpenSettings))),
                ))
                .when_some(model, |d, name| {
                    let recorded = self.model_button.clone();
                    let tooltip = if self.streaming || name.chars().count() > 16 {
                        name.to_string()
                    } else {
                        "切换模型或管理服务商".to_owned()
                    };
                    let small = window.viewport_size().width < px(480.) || (compact && !self.images.is_empty());
                    d.child(
                        div().id("composer-model").relative().flex_none().flex().items_center()
                            .h(px(m::SPACE_6 + m::SPACE_1)).px(px(m::SPACE_2)).gap(px(m::SPACE_1))
                            .max_w(px(if small { 40. } else if compact { 148. } else { 160. }))
                            .rounded(px(m::RADIUS_FULL)).text_size(px(m::FONT_SIZE_SM))
                            .bg(c.bg_sunken).text_color(c.text_primary)
                            .tooltip(move |_, cx| TextTooltip::view(tooltip.clone(), cx))
                            .when(!self.streaming, |d| d.cursor_pointer()
                                .hover(|s| s.bg(c.primary_tint_strong).text_color(c.buddy_primary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.enabled { cx.emit(ComposerEvent::PickModel); }
                                }))
                                .child(gpui::canvas(|_, _, _| {}, move |bounds, _, _, _| recorded.set(Some(bounds))).absolute().top_0().left_0().size_full()))
                            .when(small, |d| d.child(icon(IconName::Bot, px(14.))))
                            .when(!small, |d| d.child(div().min_w_0().truncate().child(name)))
                            .when(!self.streaming && !small, |d| d.child(icon(IconName::ChevronDown, px(12.)))),
                    )
                })
                .when(!standalone && !self.history_search, |d| d.child(self.more_button(cx)))
                .map(|d| {
                    if self.streaming {
                        d.child(icon_button("composer-stop", IconName::Square, 30., 13., IconButtonVariant::Primary, false, cx)
                            .tooltip(|_, cx| TextTooltip::view("停止生成", cx))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ComposerEvent::Stop))))
                    } else if let Some(label) = self.setup_label() {
                        let recorded = self.model_button.clone();
                        d.child(div().id("composer-connect").relative().flex_none().flex().items_center()
                            .h(px(30.)).px(px(m::SPACE_3)).rounded(px(m::RADIUS_FULL))
                            .bg(c.buddy_primary).text_color(c.text_on_primary).text_size(px(m::FONT_SIZE_SM))
                            .cursor_pointer().hover(|s| s.bg(c.buddy_primary_600))
                            .child(gpui::canvas(|_, _, _| {}, move |bounds, _, _, _| recorded.set(Some(bounds))).absolute().top_0().left_0().size_full())
                            .child(label).on_click(cx.listener(|this, _, _, cx| this.send(cx))))
                    } else {
                        let hint = if self.history_search { "Enter 搜索".to_owned() } else { self.text.read(cx).send_hint() };
                        d.child(icon_button("composer-send",
                            if self.history_search { IconName::Search } else { IconName::ArrowUp },
                            30., 16., IconButtonVariant::Primary, !can_send, cx)
                            .when(!can_send, |d| d.bg(c.bg_sunken).text_color(c.text_muted).opacity(0.8))
                            .tooltip(move |_, cx| TextTooltip::view(hint.clone(), cx))
                            .on_click(cx.listener(|this, _, _, cx| this.send(cx))))
                    }
                })
        };
        let body = if self.streaming && self.text.read(cx).text().is_empty() {
            let measured = self.streaming_body_height.clone();
            body.relative().child(gpui::canvas(|_, _, _| {}, move |bounds, _, _, _| measured.set(bounds.size.height)).absolute().top_0().left_0().size_full())
        } else { body };

        let attachment_offset = if compact && !self.images.is_empty() { (self.images.len() as f32 * 52.0).min(220.0) } else { 0.0 };
        let image_strip = div()
            .w_full()
            .when(compact, |d| d.w_auto().max_w(px(220.0)).h(px(48.0)).absolute().left_0().top_0())
            .flex()
            .items_center()
            .gap(px(m::SPACE_2))
            .pb(px(m::SPACE_1))
            .when(self.images.is_empty(), |d| d.h(px(0.)))
            .children(self.images.iter().map(|image| {
                let id = image.attachment.id.clone();
                div()
                    .relative()
                    .size(px(44.))
                    .flex_none()
                    .rounded(px(m::RADIUS_SM))
                    .border_1()
                    .border_color(c.border_default)
                    .overflow_hidden()
                    .bg(c.bg_sunken)
                    .child(img(ImageSource::Image(image.preview.clone())).size_full().object_fit(gpui::ObjectFit::Cover))
                    .child(
                        div()
                            .id(SharedString::from(format!("composer-remove-{id}")))
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m::RADIUS_FULL))
                            .border_1()
                            .border_color(c.border_default)
                            .bg(c.bg_elevated)
                            .text_color(c.text_primary)
                            .cursor_pointer()
                            .hover(|s| s.bg(c.bg_sunken))
                            .active(|s| s.bg(c.bg_sunken).opacity(crate::theme_system::tokens::motion::BUTTON_PRESS_OPACITY))
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_image(&id, cx)))
                            .child(icon(IconName::Close, px(11.))),
                    )
            }))
            .when(unsupported_images && !compact, |d| d.child(div().text_color(c.state_warning).text_size(px(m::FONT_SIZE_XS)).child("当前模型不支持图片，请移除图片或切换模型")))
            .when(self.saving_images && !compact, |d| {
                d.child(
                    div()
                        .w_full()
                        .text_color(c.text_muted)
                        .text_size(px(m::FONT_SIZE_XS))
                        .child("正在保存图片…"),
                )
            })
            .when_some(self.attachment_error.clone().filter(|_| !compact), |d, error| d.child(div().text_color(c.state_warning).text_size(px(m::FONT_SIZE_XS)).child(error)));
        let body = if self.images.is_empty() {
            body
        } else if compact {
            div().relative().child(image_strip).child(div().pl(px(attachment_offset)).child(body))
        } else {
            div().flex().flex_col().child(image_strip).child(body)
        };
        // Keep status/stop on the same vertical center while a multiline draft
        // releases its height. The measured body above stays at natural height.
        let body = div().flex().flex_col().justify_center().w_full()
            .when_some(held_height, |d, height| d.min_h((height - px(m::SPACE_1 * 2.0 + 2.0)).max(px(0.0))))
            .child(body);
        let recorded_bounds = self.bounds.clone();
        let dock = div()
            .id("input-dock")
            .relative()
            .when(!standalone, |d| d.mx(px(m::SPACE_2)).mb(px(m::SPACE_2)).rounded(px(m::RADIUS_LG)).border_color(c.border_default))
            .when(standalone, |d| d.w_full().flex().flex_col().justify_center().rounded(px(m::RADIUS_XL)).border_color(c.window_outline))
            .when(standalone && compact, |d| d.h_full())
            .when_some(held_height, |d, height| d.min_h(height))
            .p(px(m::SPACE_1))
            // 内层渐变由外层圆角裁切（不另设 11px 圆角：圆角只用 4/8/12/16/9999 刻度）
            .overflow_hidden()
            .border_1()
            .bg(c.composer_surface)
            .shadow(shadows)
            .capture_action::<Paste>(cx.listener(|this, _, _, cx| {
                if !this.history_search && this.enabled && this.paste_from_clipboard(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if !this.history_search && this.enabled && event.keystroke.key == "v" && (event.keystroke.modifiers.platform || event.keystroke.modifiers.control) && this.paste_from_clipboard(cx) {
                    cx.stop_propagation();
                }
            }))
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.history_search && this.enabled { this.add_paths(paths.paths(), cx); }
            }))
            .when(unsupported_images && compact, |d| d.tooltip(|_, cx| TextTooltip::view("当前模型不支持图片，请移除图片或切换模型", cx)))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .children([
                drag::region(&self.drag_source)
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(m::SPACE_1)),
                drag::region(&self.drag_source)
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(m::SPACE_1)),
                drag::region(&self.drag_source)
                    .absolute()
                    .top(px(m::SPACE_1))
                    .bottom(px(m::SPACE_1))
                    .left_0()
                    .w(px(m::SPACE_1)),
                drag::region(&self.drag_source)
                    .absolute()
                    .top(px(m::SPACE_1))
                    .bottom(px(m::SPACE_1))
                    .right_0()
                    .w(px(m::SPACE_1)),
            ])
            .child(body)
            // 紧凑气泡高度固定，排在输入行下方的提示会被裁掉（选了超过 5 MB 的图片看起来「没反应」）；
            // 改为贴着气泡底边的一行提示。
            .when_some(self.attachment_error.clone().filter(|_| compact), |d, error| d.child(compact_notice_line(error, c)))
            .when(show_sheen, |d| d.child(crate::motion_effects::surface_sheen("composer-sheen", c.buddy_primary, false)))
            // 仅记录外层实际边界，不插入 hitbox 或参与布局。
            .child(gpui::canvas(|_, _, _| {}, move |bounds, _, _, _| recorded_bounds.set(Some(bounds))).absolute().top_0().left_0().size_full());
        // 菜单绘制在输入框裁切层之外，沿用选择器的浮层和焦点约定。
        div().relative().flex_none().when(standalone && compact, |d| d.h_full())
            // 输入框向下收起，消息区第一帧就取得最终高度，避免先上移再回落。
            .when_some(dock_frame, |d, frame| d.mt(-frame.extra))
            .child(dock)
            .when(self.more_open && self.enabled && !standalone, |d| d.child(gpui::deferred(self.more_menu(cx)).with_priority(2)))
    }
}

#[path = "composer_history.rs"]
mod history_controls;

/// 紧凑气泡底边的一行提示：超长省略、悬停看全文。
fn compact_notice_line(text: SharedString, c: &'static crate::theme_system::tokens::Palette) -> gpui::Stateful<gpui::Div> {
    let full = text.clone();
    div()
        .id("composer-compact-notice")
        .absolute()
        .left(px(m::SPACE_4))
        .right(px(m::SPACE_4))
        .bottom(px(1.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_color(c.state_warning)
        .text_size(px(m::FONT_SIZE_XS))
        .line_height(px(m::FONT_SIZE_XS + 2.))
        .tooltip(move |_, cx| TextTooltip::view(full.clone(), cx))
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_send_matches_v1() {
        assert!(!can_send("", 0, false, false));
        assert!(!can_send("   \n", 0, true, false));
        assert!(can_send("你好", 0, false, false));
        // 仅图片：模型须支持
        assert!(can_send("", 1, true, false));
        assert!(!can_send("", 1, false, false));
        // 有文字但图片不被支持：不可发送（v1 提示「当前模型不支持图片」）
        assert!(!can_send("你好", 1, false, false));
        // 图片保存中不可发送
        assert!(!can_send("你好", 0, false, true));
    }
}
