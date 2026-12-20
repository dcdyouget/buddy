use super::super::provider_presets::PRESETS;
use super::*;

fn model(id: &str) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        provider_id: String::new(),
        api_model_id: Some(format!("raw-{id}")),
        display_name: id.to_string(),
        context_window: 128_000,
        latency_ms: None,
        supports_vision: false,
        supports_image_generation: true,
    }
}

#[test]
fn custom_protocol_survives_preset_round_trip() {
    let mut form = ProviderForm::new();
    form.select_preset("custom");
    form.set_protocol("anthropic".into());
    form.select_preset("openai");
    assert_eq!(form.protocol, "openai_compatible");
    form.select_preset("custom");
    assert_eq!(form.protocol, "anthropic");
}

#[test]
fn preset_and_connection_changes_invalidate_old_results() {
    let mut form = ProviderForm::new();
    form.select_preset("deepseek");
    form.set_key("key".to_string());
    let request = form.begin_fetch().unwrap();
    form.set_url("https://other.example".to_string());
    assert!(
        form.receive_fetch(request.revision, Ok(vec![model("one")]), "other".into())
            .is_none()
    );
    assert_eq!(form.busy, Busy::Idle);
    assert_eq!(form.url, "https://other.example");
}

#[test]
fn switching_presets_does_not_reuse_another_services_key() {
    let mut form = ProviderForm::new();
    form.select_preset("deepseek");
    form.set_key("test-only".into());
    form.show_key = true;
    form.select_preset("deepseek");
    assert_eq!(form.key, "test-only");
    form.select_preset("openai");
    assert!(form.key.is_empty() && !form.show_key);
}

#[test]
fn stale_requests_do_not_submit_with_new_credentials() {
    let mut form = ProviderForm::new();
    form.select_preset("custom");
    form.set_url("https://test.example".into());
    form.set_key("old".into());
    let a = form.begin_fetch().unwrap();
    form.set_key("new".into());
    let b = form.begin_fetch().unwrap();
    assert!(
        form.receive_fetch(a.revision, Ok(vec![model("old")]), "unused".into())
            .is_none()
    );
    assert_eq!(form.busy, Busy::Fetch);
    form.set_protocol("anthropic".into());
    assert!(
        form.receive_fetch(b.revision, Ok(vec![model("old")]), "unused".into())
            .is_none()
    );
    assert_eq!(form.busy, Busy::Idle);
}

#[test]
fn custom_compat_is_none_until_edited_and_save_failure_restores_idle() {
    let mut form = ProviderForm::new();
    form.select_preset("custom");
    form.set_url("https://example".to_string());
    form.set_key("key".to_string());
    let request = form.begin_fetch().unwrap();
    let submission = form
        .receive_fetch(request.revision, Ok(vec![model("one")]), "custom-1".into())
        .unwrap();
    assert!(submission.provider.compat.is_none());
    assert_eq!(form.busy, Busy::Save);

    let saved_url = form.url.clone();
    let saved_key = form.key.clone();
    form.receive_save(Err("保存失败".to_string()));
    assert_eq!(form.busy, Busy::Idle);
    assert_eq!(form.url, saved_url);
    assert_eq!(form.key, saved_key);
    assert_eq!(form.error.as_deref(), Some("保存失败"));

    form.set_thinking_format("deepseek".to_string());
    let request = form.begin_fetch().unwrap();
    let submission = form
        .receive_fetch(request.revision, Ok(vec![model("one")]), "custom-2".into())
        .unwrap();
    assert_eq!(
        submission
            .provider
            .compat
            .unwrap()
            .thinking_format
            .as_deref(),
        Some("deepseek")
    );
}

