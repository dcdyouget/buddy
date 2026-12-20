//! 配置写入以最后成功版本为基底；菜单的即时选中反馈不进入后继写入快照。
use buddy_engine::models::AppConfig;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) struct ConfigSaveState {
    // 菜单写入在后台基于只读快照生成候选配置，主线程无需复制整个目录。
    committed: Arc<AppConfig>,
    optimistic_favorites: BTreeMap<String, (u64, bool)>,
    sequence: u64,
    optimistic_selection: Option<(u64, String)>,
}

impl ConfigSaveState {
    pub(super) fn new(config: AppConfig) -> Self {
        Self {
            committed: Arc::new(config),
            optimistic_favorites: BTreeMap::new(),
            sequence: 0,
            optimistic_selection: None,
        }
    }

    pub(super) fn reset(&mut self, config: AppConfig) {
        self.committed = Arc::new(config);
        self.optimistic_favorites.clear();
        self.optimistic_selection = None;
    }

    pub(super) fn begin(&mut self, selected: Option<String>) -> u64 {
        self.sequence += 1;
        if let Some(id) = selected {
            self.optimistic_selection = Some((self.sequence, id));
        }
        self.sequence
    }

    pub(super) fn begin_favorite(&mut self, id: String, enabled: bool) -> u64 {
        let sequence = self.begin(None);
        self.optimistic_favorites.insert(id, (sequence, enabled));
        sequence
    }

    pub(super) fn snapshot(&self) -> Arc<AppConfig> {
        self.committed.clone()
    }

    pub(super) fn config(&self) -> AppConfig {
        (*self.committed).clone()
    }

    /// 按实际写入顺序确认或回滚。后续尚未完成的菜单操作只覆盖界面，不污染保存基底。
    pub(super) fn finish_menu(
        &mut self,
        sequence: u64,
        saved: Option<AppConfig>,
    ) -> (String, BTreeSet<String>) {
        if let Some(config) = saved {
            self.committed = Arc::new(config);
        }
        self.optimistic_favorites
            .retain(|_, (pending, _)| *pending > sequence);
        self.optimistic_selection
            .take_if(|(pending, _)| *pending <= sequence);
        let exists = |id: &String| self.committed.models.iter().any(|m| &m.id == id);
        let selected = self
            .optimistic_selection
            .as_ref()
            .map(|(_, id)| id)
            .filter(|id| exists(id))
            .unwrap_or(&self.committed.selected_model_id)
            .clone();
        let mut favorites = self.committed.favorite_model_ids.clone();
        for (id, (_, enabled)) in &self.optimistic_favorites {
            if *enabled && exists(id) {
                favorites.insert(id.clone());
            } else {
                favorites.remove(id);
            }
        }
        (selected, favorites)
    }

