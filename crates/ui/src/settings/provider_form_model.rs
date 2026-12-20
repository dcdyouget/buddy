//! ProviderForm 的模型、异步结果与提交扩展。

use buddy_engine::models::{CompatConfig, ModelInfo, ProviderConfig};

use super::super::provider_presets::{CUSTOM_PRESET_ID, ProviderPreset, preset};
use super::{Busy, EMPTY_MODELS_ERROR, ProviderForm, ProviderRequest, ProviderSubmission};

impl ProviderForm {
    /// 添加服务商时一次请求完整目录，不需要先选模型。
    pub fn begin_fetch(&mut self) -> Option<ProviderRequest> {
        if !self.ready() {
            return None;
        }
        self.error = None;
        self.busy = Busy::Fetch;
        Some(self.request())
    }

    /// 只把当前连接的有效响应交给保存队列。换厂商、编辑凭据和取消都使旧响应失效。
    pub fn receive_fetch(
        &mut self,
        revision: u64,
        result: Result<Vec<ModelInfo>, String>,
        custom_id: String,
    ) -> Option<ProviderSubmission> {
        if revision != self.revision || self.busy != Busy::Fetch {
            return None;
        }
        self.busy = Busy::Idle;
        match result {
            Ok(models) => self.submission(models, custom_id),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// 部分网关只有聊天接口。仅在目录请求失败后允许手动指定 API 模型 ID。
    pub fn manual_submission(
        &mut self,
        value: &str,
        custom_id: String,
    ) -> Option<ProviderSubmission> {
        let id = value.trim();
        if !self.ready()
            || self.error.is_none()
            || id.is_empty()
            || id.chars().any(char::is_control)
        {
            return None;
        }
        let model = ModelInfo {
            id: id.to_owned(),
            provider_id: String::new(),
            api_model_id: Some(id.to_owned()),
            display_name: id.to_owned(),
            context_window: buddy_engine::models::get_context_window(id),
            latency_ms: None,
            supports_vision: false,
            supports_image_generation: false,
        };
        self.submission(vec![model], custom_id)
    }

    fn submission(
        &mut self,
        models: Vec<ModelInfo>,
        custom_id: String,
    ) -> Option<ProviderSubmission> {
        if !self.ready() {
            return None;
        }
        let mut models = super::super::provider_merge::clean_catalog(models);
        if models.is_empty() {
            self.error = Some(EMPTY_MODELS_ERROR.into());
            return None;
        }
        let is_custom = self.preset.as_deref() == Some(CUSTOM_PRESET_ID);
        let provider_id = if is_custom {
            if custom_id.trim().is_empty() {
                return None;
            }
            custom_id
        } else {
            self.preset.clone()?
        };
        let selected_preset = if is_custom {
            None
        } else {
            Some(preset(&provider_id)?)
        };
        let provider_name = selected_preset
            .map(|item| item.name.to_string())
            .unwrap_or_else(|| {
                let name = self.name.trim();
                if name.is_empty() {
                    reqwest::Url::parse(self.url.trim())
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_else(|| "自定义服务".to_owned())
                } else {
                    name.to_owned()
                }
            });
        let protocol = selected_preset
            .map(|item| item.protocol.to_string())
            .unwrap_or_else(|| self.protocol.clone());
        for model in &mut models {
            model.provider_id = provider_id.clone();
            if protocol == "anthropic" {
                model.supports_image_generation = false;
            }
        }
        let compat = if is_custom {
            self.compat_edited.then(|| self.compat_config())
        } else {
            Some(self.compat_config_for_preset(selected_preset?))
        };
        let provider = ProviderConfig {
            id: provider_id,
            name: provider_name,
            base_url: self.url.trim().trim_end_matches('/').to_owned(),
            api_key: self.key.trim().to_owned(),
            catalog_synced: true,
            provider_type: protocol,
            compat,
        };
        self.error = None;
        self.busy = Busy::Save;
        Some(ProviderSubmission { provider, models })
    }

    /// 保存失败时恢复可编辑状态并保留全部表单输入。
    pub fn receive_save(&mut self, result: Result<(), String>) {
        self.busy = Busy::Idle;
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    fn compat_config(&self) -> CompatConfig {
        CompatConfig {
            thinking_format: (!self.thinking_format.is_empty())
                .then(|| self.thinking_format.clone()),
            max_tokens_field: (!self.max_tokens_field.is_empty())
                .then(|| self.max_tokens_field.clone()),
            supports_stream_options_usage: None,
            supports_reasoning_effort: None,
            supports_store: None,
            supports_developer_role: None,
            supports_temperature: None,
            supports_long_cache_retention: None,
            supports_tools: None,
        }
    }

    fn compat_config_for_preset(&self, preset: &ProviderPreset) -> CompatConfig {
        CompatConfig {
            thinking_format: (!preset.thinking_format.is_empty())
                .then(|| preset.thinking_format.to_string()),
            max_tokens_field: (!preset.max_tokens_field.is_empty())
                .then(|| preset.max_tokens_field.to_string()),
            supports_stream_options_usage: None,
            supports_reasoning_effort: None,
            supports_store: None,
            supports_developer_role: None,
            supports_temperature: None,
            supports_long_cache_retention: None,
            supports_tools: None,
        }
    }
}
