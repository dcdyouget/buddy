//! 配置内模型 ID 的唯一性与兼容迁移。
//!
//! 同一模型名称可以由不同 Provider 提供。配置和 UI 因此使用
//! `<provider_id>::<raw_model_id>` 作为模型 ID；`api_model_id` 保存真正发往 API 的原始值。

use super::{AppConfig, ModelInfo};

pub const MODEL_ID_SEPARATOR: &str = "::";

/// 返回存储在配置和前端状态中的模型 ID。
///
/// 此函数只接收 API 原始模型 ID；归一化的幂等性由 `api_model_id` 保证，
/// 不通过字符串前缀猜测，避免原始 ID 本身含有 `::` 时误判。
pub fn scoped_model_id(provider_id: &str, raw_model_id: &str) -> String {
    format!("{provider_id}{MODEL_ID_SEPARATOR}{raw_model_id}")
}

/// 获取发送给 Provider API 的原始模型 ID。
///
/// 旧配置中的裸模型 ID 原样返回，保证迁移前的配置仍可调用。
pub fn raw_model_id(model: &ModelInfo) -> &str {
    model.api_model_id.as_deref().unwrap_or(&model.id)
}

/// 将旧配置的裸模型 ID 迁移为 Provider 作用域 ID。
///
/// 保留有效的当前选择。旧配置曾允许停用所有模型，这种情况下回到首个可用模型。
pub fn normalize_model_ids(config: &mut AppConfig) {
    let previous = &config.selected_model_id;
    let mut selected = None;
    let mut raw_match = None;
    let mut first = None;
    for model in &mut config.models {
        let raw = raw_model_id(model).to_owned();
        let scoped = scoped_model_id(&model.provider_id, &raw);
        if config.providers.iter().any(|p| p.id == model.provider_id) {
            first.get_or_insert_with(|| scoped.clone());
            if !previous.is_empty() && (*previous == model.id || *previous == scoped) {
                selected.get_or_insert_with(|| scoped.clone());
            } else if *previous == raw {
                raw_match.get_or_insert_with(|| scoped.clone());
            }
        }
        model.id = scoped;
        model.api_model_id = Some(raw);
    }
    config.selected_model_id = selected.or(raw_match).or(first).unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProviderConfig, Theme};

    fn model(provider_id: &str, id: &str) -> ModelInfo {
        ModelInfo {
            id: id.to_string(),
            provider_id: provider_id.to_string(),
            api_model_id: None,
            display_name: id.to_string(),
            context_window: 128_000,
            latency_ms: None,
            supports_vision: false,
            supports_image_generation: false,
        }
    }

    fn provider(id: &str) -> ProviderConfig {
        ProviderConfig {
            id: id.to_string(),
            name: id.to_string(),
            base_url: "https://example.com".to_string(),
            api_key: "key".to_string(),
            catalog_synced: true,
            provider_type: "openai_compatible".to_string(),
            compat: None,
        }
    }

    #[test]
    fn scopes_same_raw_model_for_each_provider_and_keeps_settings() {
        let mut config = AppConfig {
            font_size: 14,
            theme: Theme::Light,
            hotkey: "CmdOrCtrl+J".to_string(),
            send_with_modifier: false,
            providers: vec![provider("openai"), provider("relay")],
            models: vec![model("openai", "gpt-4o"), model("relay", "gpt-4o")],
            favorite_model_ids: Default::default(),
            selected_model_id: "gpt-4o".to_string(),
            auto_start: false,
            allowed_paths: vec![],
            mcp_servers: vec![],
            websearch_backend: Default::default(),
        };

        normalize_model_ids(&mut config);

        assert_eq!(config.models[0].id, "openai::gpt-4o");
        assert_eq!(config.models[1].id, "relay::gpt-4o");
        assert_eq!(config.selected_model_id, "openai::gpt-4o");
        assert_eq!(raw_model_id(&config.models[1]), "gpt-4o");
        assert_eq!(config.models[0].api_model_id.as_deref(), Some("gpt-4o"));
    }

    #[test]
    fn normalization_is_idempotent() {
        let mut config = AppConfig {
            font_size: 14,
            theme: Theme::Light,
            hotkey: "CmdOrCtrl+J".to_string(),
            send_with_modifier: false,
            providers: vec![provider("openai")],
            models: vec![model("openai", "openai::gpt-4o")],
            favorite_model_ids: Default::default(),
            selected_model_id: "openai::gpt-4o".to_string(),
            auto_start: false,
            allowed_paths: vec![],
            mcp_servers: vec![],
            websearch_backend: Default::default(),
        };

        normalize_model_ids(&mut config);
        let once = serde_json::to_value(&config).unwrap();
        normalize_model_ids(&mut config);

        assert_eq!(serde_json::to_value(&config).unwrap(), once);
    }

    #[test]
    fn preserves_raw_model_ids_that_look_like_scoped_ids() {
        let raw_id = "openai::special";
        let mut config = AppConfig {
            font_size: 14,
            theme: Theme::Light,
            hotkey: "CmdOrCtrl+J".to_string(),
            send_with_modifier: false,
            providers: vec![provider("openai")],
            models: vec![model("openai", raw_id)],
            favorite_model_ids: Default::default(),
            selected_model_id: raw_id.to_string(),
            auto_start: false,
            allowed_paths: vec![],
            mcp_servers: vec![],
            websearch_backend: Default::default(),
        };

        normalize_model_ids(&mut config);

        assert_eq!(config.models[0].id, "openai::openai::special");
        assert_eq!(raw_model_id(&config.models[0]), raw_id);
        assert_eq!(config.selected_model_id, "openai::openai::special");
        let once = serde_json::to_value(&config).unwrap();
        normalize_model_ids(&mut config);
        assert_eq!(serde_json::to_value(&config).unwrap(), once);
    }

    #[test]
    fn legacy_empty_or_invalid_selection_uses_a_cached_model_with_a_provider() {
        let mut config = AppConfig::default();
        config.providers.push(provider("service"));
        config.models = vec![
            model("deleted", "obsolete"),
            model("service", "first"),
            model("service", "second"),
        ];
        normalize_model_ids(&mut config);
        assert_eq!(config.selected_model_id, "service::first");
        config.selected_model_id = "deleted::obsolete".into();
        normalize_model_ids(&mut config);
        assert_eq!(config.selected_model_id, "service::first");
        config.selected_model_id = "service::second".into();
        normalize_model_ids(&mut config);
        assert_eq!(config.selected_model_id, "service::second");
    }
}
