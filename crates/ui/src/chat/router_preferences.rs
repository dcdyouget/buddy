//! 外观、字号与热键按字段增量复用配置队列，保存成功后才发布（与当前 v1 一致）。
use super::*;
use crate::settings::PreferenceKind;
use buddy_engine::models::{Theme, WebSearchBackend};

#[derive(Clone)]
pub(super) enum Preference {
    Hotkey(String),
    SendWithModifier(bool),
    Theme(Theme),
    FontSize(u32),
    WebSearchBackend(WebSearchBackend),
}

impl Preference {
    fn is_hotkey(&self) -> bool {
        matches!(self, Self::Hotkey(_))
    }

    fn kind(&self) -> PreferenceKind {
        match self {
            Self::SendWithModifier(_) => PreferenceKind::SendKey,
            Self::Hotkey(_) => PreferenceKind::Hotkey,
            Self::Theme(_) => PreferenceKind::Theme,
            Self::FontSize(_) => PreferenceKind::FontSize,
            Self::WebSearchBackend(_) => PreferenceKind::WebSearchBackend,
        }
    }

    fn apply(&self, config: &AppConfig) -> AppConfig {
        let mut next = config.clone();
        match self {
            Self::SendWithModifier(value) => next.send_with_modifier = *value,
            Self::Hotkey(value) => next.hotkey = value.clone(),
            Self::Theme(value) => next.theme = value.clone(),
            Self::FontSize(value) => next.font_size = *value,
            Self::WebSearchBackend(value) => next.websearch_backend = *value,
        }
        next
    }
}

impl PageRouter {
    pub(super) fn save_preference(&mut self, edit: Preference, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        settings.update(cx, |view, cx| {
            view.set_preference_saving(edit.kind(), true, cx)
        });
        let previous = self.config_save.take();
        let state = self.config_save_state.clone();
        let sequence = state.borrow_mut().begin(None);
        let engine = self.engine.clone();
        let hotkey_updater = self.hotkey_updater.clone();
        let (completed, completion) = tokio::sync::oneshot::channel();
        cx.spawn(async move |router, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            // 在前项完成后才取基底，避免主题、热键与模型保存互相覆盖。
            let baseline = state.borrow().config();
            let candidate = edit.apply(&baseline);
            // 注册新键失败时既不写盘也不注销旧键；写盘失败再恢复旧注册。
            let registration = if edit.is_hotkey() {
                cx.update(|_| match &hotkey_updater {
                    Some(update) => update(&candidate.hotkey),
                    None => Ok(()),
                })
            } else {
                Ok(())
            };
            if let Err(error) = registration {
                let _ = settings.update(cx, |view, cx| {
                    view.preference_failed(PreferenceKind::Hotkey, error, cx)
                });
                let _ = completed.send(());
                return;
            }
            let to_save = candidate.clone();
            let work =
                cx.update(|cx| spawn_engine(cx, async move { engine.save_config(to_save).await }));
            match work.await {
                Ok(()) => {
                    let visible = state.borrow_mut().complete(sequence, candidate);
                    let _ = router.update(cx, |router, cx| router.publish_config(visible, cx));
                    let _ = settings.update(cx, |view, cx| {
                        view.set_preference_saving(edit.kind(), false, cx)
                    });
                }
                Err(error) => {
                    let rollback = if edit.is_hotkey() {
                        cx.update(|_| match &hotkey_updater {
                            Some(update) => update(&baseline.hotkey),
                            None => Ok(()),
                        })
                    } else {
                        Ok(())
                    };
                    let error = match rollback {
                        Ok(()) => error,
                        Err(rollback) => format!("{error}；旧快捷键恢复失败：{rollback}"),
                    };
                    let _ = settings.update(cx, |view, cx| {
                        view.preference_failed(edit.kind(), error, cx)
                    });
                }
            }
            let _ = completed.send(());
        })
        .detach();
        self.config_save = Some(cx.background_spawn(async move {
            let _ = completion.await;
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_config_uses_enter_to_send() {
        let old: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(!old.send_with_modifier);
        let new = Preference::SendWithModifier(true).apply(&old);
        let saved = serde_json::to_string(&new).unwrap();
        assert!(
            serde_json::from_str::<AppConfig>(&saved)
                .unwrap()
                .send_with_modifier
        );
    }

    #[test]
    fn preferences_preserve_other_fields_and_each_other() {
        let mut config = AppConfig::default();
        config.allowed_paths = vec!["/tmp/test".into()];
        config.selected_model_id = "test::model".into();
        config.auto_start = true;
        let dark = Preference::Theme(Theme::Dark).apply(&config);
        let hotkey = Preference::Hotkey("CmdOrCtrl+Shift+K".into()).apply(&dark);
        let modified = Preference::SendWithModifier(true).apply(&hotkey);
        let font_size = Preference::FontSize(16).apply(&modified);
        let deepseek = Preference::WebSearchBackend(WebSearchBackend::DeepSeek).apply(&font_size);
        let mut expected = config;
        expected.send_with_modifier = true;
        expected.theme = Theme::Dark;
        expected.font_size = 16;
        expected.hotkey = "CmdOrCtrl+Shift+K".into();
        expected.websearch_backend = WebSearchBackend::DeepSeek;
        assert_eq!(
            serde_json::to_value(deepseek).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
}
