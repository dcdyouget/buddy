//! 提交连接并自动获取该服务商的全部模型。
use super::panel::{AddProviderPanel, ProviderEvent};
use crate::chat_bridge::spawn_engine;
use gpui::Context;
use std::time::{SystemTime, UNIX_EPOCH};

impl AddProviderPanel {
    pub(super) fn using_manual_id(&self, cx: &gpui::App) -> bool {
        self.form.error.is_some() && !self.manual_id.read(cx).text(cx).trim().is_empty()
    }

    /// 唯一提交入口。网络成功直接进入写盘队列，不再呈现中间选择步骤。
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.saving || !self.form.ready() {
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let custom_id = format!("custom-{stamp}");
        if self.using_manual_id(cx) {
            let id = self.manual_id.read(cx).text(cx);
            if let Some(submission) = self.form.manual_submission(&id, custom_id) {
                cx.emit(ProviderEvent::Submit(submission));
            }
            return;
        }
        let Some(request) = self.form.begin_fetch() else {
            return;
        };
        let work = spawn_engine(cx, async move {
            buddy_engine::providers::fetch_live_models(
                &request.url,
                &request.key,
                &request.protocol,
            )
            .await
        });
        cx.spawn(async move |panel, cx| {
            let result = work
                .await
                .map_err(|reason| crate::settings::model_list::request_error(&reason).to_owned());
            let _ = panel.update(cx, |this, cx| {
                if !this.active || this.form.revision != request.revision {
                    return;
                }
                if let Some(submission) =
                    this.form.receive_fetch(request.revision, result, custom_id)
                {
                    cx.emit(ProviderEvent::Submit(submission));
                } else {
                    this.focus_nav.scroll.scroll_to_bottom();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn sync_compat_selects(&mut self, cx: &mut Context<Self>) {
        let thinking_index = super::panel_init::THINKING_OPTIONS
            .iter()
            .position(|(value, _)| *value == self.form.thinking_format)
            .unwrap_or(0);
        let max_index = ["max_tokens", "max_completion_tokens"]
            .iter()
            .position(|item| *item == self.form.max_tokens_field)
            .unwrap_or(0);
        self.thinking_select
            .update(cx, |select, cx| select.set_selected(thinking_index, cx));
        self.max_tokens_select
            .update(cx, |select, cx| select.set_selected(max_index, cx));
    }
}
