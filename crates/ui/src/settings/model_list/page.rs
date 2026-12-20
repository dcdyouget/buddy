//! 过滤和翻页只影响设置中显示的行，不修改服务商目录或对话模型。
use super::ModelListView;
use crate::settings::controls::{SettingsField, SettingsFieldEvent};
use buddy_engine::models::{ModelInfo, raw_model_id};
use gpui::{App, AppContext, Context, Entity, FocusHandle, Subscription};

pub(super) const SEARCH_AT: usize = 6;
const PAGE_SIZE: usize = 20;

#[derive(Default)]
pub(super) struct ModelPage {
    pub total: usize,
    pub matched: usize,
    pub index: usize,
    pub rows: Vec<usize>,
}

impl ModelPage {
    pub(super) fn build(
        models: &[ModelInfo],
        provider: &str,
        expanded: bool,
        query: &str,
        index: usize,
    ) -> Self {
        let query = query.trim().to_lowercase();
        let mut total = 0;
        let mut hits = Vec::new();
        for (i, model) in models
            .iter()
            .enumerate()
            .filter(|(_, m)| m.provider_id == provider)
        {
            total += 1;
            if expanded
                && (query.is_empty()
                    || model.display_name.to_lowercase().contains(&query)
                    || raw_model_id(model).to_lowercase().contains(&query))
            {
                hits.push(i);
            }
        }
        let matched = hits.len();
        let index = index.min(matched.saturating_sub(1) / PAGE_SIZE);
        let rows = hits
            .into_iter()
            .skip(index * PAGE_SIZE)
            .take(PAGE_SIZE)
            .collect();
        Self {
            total,
            matched,
            index,
            rows,
        }
    }
    pub(super) fn pages(&self) -> usize {
        self.matched.div_ceil(PAGE_SIZE)
    }
    pub(super) fn has_next(&self) -> bool {
        self.index + 1 < self.pages()
    }
}

pub(super) struct Filter {
    pub field: Entity<SettingsField>,
    pub clear: FocusHandle,
    _subscription: Subscription,
}
impl Filter {
    pub(super) fn has_text(&self, cx: &App) -> bool {
        !self.field.read(cx).input().read(cx).text().is_empty()
    }

    pub(super) fn new(provider: &str, active: bool, cx: &mut Context<ModelListView>) -> Self {
        let field = cx.new(|cx| {
            SettingsField::with_id(format!("search-models-{provider}"), "搜索模型名称或 ID", cx)
        });
        field.update(cx, |field, cx| {
            field.full_width(true, cx);
            field.set_active(active, cx);
        });
        let id = provider.to_owned();
        let subscription = cx.subscribe(&field, move |this, _, _: &SettingsFieldEvent, cx| {
            if let Some(catalog) = this.catalogs.get_mut(&id) {
                catalog.page.index = 0;
                this.sync_models(cx);
                cx.notify();
            }
        });
        Self {
            field,
            clear: cx.focus_handle(),
            _subscription: subscription,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: &str, id: &str, name: &str) -> ModelInfo {
        ModelInfo {
            id: format!("{provider}::{id}"),
            provider_id: provider.into(),
            api_model_id: Some(id.into()),
            display_name: name.into(),
            context_window: 128_000,
            latency_ms: None,
            supports_vision: false,
            supports_image_generation: false,
        }
    }

    #[test]
    fn collapsed_catalog_counts_only_its_own_models_and_builds_no_rows() {
        let models = [
            model("a", "chat", "Chat"),
            model("a2", "chat", "Chat"),
            model("a", "code", "Code"),
        ];
        let page = ModelPage::build(&models, "a", false, "chat", 1);
        assert_eq!(page.total, 2);
        assert!(page.rows.is_empty());
        assert_eq!(page.index, 0);
        assert_eq!(ModelPage::build(&models, "a", true, "", 0).rows, [0, 2]);
    }

    #[test]
    fn search_is_scoped_to_provider_and_matches_display_or_raw_id() {
        let models = [
            model("one", "API::Chat", "Fast"),
            model("two", "API::Chat", "Fast"),
            model("one", "code", "Fast Code"),
        ];
        let search = |q| ModelPage::build(&models, "one", true, q, 0);
        assert_eq!(search("  api::CHAT ").rows, [0]);
        assert_eq!(search("fast").rows, [0, 2]);
        assert_eq!(search("one").matched, 0);
        assert_eq!(search("one").total, 2);
    }

    #[test]
    fn large_catalog_is_fully_reachable_and_refresh_clamps_the_page() {
        let models: Vec<_> = (0..1_201)
            .map(|i| model("p", &format!("chat-{i:04}"), "Chat"))
            .collect();
        let page = |i| ModelPage::build(&models, "p", true, "", i);
        let last = page(0).pages() - 1;
        assert!(page(0).has_next());
        assert!(!page(last).has_next());
        let rows: Vec<_> = (0..=last).flat_map(|i| page(i).rows).collect();
        assert_eq!(rows, (0..models.len()).collect::<Vec<_>>());
        let filtered = ModelPage::build(&models, "p", true, "1199", last);
        assert_eq!(filtered.rows, [1_199]);
        assert_eq!(filtered.index, 0);
        let smaller = ModelPage::build(&models[..PAGE_SIZE + 1], "p", true, "", last);
        assert_eq!(smaller.index, 1);
        assert_eq!(smaller.rows, [PAGE_SIZE]);
        let empty = ModelPage::build(&[], "p", true, "", last);
        assert_eq!(empty.index, 0);
        assert!(!empty.has_next());
    }
}