#[test]
fn built_in_submission_compat_matches_every_preset() {
    for preset in PRESETS {
        let mut form = ProviderForm::new();
        form.select_preset(preset.id);
        form.set_key("key".to_string());
        let request = form.begin_fetch().unwrap();
        let submission = form
            .receive_fetch(request.revision, Ok(vec![model("one")]), "ignored".into())
            .unwrap();
        let compat = submission.provider.compat.expect("built-in compat");
        assert_eq!(submission.provider.id, preset.id);
        assert_eq!(submission.provider.name, preset.name);
        assert_eq!(submission.provider.provider_type, preset.protocol);
        assert_eq!(
            compat.thinking_format.as_deref(),
            (!preset.thinking_format.is_empty()).then_some(preset.thinking_format)
        );
        assert_eq!(
            compat.max_tokens_field.as_deref(),
            (!preset.max_tokens_field.is_empty()).then_some(preset.max_tokens_field)
        );
        form.receive_save(Ok(()));
    }
}

#[test]
fn one_request_submits_all_unique_models_without_any_picking() {
    let mut form = ProviderForm::new();
    form.select_preset("anthropic");
    form.set_key(" test ".into());
    let request = form.begin_fetch().unwrap();
    assert_eq!(request.key, "test");
    assert!(form.begin_fetch().is_none());
    let mut duplicate = model("duplicate");
    duplicate.api_model_id = Some("raw-one".to_owned());
    let mut blank = model("blank");
    blank.api_model_id = Some("  ".into());
    let submission = form
        .receive_fetch(
            request.revision,
            Ok(vec![model("one"), duplicate, blank, model("two")]),
            "ignored".into(),
        )
        .unwrap();
    assert_eq!(
        submission
            .models
            .iter()
            .map(buddy_engine::models::raw_model_id)
            .collect::<Vec<_>>(),
        ["raw-one", "raw-two"]
    );
    assert!(
        submission
            .models
            .iter()
            .all(|m| m.provider_id == "anthropic" && !m.supports_image_generation)
    );
    assert!(submission.provider.catalog_synced);
    assert_eq!(form.busy, Busy::Save);
    assert!(
        form.receive_fetch(request.revision, Ok(vec![model("old")]), "ignored".into())
            .is_none()
    );
}

#[test]
fn unavailable_catalog_preserves_credentials_and_permits_manual_fallback() {
    let mut form = ProviderForm::new();
    form.select_preset("custom");
    form.name = " 我的网关 ".into();
    form.set_url(" https://gateway.example/v1/ ".into());
    form.set_key(" key ".into());
    assert!(form.manual_submission("abc", "custom".into()).is_none());
    for result in [Ok(vec![]), Err("无法连接".to_owned())] {
        let request = form.begin_fetch().unwrap();
        assert!(
            form.receive_fetch(request.revision, result, "custom".into())
                .is_none()
        );
        assert_eq!(form.busy, Busy::Idle);
        assert!(form.error.is_some());
    }
    assert!(form.manual_submission("   ", "test".into()).is_none());
    let saved = form
        .manual_submission(" org/claude::v2 ", "custom-test".into())
        .unwrap();
    assert_eq!(saved.models.len(), 1);
    assert_eq!(saved.provider.name, "我的网关");
    assert_eq!(saved.provider.base_url, "https://gateway.example/v1");
    assert_eq!(saved.provider.api_key, "key");
    assert_eq!(saved.models[0].provider_id, "custom-test");
    assert_eq!(
        saved.models[0].api_model_id.as_deref(),
        Some("org/claude::v2")
    );
}

#[test]
fn valid_connection_required_and_unnamed_service_uses_host() {
    let mut form = ProviderForm::new();
    form.select_preset("custom");
    form.set_key("key".into());
    for url in [
        "",
        "not-an-address",
        "file:///tmp/config",
        "https://user:pass@gw.example",
        "https://gw.example?key=token",
        "https://gw.example/#fragment",
    ] {
        form.set_url(url.to_owned());
        assert!(form.begin_fetch().is_none());
    }
    form.set_url("http://localhost:3456/v1".into());
    form.set_key("  ".into());
    assert!(form.begin_fetch().is_none());
    form.set_key("ok".into());
    let request = form.begin_fetch().unwrap();
    let saved = form
        .receive_fetch(request.revision, Ok(vec![model("one")]), "custom-1".into())
        .unwrap();
    assert_eq!(saved.provider.name, "localhost");
}
