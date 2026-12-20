//! 对话模型选择器。分组、搜索和收藏只影响当前视图，不改变可选的模型目录。
mod catalog;
mod render;

#[cfg(target_os = "windows")]
use crate::shell::{AppShell, runtime, visibility};
use crate::text_area::{EnterMode, TextArea, TextAreaEvent, TextAreaStyle};
use crate::theme_system::{BuddyTheme, tokens::metrics as m};
use buddy_engine::models::AppConfig;
use catalog::{Catalog, Group};
pub use catalog::{ModelRow, detail_text, menu_rows};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, FocusHandle, Focusable, Pixels, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    prelude::*, px, size,
};
use gpui::{ScrollStrategy, UniformListScrollHandle};
use std::rc::Rc;
#[cfg(target_os = "windows")]
use std::time::Duration;

/// 选择器与主窗口独立，筛选过程中尺寸始终不变。
pub const MENU_WIDTH: f32 = 328.;
const TAB_HEIGHT: f32 = m::SPACE_10 + m::SPACE_1;
const SEARCH_HEIGHT: f32 = m::SPACE_10;
/// 每行占用的高度，包含行距。
pub const ROW_HEIGHT: f32 = m::SPACE_8;
const MAX_ROWS: usize = 7;
const CHROME_HEIGHT: f32 = TAB_HEIGHT + SEARCH_HEIGHT + m::SPACE_2 + 2.;
/// 最多显示七行，长目录采用虚拟滚动。
pub const MENU_MAX_HEIGHT: f32 = CHROME_HEIGHT + ROW_HEIGHT * MAX_ROWS as f32;
const GAP: f32 = m::SPACE_2;

/// 最少留三行空间，确保空状态提示也能完整展示。
pub fn menu_size(rows: usize) -> (f32, f32) {
    (
        MENU_WIDTH,
        CHROME_HEIGHT + rows.clamp(3, MAX_ROWS) as f32 * ROW_HEIGHT,
    )
}

/// 菜单命令与模型 ID 分开传递，避免占用服务商可用的模型名称。
pub enum MenuAction {
    /// 切换对话模型。
    Select(String),
    /// 更改收藏，保持菜单打开。
    SetFavorite(String, bool),
    /// 直接打开服务商与模型管理区域。
    Manage,
}

/// 菜单操作回调
pub type OnSelect = Rc<dyn Fn(MenuAction, &mut App)>;

/// 模型菜单
pub struct ModelMenu {
    catalog: Catalog,
    group: usize,
    tab_start: usize,
    favorite_error: bool,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
    visible: Vec<usize>,
    search: gpui::Entity<TextArea>,
    _search_subscription: gpui::Subscription,
    on_select: OnSelect,
    parent: AnyWindowHandle,
    /// 已经历过一次「激活」；之后失去激活才算点击了外部
    seen_active: bool,
    #[cfg(target_os = "windows")]
    deactivation_check: Option<gpui::Task<()>>,
    _subscription: gpui::Subscription,
}

impl Focusable for ModelMenu {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // 整个菜单共用搜索框焦点，点星标或翻页后方向键和回车仍走 TextArea 的键位。
        self.search.focus_handle(cx)
    }
}

