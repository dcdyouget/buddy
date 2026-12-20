//! 已保存模型的纯配置变换。
//!
//! 模型 ID 是配置中的完整作用域 ID。这里始终按 `ModelInfo.provider_id` 找到
//! Provider，再比较完整 ID；原始模型 ID 可能包含 `::`，不能从字符串猜测归属。

use super::provider_form::ProviderSubmission;
use buddy_engine::models::AppConfig;

/// 支持的模型编辑操作。
#[derive(Clone, Debug)]
pub enum ModelEdit {
    /// 整体同步一个服务商，提交前校验连接快照。
    SyncCatalog(ProviderSubmission),
    /// 将一个已存在的模型设为默认模型。
    SetDefault(String),
    /// 保存收藏的目标状态，连续操作时不依赖前一次是否写入成功。
    SetFavorite(String, bool),
    /// 更新上下文窗口 token 数。
    SetContext(String, u32),
    /// 更新图片输入能力。
    SetVision(String, bool),
    /// 更新图片生成能力；只有 OpenAI 兼容 Provider 可以开启。
    SetImageGeneration(String, bool),
}

/// 应用一次模型编辑，返回新的配置，不修改传入的配置。
///
/// 找不到模型、所属 Provider 或不允许的能力变更时返回内容相同的克隆，
/// 这样调用方可以把未知事件安全地当作 no-op 处理。
pub fn apply_model_edit(config: &AppConfig, edit: &ModelEdit) -> AppConfig {
    let model_id = match edit {
        ModelEdit::SyncCatalog(submission) => {
            if config
                .providers
                .iter()
                .any(|p| super::provider_merge::same_connection(p, &submission.provider))
            {
                return super::provider_merge::merge_provider(config, submission);
            }
            return config.clone();
        }
        ModelEdit::SetDefault(id)
        | ModelEdit::SetFavorite(id, _)
        | ModelEdit::SetContext(id, _)
        | ModelEdit::SetVision(id, _)
        | ModelEdit::SetImageGeneration(id, _) => id,
    };

    let mut next = config.clone();
    let Some(model_index) = next.models.iter().position(|model| model.id == *model_id) else {
        return next;
    };
    let provider_id = next.models[model_index].provider_id.clone();
    let Some(provider_index) = next
        .providers
        .iter()
        .position(|provider| provider.id == provider_id)
    else {
        return next;
    };

    match edit {
        ModelEdit::SyncCatalog(_) => unreachable!("handled before existing model lookup"),
        ModelEdit::SetDefault(_) => {
            next.selected_model_id = model_id.clone();
        }
        ModelEdit::SetFavorite(_, enabled) => {
            if *enabled {
                next.favorite_model_ids.insert(model_id.clone());
            } else {
                next.favorite_model_ids.remove(model_id);
            }
        }
        ModelEdit::SetContext(_, value) => {
            next.models[model_index].context_window = *value;
        }
        ModelEdit::SetVision(_, value) => {
            next.models[model_index].supports_vision = *value;
        }
        ModelEdit::SetImageGeneration(_, value) => {
            if next.providers[provider_index].provider_type == "openai_compatible" {
                next.models[model_index].supports_image_generation = *value;
            } else if !*value {
                // Disabling remains safe for a Provider that cannot enable this feature.
                next.models[model_index].supports_image_generation = false;
            }
        }
    }

    next
}

/// 返回 v1 的上下文窗口选项，并保留当前值的精确 token 数。
pub fn context_options(value: u32) -> Vec<u32> {
    let mut options = vec![128_000, 256_000, 512_000, 1_000_000];
    if !options.contains(&value) {
        options.push(value);
    }
    options.sort_unstable();
    options
}

/// 按 v1 的标签格式展示上下文窗口大小。
pub fn format_context(value: u32) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f32 / 1_000_000.0)
    } else {
        format!("{}K", (value as f64 / 1_000.0).round() as u32)
    }
}
