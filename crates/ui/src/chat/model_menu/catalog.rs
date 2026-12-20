//! 菜单只保留展示所需的数据，不克隆服务商凭据。
use buddy_engine::models::{AppConfig, ModelInfo, ProviderConfig, raw_model_id};
use std::collections::BTreeSet;

/// 菜单中的一行
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    /// 模型 id
    pub id: String,
    /// 显示名
    pub name: String,
    /// 所属服务商的稳定 ID 和展示名称。
    pub provider_id: String,
    /// 行内展示的服务商名称。
    pub provider_name: String,
    /// 悬停时显示`Provider · 128K 上下文 · 230ms`
    pub detail: String,
    search_key: String,
}

/// v1 副标题：`{provider} · ` + `{N}K 上下文` + ` · ` + `{ms}ms`（缺项省略）
pub fn detail_text(provider: Option<&str>, context_window: u32, latency_ms: Option<u32>) -> String {
    let mut text = provider.map(|p| format!("{p} · ")).unwrap_or_default();
    if context_window > 0 {
        text.push_str(&format!(
            "{}K 上下文",
            (context_window as f64 / 1000.0).round() as u32
        ));
    }
    if context_window > 0 && latency_ms.is_some() {
        text.push_str(" · ");
    }
    if let Some(ms) = latency_ms {
        text.push_str(&format!("{ms}ms"));
    }
    text
}

/// 按服务商顺序列出所有模型，忽略孤立缓存。不同服务商可使用相同的原始 ID。
pub fn menu_rows(models: &[ModelInfo], providers: &[ProviderConfig]) -> Vec<ModelRow> {
    providers
        .iter()
        .flat_map(|provider| {
            models
                .iter()
                .filter(move |m| m.provider_id == provider.id)
                .map(move |model| ModelRow {
                    id: model.id.clone(),
                    name: if model.display_name.trim().is_empty() {
                        buddy_engine::models::raw_model_id(model).into()
                    } else {
                        model.display_name.clone()
                    },
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    search_key: format!(
                        "{}\n{}\n{}",
                        model.display_name,
                        raw_model_id(model),
                        provider.name
                    )
                    .to_lowercase(),
                    detail: detail_text(
                        Some(&provider.name),
                        model.context_window,
                        model.latency_ms,
                    ),
                })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Favorites,
    All,
    Provider { id: String, name: String },
}

impl Group {
    pub fn name(&self) -> &str {
        match self {
            Self::Favorites => "我的收藏",
            Self::All => "全部模型",
            Self::Provider { name, .. } => name,
        }
    }

    pub fn placeholder(&self) -> String {
        match self {
            Self::Favorites => "搜索收藏的模型…".into(),
            Self::All => "搜索模型或服务商…".into(),
            Self::Provider { name, .. } => format!("搜索 {name} 模型…"),
        }
    }
}

pub(super) struct Catalog {
    pub rows: Vec<ModelRow>,
    pub groups: Vec<Group>,
    pub selected: String,
    pub favorites: BTreeSet<String>,
}

impl Catalog {
    pub fn new(config: &AppConfig) -> Self {
        let mut groups = vec![Group::Favorites];
        if config.providers.len() != 1 {
            groups.push(Group::All);
        }
        groups.extend(config.providers.iter().map(|p| Group::Provider {
            id: p.id.clone(),
            name: p.name.clone(),
        }));
        Self {
            rows: menu_rows(&config.models, &config.providers),
            groups,
            selected: config.selected_model_id.clone(),
            favorites: config.favorite_model_ids.clone(),
        }
    }

    // 第一个非收藏分组始终能查看所有已配置的模型。
    pub const DEFAULT_GROUP: usize = 1;

    pub fn matches(&self, group: usize, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let member = match &self.groups[group] {
                    Group::Favorites => self.favorites.contains(&row.id),
                    Group::All => true,
                    Group::Provider { id, .. } => &row.provider_id == id,
                };
                (member && (query.is_empty() || row.search_key.contains(&query))).then_some(i)
            })
            .collect()
    }
}
