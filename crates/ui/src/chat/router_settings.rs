//! 新增 Provider 复用配置串行队列：先写盘，成功后才发布到 Router 并返回对话。
use super::*;
use crate::settings::model_config::{ModelEdit, apply_model_edit};
use crate::settings::{provider_form::ProviderSubmission, provider_merge::merge_provider};

impl PageRouter {
    pub(super) fn save_provider(&mut self, submission: ProviderSubmission, cx: &mut Context<Self>) {
        let panel = self.settings.read(cx).provider_panel().clone();
        panel.update(cx, |panel, cx| panel.set_saving(true, cx));
        let previous = self.config_save.take();
        let state = self.config_save_state.clone();
        let sequence = state.borrow_mut().begin(None);
        let engine = self.engine.clone();
        let (completed, completion) = tokio::sync::oneshot::channel();
        // 独立前台任务保留队列和快照；窗口实体销毁也不能把已授权的配置保存截断。
        // Router 持有的只是完成信号，后续模型选择仍按同一队列等待。
        cx.spawn(async move |router, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let config = state.borrow().config();
            let candidate = merge_provider(&config, &submission);
            let to_save = candidate.clone();
            let work =
                cx.update(|cx| spawn_engine(cx, async move { engine.save_config(to_save).await }));
            match work.await {
                Ok(()) => {
                    let candidate = state.borrow_mut().complete(sequence, candidate);
                    let _ = router.update(cx, |router, cx| {
                        // 不在保存之前 apply_config，避免不完整配置提前切走设置页。
                        router.publish_config(candidate, cx);
                        router.transition(cx, |pages| pages.set_page(Page::Conversation));
                    });
                }
                Err(error) => {
                    let _ = panel.update(cx, |panel, cx| panel.save_failed(error, cx));
                }
            }
            let _ = completed.send(());
        })
        .detach();
        self.config_save = Some(cx.background_spawn(async move {
            let _ = completion.await;
        }));
    }

    pub(super) fn save_model_edit(&mut self, edit: ModelEdit, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        settings.update(cx, |view, cx| view.set_model_saving(true, cx));
        let previous = self.config_save.take();
        let state = self.config_save_state.clone();
        let sequence = state.borrow_mut().begin(None);
        let engine = self.engine.clone();
        let (completed, completion) = tokio::sync::oneshot::channel();
        cx.spawn(async move |router, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let catalog = match &edit {
                ModelEdit::SyncCatalog(submission) => Some(&submission.provider.id),
                _ => None,
            };
            let candidate = apply_model_edit(&state.borrow().config(), &edit);
            let to_save = candidate.clone();
            let work =
                cx.update(|cx| spawn_engine(cx, async move { engine.save_config(to_save).await }));
            let result = work.await;
            if let Some(id) = catalog {
                let _ = settings.update(cx, |view, cx| {
                    view.model_list()
                        .update(cx, |list, cx| list.catalog_saved(id, result.is_ok(), cx));
                });
            }
            match result {
                Ok(()) => {
                    let visible = state.borrow_mut().complete(sequence, candidate);
                    let _ = router.update(cx, |router, cx| {
                        router.publish_config(visible, cx);
                        if catalog.is_some()
                            && let Some(menu) = router.model_menu
                        {
                            let _ =
                                menu.update(cx, |menu, _, cx| menu.sync_rows(&router.config, cx));
                        }
                    });
                    let _ = settings.update(cx, |view, cx| view.set_model_saving(false, cx));
                }
                Err(error) => {
                    let _ = settings.update(cx, |view, cx| view.model_save_failed(error, cx));
                }
            }
            let _ = completed.send(());
        })
        .detach();
        self.config_save = Some(cx.background_spawn(async move {
            let _ = completion.await;
        }));
    }

    /// 与设置保存共用队列。取到最新成功快照后，复制、修改、序列化均在后台进行。
    pub(super) fn save_menu_edit(
        &mut self,
        sequence: u64,
        edit: ModelEdit,
        cx: &mut Context<Self>,
    ) {
        let previous = self.config_save.take();
        let state = self.config_save_state.clone();
        let engine = self.engine.clone();
        let favorite = matches!(edit, ModelEdit::SetFavorite(..));
        let (completed, completion) = tokio::sync::oneshot::channel();
        cx.spawn(async move |router, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let snapshot = state.borrow().snapshot();
            let result = cx
                .update(|cx| {
                    spawn_engine(cx, async move {
                        let candidate = apply_model_edit(&snapshot, &edit);
                        engine
                            .save_config(candidate.clone())
                            .await
                            .map(|()| candidate)
                    })
                })
                .await;
            let (saved, error) = match result {
                Ok(config) => (Some(config), None),
                Err(error) => (None, Some(error)),
            };
            let (selected, favorites) = state.borrow_mut().finish_menu(sequence, saved);
            let _ = router.update(cx, |router, cx| {
                let selection_changed = router.config.selected_model_id != selected;
                let changed = selection_changed || router.config.favorite_model_ids != favorites;
                if changed {
                    router.config.selected_model_id = selected;
                    router.config.favorite_model_ids = favorites;
                    router.sync_menu_preferences(selection_changed, cx);
                    if let Some(menu) = router.model_menu {
                        let _ = menu.update(cx, |menu, _, cx| {
                            menu.restore_preferences(
                                &router.config,
                                favorite && error.is_some(),
                                cx,
                            );
                        });
                    }
                }
                // 更晚的操作已覆盖该目标时，无需给用户显示过时的失败提示。
                if let Some(error) = error
                    && changed
                {
                    if favorite && router.model_menu.is_some_and(|menu| menu.read(cx).is_ok()) {
                        return;
                    }
                    router.conversation.update(cx, |c, cx| {
                        c.state.error = Some(if favorite {
                            "收藏保存失败，请重试".to_owned()
                        } else {
                            format!("保存默认模型失败：{error}")
                        });
                        c.state.revision += 1;
                        cx.notify();
                    });
                }
            });
            let _ = completed.send(());
        })
        .detach();
        self.config_save = Some(cx.background_spawn(async move {
            let _ = completion.await;
        }));
    }
}
