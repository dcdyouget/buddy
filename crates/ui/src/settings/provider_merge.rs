//! 同步单个服务商的完整模型目录。其他服务商和同 ID 模型的本地参数保持不变。
use super::provider_form::ProviderSubmission;
use buddy_engine::models::{
    AppConfig, ModelInfo, ProviderConfig, normalize_model_ids, raw_model_id, scoped_model_id,
};
use std::collections::{HashMap, HashSet};

pub(super) fn same_connection(a: &ProviderConfig, b: &ProviderConfig) -> bool {
    a.id == b.id
        && a.base_url == b.base_url
        && a.api_key == b.api_key
        && a.provider_type == b.provider_type
}

/// 服务商返回的原始 ID 可能包含 ::，作用域只在写入本地配置时添加。
pub(super) fn clean_catalog(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let mut seen = HashSet::new();
    models
        .into_iter()
        .filter_map(|mut model| {
            let raw = raw_model_id(&model).trim().to_owned();
            if raw.is_empty() || !seen.insert(raw.clone()) {
                return None;
            }
            if model.display_name.trim().is_empty() {
                model.display_name = raw.clone();
            }
            model.api_model_id = Some(raw);
            Some(model)
        })
        .collect()
}

/// 新增、修改连接和刷新都通过同一处合并。失败或空结果不能清空已有目录。
pub fn merge_provider(config: &AppConfig, submission: &ProviderSubmission) -> AppConfig {
    let mut next = config.clone();
    let models = clean_catalog(submission.models.clone());
    if models.is_empty() {
        return next;
    }
    normalize_model_ids(&mut next);
    let mut provider = submission.provider.clone();
    let id = provider.id.clone();
    provider.catalog_synced = true;
    if let Some(old) = next.providers.iter_mut().find(|p| p.id == id) {
        *old = provider;
    } else {
        next.providers.push(provider);
    }
    let mut old: HashMap<_, _> = next
        .models
        .iter()
        .filter(|m| m.provider_id == id)
        .map(|m| (m.id.clone(), m.clone()))
        .collect();
    let was_current = old.contains_key(&next.selected_model_id);
    let mut catalog = Vec::with_capacity(models.len());
    for mut model in models {
        let scoped = scoped_model_id(&id, raw_model_id(&model));
        if let Some(saved) = old.remove(&scoped) {
            model = saved;
        }
        model.id = scoped;
        model.provider_id = id.clone();
        if submission.provider.provider_type == "anthropic" {
            model.supports_image_generation = false;
        }
        catalog.push(model);
    }
    if next.selected_model_id.is_empty()
        || (was_current && !catalog.iter().any(|m| m.id == next.selected_model_id))
    {
        next.selected_model_id = catalog[0].id.clone();
    }
    let start = next
        .models
        .iter()
        .position(|m| m.provider_id == id)
        .unwrap_or(next.models.len());
    next.models.retain(|m| m.provider_id != id);
    next.models.splice(start..start, catalog);
    // old 中剩下的只有该服务商本次下架的模型。
    next.favorite_model_ids.retain(|id| !old.contains_key(id));
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use buddy_engine::models::{CompatConfig, ModelInfo, ProviderConfig, Theme};

    fn model(provider_id: &str, id: &str, raw: Option<&str>) -> ModelInfo {
        ModelInfo {
            id: id.to_string(),
            provider_id: provider_id.to_string(),
            api_model_id: raw.map(str::to_string),
            display_name: format!("display-{id}"),
            context_window: 128_000,
            latency_ms: None,
            supports_vision: false,
            supports_image_generation: false,
        }
    }

    fn config() -> AppConfig {
        AppConfig {
            font_size: 14,
            theme: Theme::Light,
            hotkey: "CmdOrCtrl+J".to_string(),
            send_with_modifier: false,
            providers: vec![ProviderConfig {
                id: "old".to_string(),
                name: "旧服务".to_string(),
                base_url: "https://old".to_string(),
                api_key: "old-key".to_string(),
                catalog_synced: true,
                provider_type: "openai_compatible".to_string(),
                compat: None,
            }],
            models: vec![model("old", "old-model", None)],
            favorite_model_ids: Default::default(),
            selected_model_id: "old-model".to_string(),
            auto_start: true,
            websearch_backend: Default::default(),
            allowed_paths: vec!["/tmp".to_string()],
            mcp_servers: Vec::new(),
        }
    }

    fn submission(models: Vec<ModelInfo>) -> ProviderSubmission {
        ProviderSubmission {
            provider: ProviderConfig {
                id: "new".to_string(),
                name: "新服务".to_string(),
                base_url: "https://new".to_string(),
                api_key: "new-key".to_string(),
                catalog_synced: true,
                provider_type: "openai_compatible".to_string(),
                compat: Some(CompatConfig::default()),
            },
            models,
        }
    }

    #[test]
    fn merge_preserves_existing_config_and_scopes_raw_ids_without_splitting() {
        let result = merge_provider(
            &config(),
            &submission(vec![
                model("ignored", "same", Some("same")),
                model("ignored", "raw::id", Some("raw::id")),
            ]),
        );
        assert!(result.auto_start);
        assert_eq!(result.allowed_paths, vec!["/tmp".to_string()]);
        assert_eq!(result.models.len(), 3);
        assert!(result.models.iter().any(|model| model.id == "new::raw::id"));
        assert_eq!(result.selected_model_id, "old::old-model");
        assert_eq!(result.models[1].id, "new::same");
    }

    #[test]
    fn a_full_refresh_reconciles_removed_models_and_preserves_local_settings() {
        let mut current = config();
        current.models[0].context_window = 32_768;
        current.favorite_model_ids =
            ["old::old-model".to_string(), "old::obsolete".to_string()].into();
        current.models.push(model("old", "obsolete", None));
        let mut update = submission(vec![
            model("old", "old-model", None),
            model("old", "new", None),
            model("old", "new", None),
            model("old", "  ", None),
        ]);
        update.provider.id = "old".into();
        let result = merge_provider(&current, &update);
        assert_eq!(result.providers.len(), 1);
        assert_eq!(result.providers[0].api_key, "new-key");
        assert_eq!(result.models.len(), 2);
        assert_eq!(result.models[0].context_window, 32_768);
        assert_eq!(
            result.favorite_model_ids,
            ["old::old-model".to_string()].into()
        );
        assert_eq!(result.selected_model_id, "old::old-model");
        assert_eq!(result.models[1].id, "old::new");
        update.models.remove(0);
        let result = merge_provider(&result, &update);
        assert_eq!(result.selected_model_id, "old::new");
        assert!(result.favorite_model_ids.is_empty());
        assert_eq!(result.models.len(), 1);
    }

    #[test]
    fn an_empty_refresh_or_late_response_cannot_replace_a_connection() {
        use super::super::model_config::{ModelEdit, apply_model_edit};
        let current = config();
        let mut update = submission(vec![model("old", "new", None)]);
        update.provider.id = "old".into();
        let stale = apply_model_edit(&current, &ModelEdit::SyncCatalog(update.clone()));
        assert_eq!(stale.providers[0].api_key, "old-key");
        assert_eq!(stale.models.len(), 1);
        update.models.clear();
        assert_eq!(
            serde_json::to_value(merge_provider(&current, &update)).unwrap(),
            serde_json::to_value(current).unwrap()
        );
    }

    #[test]
    fn same_model_on_two_services_has_independent_identity_and_settings() {
        let mut current = config();
        current.models[0].supports_vision = true;
        let next = merge_provider(&current, &submission(vec![model("", "old-model", None)]));
        assert_eq!(
            next.models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["old::old-model", "new::old-model"]
        );
        assert!(next.models[0].supports_vision);
        assert!(!next.models[1].supports_vision);
        assert_eq!(next.selected_model_id, "old::old-model");
    }

    #[test]
    fn first_service_provides_a_default_and_a_complete_catalog() {
        let result = merge_provider(
            &AppConfig::default(),
            &submission(vec![
                model("", "x", Some("  alpha ")),
                model("", "y", Some("beta")),
                model("", "z", Some("alpha")),
            ]),
        );
        assert_eq!(result.selected_model_id, "new::alpha");
        assert_eq!(result.models.len(), 2);
        assert_eq!(raw_model_id(&result.models[1]), "beta");
        assert!(result.providers[0].catalog_synced);
        let serialized = serde_json::to_value(&result.providers[0]).unwrap();
        assert!(serialized.get("enabled_model_ids").is_none());
    }
}