    pub(super) fn complete(&mut self, sequence: u64, mut config: AppConfig) -> AppConfig {
        (config.selected_model_id, config.favorite_model_ids) =
            self.finish_menu(sequence, Some(config.clone()));
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::model_config::{ModelEdit, apply_model_edit};
    use buddy_engine::models::{ModelInfo, ProviderConfig};

    fn config() -> AppConfig {
        let mut config = AppConfig::default();
        config.providers.push(ProviderConfig {
            id: "p".into(),
            name: "测试".into(),
            base_url: "https://example.invalid".into(),
            api_key: "test".into(),
            catalog_synced: true,
            provider_type: "openai_compatible".into(),
            compat: None,
        });
        config.models = ["p::a", "p::b"]
            .into_iter()
            .map(|id| ModelInfo {
                id: id.into(),
                provider_id: "p".into(),
                api_model_id: Some(id.into()),
                display_name: id.into(),
                context_window: 128_000,
                latency_ms: None,
                supports_vision: false,
                supports_image_generation: false,
            })
            .collect();
        config.selected_model_id = "p::a".into();
        config
    }

    #[test]
    fn later_menu_feedback_cannot_erase_committed_capability() {
        let mut state = ConfigSaveState::new(config());
        let edit = state.begin(None);
        let candidate =
            apply_model_edit(&state.config(), &ModelEdit::SetVision("p::a".into(), true));
        let select = state.begin(Some("p::b".into()));
        let visible = state.complete(edit, candidate);
        assert_eq!(visible.selected_model_id, "p::b");
        assert!(visible.models[0].supports_vision);
        assert_eq!(state.config().selected_model_id, "p::a");
        assert!(state.config().models[0].supports_vision);
        let candidate = apply_model_edit(&state.config(), &ModelEdit::SetDefault("p::b".into()));
        let visible = state.complete(select, candidate);
        assert_eq!(visible.selected_model_id, "p::b");
        assert!(state.config().models[0].supports_vision);
        assert!(state.optimistic_selection.is_none());
    }

    #[test]
    fn provider_addition_survives_later_model_selection() {
        let mut state = ConfigSaveState::new(config());
        let add = state.begin(None);
        let mut candidate = state.config();
        let mut extra = candidate.providers[0].clone();
        extra.id = "new".into();
        candidate.providers.push(extra);
        let select = state.begin(Some("p::b".into()));
        state.complete(add, candidate);
        let candidate = apply_model_edit(&state.config(), &ModelEdit::SetDefault("p::b".into()));
        state.complete(select, candidate);
        assert_eq!(state.config().providers.len(), 2);
        assert_eq!(state.config().selected_model_id, "p::b");
    }

    #[test]
    fn queued_selection_feedback_stays_at_latest_item() {
        let mut state = ConfigSaveState::new(config());
        let first = state.begin(Some("p::b".into()));
        let last = state.begin(Some("p::a".into()));
        let first_config = apply_model_edit(&state.config(), &ModelEdit::SetDefault("p::b".into()));
        assert_eq!(
            state.complete(first, first_config).selected_model_id,
            "p::a"
        );
        let last_config = apply_model_edit(&state.config(), &ModelEdit::SetDefault("p::a".into()));
        assert_eq!(state.complete(last, last_config).selected_model_id, "p::a");
        assert_eq!(state.config().selected_model_id, "p::a");
    }

    #[test]
    fn pending_favorites_are_visible_but_do_not_leak_into_earlier_saves() {
        let mut state = ConfigSaveState::new(config());
        let edit = state.begin(None);
        let change = state.begin_favorite("p::b".into(), true);
        let select = state.begin(Some("p::b".into()));
        let candidate = apply_model_edit(
            &state.snapshot(),
            &ModelEdit::SetVision("p::a".into(), true),
        );
        let visible = state.complete(edit, candidate);
        assert!(visible.favorite_model_ids.contains("p::b"));
        assert_eq!(visible.selected_model_id, "p::b");
        assert!(state.snapshot().favorite_model_ids.is_empty());
        let favorite = apply_model_edit(
            &state.snapshot(),
            &ModelEdit::SetFavorite("p::b".into(), true),
        );
        let (selected, ids) = state.finish_menu(change, Some(favorite));
        assert_eq!(selected, "p::b");
        assert!(ids.contains("p::b"));
        // 选择写入失败时，回退到最后一次成功的选择，并保留已保存的收藏和模型参数。
        let (selected, ids) = state.finish_menu(select, None);
        assert_eq!(selected, "p::a");
        assert!(ids.contains("p::b"));
        assert!(state.snapshot().models[0].supports_vision);
    }

    #[test]
    fn favorite_rollback_keeps_later_actions_for_the_same_and_other_models() {
        let mut state = ConfigSaveState::new(config());
        let add = state.begin_favorite("p::a".into(), true);
        let remove = state.begin_favorite("p::a".into(), false);
        let other = state.begin_favorite("p::b".into(), true);
        let added = apply_model_edit(
            &state.snapshot(),
            &ModelEdit::SetFavorite("p::a".into(), true),
        );
        let (_, ids) = state.finish_menu(add, Some(added));
        assert_eq!(ids, ["p::b".to_owned()].into());
        let (_, ids) = state.finish_menu(remove, None);
        assert_eq!(ids, ["p::a".to_owned(), "p::b".to_owned()].into());
        let (_, ids) = state.finish_menu(other, None);
        assert_eq!(ids, ["p::a".to_owned()].into());
        assert!(state.optimistic_favorites.is_empty());
    }

    #[test]
    fn refreshed_catalog_cannot_resurrect_removed_menu_targets() {
        let mut state = ConfigSaveState::new(config());
        let refresh = state.begin(None);
        state.begin(Some("p::b".into()));
        state.begin_favorite("p::b".into(), true);
        let mut smaller = state.config();
        smaller.models.pop();
        let visible = state.complete(refresh, smaller);
        assert_eq!(visible.selected_model_id, "p::a");
        assert!(visible.favorite_model_ids.is_empty());
    }
}
