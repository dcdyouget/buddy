use super::*;

impl SettingsView {
    /// 外观控件（真实点击与配置恢复核查）。
    pub fn theme_control(&self) -> &gpui::Entity<super::super::theme_control::ThemeControl> {
        &self.theme
    }

    /// 软件更新区域（Router 设置重启状态、自检读取）。
    pub fn update_control(&self) -> &gpui::Entity<super::super::update::UpdateControl> {
        &self.update
    }

    pub(super) fn sync_preferences(&self, cx: &mut Context<Self>) {
        self.send_key.update(cx, |control, cx| {
            control.reset_options(SEND_KEYS, usize::from(self.config.send_with_modifier), cx)
        });
        self.hotkey.update(cx, |control, cx| {
            control.set_current_hotkey(self.config.hotkey.clone(), cx)
        });
        self.theme.update(cx, |control, cx| {
            control.set_theme(self.config.theme.clone(), cx)
        });
        self.font_size.update(cx, |control, cx| {
            control.set_size(self.config.font_size, cx)
        });
        self.web_search.update(cx, |control, cx| {
            control.set_backend(self.config.websearch_backend, cx)
        });
    }

    pub(super) fn sync_preference_active(&self, cx: &mut Context<Self>) {
        let active = self.active && !self.provider_motion.interactive();
        self.send_key.update(cx, |control, cx| {
            control.set_active(active && !self.send_key_saving, cx)
        });
        self.hotkey
            .update(cx, |control, cx| control.set_active(active, cx));
        self.theme
            .update(cx, |control, cx| control.set_active(active, cx));
        self.font_size
            .update(cx, |control, cx| control.set_active(active, cx));
        self.web_search
            .update(cx, |control, cx| control.set_active(active, cx));
        self.update
            .update(cx, |control, cx| control.set_active(active, cx));
    }

    pub(crate) fn set_preference_saving(
        &mut self,
        kind: PreferenceKind,
        saving: bool,
        cx: &mut Context<Self>,
    ) {
        match kind {
            PreferenceKind::SendKey => {
                self.send_key_saving = saving;
                self.send_key_error = None;
                let active = self.active && !self.provider_motion.interactive() && !saving;
                self.send_key
                    .update(cx, |control, cx| control.set_active(active, cx));
                cx.notify();
            }
            PreferenceKind::Hotkey => self
                .hotkey
                .update(cx, |control, cx| control.set_saving(saving, cx)),
            PreferenceKind::Theme => self
                .theme
                .update(cx, |control, cx| control.set_saving(saving, cx)),
            PreferenceKind::FontSize => self
                .font_size
                .update(cx, |control, cx| control.set_saving(saving, cx)),
            PreferenceKind::WebSearchBackend => self
                .web_search
                .update(cx, |control, cx| control.set_saving(saving, cx)),
        }
    }

    pub(crate) fn preference_failed(
        &mut self,
        kind: PreferenceKind,
        error: String,
        cx: &mut Context<Self>,
    ) {
        match kind {
            PreferenceKind::SendKey => {
                self.set_preference_saving(kind, false, cx);
                self.send_key.update(cx, |control, cx| {
                    control.reset_options(
                        SEND_KEYS,
                        usize::from(self.config.send_with_modifier),
                        cx,
                    )
                });
                self.send_key_error = Some(format!("保存发送快捷键失败：{error}"));
            }
            PreferenceKind::Hotkey => self.hotkey.update(cx, |control, cx| {
                control.save_failed(format!("保存快捷键失败：{error}"), cx)
            }),
            PreferenceKind::Theme => self
                .theme
                .update(cx, |control, cx| control.save_failed(error, cx)),
            PreferenceKind::FontSize => self
                .font_size
                .update(cx, |control, cx| control.save_failed(error, cx)),
            PreferenceKind::WebSearchBackend => self.web_search.update(cx, |control, cx| {
                control.save_failed(self.config.websearch_backend, error, cx)
            }),
        }
    }
}