impl ModelMenu {
    fn new(
        catalog: Catalog,
        on_select: OnSelect,
        parent: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 点击外部：窗口失去激活（首次「激活」之前的状态变化忽略，避免刚打开就被关掉）
        let subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.seen_active = true;
                #[cfg(target_os = "windows")]
                {
                    this.deactivation_check = None;
                }
            } else if this.seen_active {
                #[cfg(target_os = "windows")]
                {
                    let parent = this.parent;
                    this.deactivation_check = Some(cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(20))
                            .await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            let buddy_window_is_foreground =
                                visibility::foreground_window_belongs_to_current_process();
                            this.close_without_parent_focus(window);
                            if !buddy_window_is_foreground {
                                if let Some(parent) = parent.downcast::<AppShell>() {
                                    runtime::request_hide(parent, cx);
                                }
                            }
                        });
                    }));
                }
                #[cfg(not(target_os = "windows"))]
                this.close(window, cx);
            }
        });
        let group = Catalog::DEFAULT_GROUP;
        let search = cx.new(|cx| {
            let c = cx.buddy_theme().colors;
            let style = TextAreaStyle {
                font_size: px(m::FONT_SIZE_BASE),
                line_height: px(m::SPACE_5),
                max_height: Some(px(m::SPACE_6)),
                min_height: px(m::SPACE_6),
                text_color: c.text_primary.into(),
                placeholder_color: c.text_tertiary.into(),
                caret_color: c.buddy_primary.into(),
                selection_color: gpui::Hsla::from(c.buddy_primary)
                    .opacity(crate::markdown::SELECTION_ALPHA),
            };
            let mut input = TextArea::new(catalog.groups[group].placeholder(), style, cx);
            input.set_enter_mode(EnterMode::SingleLine);
            input
        });
        window.focus(&search.focus_handle(cx), cx);
        let subscription_search =
            cx.subscribe(&search, |this, field, event: &TextAreaEvent, cx| {
                if *event == TextAreaEvent::Changed {
                    let query = field.read(cx).text();
                    if query.contains(['\r', '\n']) && !field.read(cx).is_composing() {
                        let flat = query.replace(['\r', '\n'], "");
                        field.update(cx, |input, cx| input.set_text(&flat, cx));
                        return;
                    }
                    this.filter(None, cx);
                }
            });
        let visible = catalog.matches(group, "");
        let cursor = visible
            .iter()
            .position(|&i| catalog.rows[i].id == catalog.selected)
            .or_else(|| (!visible.is_empty()).then_some(0));
        let scroll = UniformListScrollHandle::new();
        if let Some(index) = cursor {
            scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
        Self {
            catalog,
            group,
            tab_start: 0,
            favorite_error: false,
            visible,
            search,
            _search_subscription: subscription_search,
            cursor,
            scroll,
            on_select,
            parent,
            seen_active: window.is_window_active(),
            #[cfg(target_os = "windows")]
            deactivation_check: None,
            _subscription: subscription,
        }
    }

    fn cursor_id(&self) -> Option<String> {
        self.cursor
            .and_then(|i| self.visible.get(i))
            .map(|&i| self.catalog.rows[i].id.clone())
    }

    /// 输入新搜索词时定位第一项，清空时回到已选项。后台同步则尽量保持光标。
    fn filter(&mut self, keep: Option<String>, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text();
        self.visible = self.catalog.matches(self.group, query);
        let target = keep
            .as_ref()
            .or_else(|| query.trim().is_empty().then_some(&self.catalog.selected));
        self.cursor = target
            .and_then(|id| {
                self.visible
                    .iter()
                    .position(|&i| &self.catalog.rows[i].id == id)
            })
            .or_else(|| (!self.visible.is_empty()).then_some(0));
        if let Some(i) = self.cursor {
            let strategy = if keep.is_some() {
                ScrollStrategy::Nearest
            } else if i == 0 {
                ScrollStrategy::Top
            } else {
                ScrollStrategy::Center
            };
            self.scroll.scroll_to_item(i, strategy);
        }
        cx.notify();
    }

    fn choose_group(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).is_composing() {
            return;
        }
        self.group = index;
        self.tab_start = render::tab_start(self.catalog.groups.len(), self.tab_start, index);
        self.search.update(cx, |input, cx| {
            input.set_placeholder(self.catalog.groups[index].placeholder(), cx)
        });
        window.focus(&self.search.focus_handle(cx), cx);
        self.filter(None, cx);
    }

    fn favorite(&mut self, id: String, cx: &mut Context<Self>) {
        let enabled = !self.catalog.favorites.remove(&id);
        if enabled {
            self.catalog.favorites.insert(id.clone());
        }
        self.favorite_error = false;
        self.refresh_favorites(cx);
        (self.on_select)(MenuAction::SetFavorite(id, enabled), cx);
    }

    fn refresh_favorites(&mut self, cx: &mut Context<Self>) {
        if self.catalog.groups[self.group] == Group::Favorites {
            self.filter(self.cursor_id(), cx);
        } else {
            cx.notify();
        }
    }

    /// 保存失败时菜单可能已重新打开。恢复真实选择，并保留排在失败写入之后的操作。
    pub(super) fn restore_preferences(
        &mut self,
        config: &AppConfig,
        favorite_failed: bool,
        cx: &mut Context<Self>,
    ) {
        self.catalog.selected.clone_from(&config.selected_model_id);
        self.catalog
            .favorites
            .clone_from(&config.favorite_model_ids);
        self.favorite_error = favorite_failed;
        self.refresh_favorites(cx);
    }

    /// 窗口打开时异步同步模型，按服务商和完整模型 ID 恢复位置。
    pub(super) fn sync_rows(&mut self, config: &AppConfig, cx: &mut Context<Self>) {
        let cursor = self.cursor_id();
        let next = Catalog::new(config);
        self.group = next
            .groups
            .iter()
            .position(|g| g == &self.catalog.groups[self.group])
            .unwrap_or(Catalog::DEFAULT_GROUP);
        self.catalog = next;
        self.tab_start = render::tab_start(self.catalog.groups.len(), self.tab_start, self.group);
        self.search.update(cx, |input, cx| {
            input.set_placeholder(self.catalog.groups[self.group].placeholder(), cx)
        });
        self.filter(cursor, cx);
    }

    /// 当前行（自检用）
    pub fn rows(&self) -> &[ModelRow] {
        &self.catalog.rows
    }

    /// 当前高亮的模型 id（自检用）
    pub fn highlighted(&self) -> &str {
        &self.catalog.selected
    }

    /// 输入区直接显示选中的模型，立即把键盘焦点交还主窗口。
    pub fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        (self.on_select)(MenuAction::Select(id), cx);
    }

    fn manage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        (self.on_select)(MenuAction::Manage, cx);
    }

    /// 关闭菜单窗口，并把焦点还给父窗口
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.parent;
        self.close_without_parent_focus(window);
        cx.defer(move |cx| {
            let _ = parent.update(cx, |_, window, _| window.activate_window());
        });
    }

    fn close_without_parent_focus(&mut self, window: &mut Window) {
        window.remove_window();
    }
}

