//! 服务商级目录同步。成功后将整个目录交给串行保存队列。
use super::*;
use crate::settings::{
    provider_form::ProviderSubmission,
    provider_merge::{clean_catalog, same_connection},
};
use std::time::Instant;

pub(super) struct Catalog {
    pub toggle: FocusHandle,
    pub refresh: FocusHandle,
    pub expanded: bool,
    pub filter: Option<Filter>,
    pub previous: FocusHandle,
    pub next: FocusHandle,
    pub page: ModelPage,
    pub state: State,
}

#[derive(Clone, Copy)]
pub(super) enum State {
    Idle,
    Loading(Instant),
    Failed(&'static str),
    Saving,
    Updated,
}

impl Catalog {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            toggle: cx.focus_handle(),
            refresh: cx.focus_handle(),
            expanded: false,
            filter: None,
            previous: cx.focus_handle(),
            next: cx.focus_handle(),
            page: ModelPage::default(),
            state: State::Idle,
        }
    }
}

pub(crate) fn request_error(error: &str) -> &'static str {
    // 错误可能有服务商返回的正文、请求 URL 或密钥，不展示原文。
    if error.starts_with("HTTP 401:") || error.starts_with("HTTP 403:") {
        "没有访问权限，请检查密钥或账户权限"
    } else if error.starts_with("HTTP 429:") {
        "请求过于频繁，请稍后重试"
    } else if error.starts_with("HTTP 404:") || error.starts_with("HTTP 405:") {
        "服务商未提供模型列表，请检查接口地址"
    } else {
        "获取失败，请检查网络或接口后重试"
    }
}

impl ModelListView {
    pub(crate) fn is_syncing(&self) -> bool {
        self.catalogs
            .values()
            .any(|c| matches!(c.state, State::Loading(_) | State::Saving))
    }

    pub(crate) fn catalog_saved(&mut self, id: &str, saved: bool, cx: &mut Context<Self>) {
        if let Some(catalog) = self.catalogs.get_mut(id)
            && matches!(catalog.state, State::Saving)
        {
            catalog.state = if saved {
                State::Updated
            } else {
                State::Failed("保存失败，已保留原目录")
            };
            cx.notify();
        }
    }

    pub(super) fn sync_catalogs(&mut self, next: &AppConfig, cx: &mut Context<Self>) {
        self.catalogs.retain(|id, _| {
            let old = self.config.providers.iter().find(|p| p.id == *id);
            let new = next.providers.iter().find(|p| p.id == *id);
            old.zip(new).is_some_and(|(a, b)| same_connection(a, b))
        });
        for p in &next.providers {
            self.catalogs
                .entry(p.id.clone())
                .or_insert_with(|| Catalog::new(cx));
        }
    }

    pub(super) fn refresh(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(provider) = self.config.providers.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let Some(catalog) = self.catalogs.get_mut(id) else {
            return;
        };
        if matches!(catalog.state, State::Loading(_) | State::Saving) {
            return;
        }
        let started = Instant::now();
        catalog.state = State::Loading(started);
        let request = crate::chat_bridge::spawn_engine(cx, async move {
            let result = buddy_engine::providers::fetch_live_models(
                &provider.base_url,
                &provider.api_key,
                &provider.provider_type,
            )
            .await;
            (provider, result)
        });
        cx.spawn(async move |list, cx| {
            let (provider, result) = request.await;
            let _ = list.update(cx, |list, cx| {
                let Some(catalog) = list.catalogs.get_mut(&provider.id) else {
                    return;
                };
                if !matches!(catalog.state, State::Loading(token) if token == started) {
                    return;
                }
                catalog.state = match result.map(clean_catalog) {
                    Ok(models) if !models.is_empty() => {
                        cx.emit(ModelEdit::SyncCatalog(ProviderSubmission {
                            provider,
                            models,
                        }));
                        State::Saving
                    }
                    Ok(_) => State::Failed("未返回模型，已保留原目录"),
                    Err(error) => State::Failed(request_error(&error)),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