impl ModelMenu {
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.visible.len() + 1;
        let index = if down {
            self.cursor.map_or(0, |i| (i + 1) % count)
        } else {
            (self.cursor.unwrap_or(0) + count - 1) % count
        };
        self.cursor = Some(index);
        if index < self.visible.len() {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.cursor else { return };
        let action = self
            .visible
            .get(index)
            .map(|&i| MenuAction::Select(self.catalog.rows[i].id.clone()))
            .unwrap_or(MenuAction::Manage);
        self.finish_key_action(Some(action), window, cx);
    }

    /// 先交还本轮键盘事件，避免已排队的 KeyUp 投递到刚销毁的窗口。
    fn finish_key_action(
        &self,
        action: Option<MenuAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let _ = this.update_in(cx, |this, window, cx| {
                this.close(window, cx);
                if let Some(action) = action {
                    (this.on_select)(action, cx);
                }
            });
        })
        .detach();
    }
}
/// 打开菜单。`anchor` 是模型按钮在父窗口中的边界（窗口坐标）。
///
/// 位置：面板右缘对齐父窗口右缘内 8px（v1 `right: space-2`），底边在按钮上方 8px；
/// 上方放不下（会顶出屏幕上缘）时改放到按钮下方。
pub fn open_model_menu(
    parent: &Window,
    parent_handle: AnyWindowHandle,
    anchor: Bounds<Pixels>,
    config: &AppConfig,
    syncing: bool,
    on_select: OnSelect,
    cx: &mut App,
) -> Option<WindowHandle<ModelMenu>> {
    let catalog = Catalog::new(config);
    let (width, height) = menu_size(if syncing {
        MAX_ROWS
    } else {
        catalog.rows.len()
    });
    let origin = parent.bounds().origin;
    let right = origin.x + parent.bounds().size.width - px(m::SPACE_2);
    let compact =
        parent.bounds().size.height <= px(crate::shell::config::COMPACT_SIZE.height as f32);
    let above = if compact {
        origin.y
    } else {
        origin.y + anchor.top()
    };
    let mut top = above - px(GAP) - px(height);
    if f32::from(top) < 24.0 {
        top = origin.y
            + (if compact {
                parent.bounds().size.height
            } else {
                anchor.bottom()
            })
            + px(GAP);
    }
    let bounds = Bounds::new(point(right - px(width), top), size(px(width), px(height)));
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        |window, cx| {
            #[cfg(target_os = "macos")]
            if let Err(error) = crate::shell::native::disable_popup_animation(window) {
                log::warn!("模型菜单使用系统默认动画：{error}");
            }
            cx.new(|cx| ModelMenu::new(catalog, on_select, parent_handle, window, cx))
        },
    )
    .ok()
}

#[cfg(test)]
mod tests;
