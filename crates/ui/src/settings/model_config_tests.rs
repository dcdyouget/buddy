use super::model_config::{ModelEdit, apply_model_edit, context_options, format_context};
use buddy_engine::models::{AppConfig, ModelInfo, ProviderConfig, Theme};

fn model(provider_id: &str, id: &str, context_window: u32) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        provider_id: provider_id.to_string(),
        api_model_id: Some(id.to_string()),
        display_name: id.to_string(),
        context_window,
        latency_ms: Some(321),
        supports_vision: false,
        supports_image_generation: false,
    }
}

fn provider(id: &str, provider_type: &str) -> ProviderConfig {
    ProviderConfig {
        id: id.to_string(),
        name: id.to_string(),
        base_url: format!("https://{id}.example"),
        api_key: format!("{id}-secret"),
        catalog_synced: true,
        provider_type: provider_type.to_string(),
        compat: None,
    }
}

fn config() -> AppConfig {
    AppConfig {
        font_size: 14,
        theme: Theme::Dark,
        hotkey: "CmdOrCtrl+J".to_string(),
        send_with_modifier: false,
        providers: vec![
            provider("openai", "openai_compatible"),
            provider("anthropic", "anthropic"),
        ],
        models: vec![
            model("openai", "openai::alpha", 128_000),
            model("openai", "openai::raw::id", 128_000),
            model("anthropic", "anthropic::alpha", 128_000),
        ],
        favorite_model_ids: Default::default(),
        selected_model_id: "openai::alpha".to_string(),
        auto_start: true,
        websearch_backend: Default::default(),
        allowed_paths: vec!["/tmp".to_string()],
        mcp_servers: Vec::new(),
    }
}

#[test]
fn edits_preserve_unrelated_configuration_and_model_metadata() {
    let config = config();
    let next = apply_model_edit(
        &config,
        &ModelEdit::SetContext("openai::alpha".to_string(), 32_768),
    );
    assert_eq!(next.models[0].context_window, 32_768);
    assert_eq!(next.models[0].latency_ms, Some(321));
    assert_eq!(
        next.models[0].api_model_id.as_deref(),
        Some("openai::alpha")
    );
    assert!(matches!(next.theme, Theme::Dark));
    assert!(next.auto_start);
    assert_eq!(next.allowed_paths, vec!["/tmp".to_string()]);
    assert_eq!(next.providers[0].api_key, "openai-secret");
    assert_eq!(config.models[0].context_window, 128_000);
}

#[test]
fn context_options_keep_exact_values_and_format_like_v1() {
    assert_eq!(
        context_options(32_768),
        vec![32_768, 128_000, 256_000, 512_000, 1_000_000]
    );
    assert_eq!(
        context_options(128_000),
        vec![128_000, 256_000, 512_000, 1_000_000]
    );
    assert_eq!(format_context(32_768), "33K");
    assert_eq!(format_context(500), "1K");
    assert_eq!(format_context(1_500), "2K");
    assert_eq!(format_context(1_000_000), "1.0M");
}

#[test]
fn capability_edits_follow_provider_protocol() {
    let config = config();
    let next = apply_model_edit(
        &config,
        &ModelEdit::SetImageGeneration("openai::alpha".to_string(), true),
    );
    assert!(next.models[0].supports_image_generation);

    let anthropic = apply_model_edit(
        &next,
        &ModelEdit::SetImageGeneration("anthropic::alpha".to_string(), true),
    );
    assert!(!anthropic.models[2].supports_image_generation);
    let disabled = apply_model_edit(
        &anthropic,
        &ModelEdit::SetImageGeneration("anthropic::alpha".to_string(), false),
    );
    assert!(!disabled.models[2].supports_image_generation);

    let vision = apply_model_edit(
        &disabled,
        &ModelEdit::SetVision("anthropic::alpha".to_string(), true),
    );
    assert!(vision.models[2].supports_vision);
}

#[test]
fn unknown_model_edits_are_lossless_no_ops() {
    let config = config();
    let edits = [
        ModelEdit::SetDefault("missing::model".to_string()),
        ModelEdit::SetFavorite("missing::model".to_string(), true),
        ModelEdit::SetContext("missing::model".to_string(), 500),
        ModelEdit::SetVision("missing::model".to_string(), true),
        ModelEdit::SetImageGeneration("missing::model".to_string(), true),
    ];
    for edit in edits {
        let next = apply_model_edit(&config, &edit);
        assert_eq!(
            serde_json::to_value(&next).unwrap(),
            serde_json::to_value(&config).unwrap()
        );
        assert_eq!(next.selected_model_id, config.selected_model_id);
        assert_eq!(next.models.len(), config.models.len());
        assert_eq!(next.providers.len(), config.providers.len());
        assert_eq!(
            next.models[0].context_window,
            config.models[0].context_window
        );
    }

    let mut unknown_provider = config.clone();
    unknown_provider.models.push(model(
        "missing::provider",
        "missing::provider::model",
        128_000,
    ));
    let next = apply_model_edit(
        &unknown_provider,
        &ModelEdit::SetContext("missing::provider::model".to_string(), 500),
    );
    assert_eq!(
        serde_json::to_value(&next).unwrap(),
        serde_json::to_value(&unknown_provider).unwrap()
    );
}

#[test]
fn default_accepts_every_model_of_a_saved_provider() {
    let config = config();
    let next = apply_model_edit(&config, &ModelEdit::SetDefault("openai::raw::id".into()));
    assert_eq!(next.selected_model_id, "openai::raw::id");
}

#[test]
fn editing_a_non_default_model_leaves_its_namesake_and_default_unchanged() {
    let mut config = config();
    for i in [0, 2] {
        config.models[i].api_model_id = Some("alpha".into());
        config.models[i].display_name = "Alpha".into();
    }
    let next = apply_model_edit(
        &config,
        &ModelEdit::SetContext("anthropic::alpha".into(), 256_000),
    );
    let next = apply_model_edit(
        &next,
        &ModelEdit::SetVision("anthropic::alpha".into(), true),
    );
    assert_eq!(next.selected_model_id, "openai::alpha");
    assert_eq!(next.models[0].context_window, 128_000);
    assert!(!next.models[0].supports_vision);
    assert_eq!(next.models[2].context_window, 256_000);
    assert!(next.models[2].supports_vision);
}

#[test]
fn favorite_round_trip_is_scoped_and_independent_of_selection() {
    let original = config();
    let old = serde_json::to_value(&original).unwrap();
    assert!(old.get("favorite_model_ids").is_none());
    let loaded: AppConfig = serde_json::from_value(old.clone()).unwrap();
    let edit = ModelEdit::SetFavorite("anthropic::alpha".into(), true);
    let starred = apply_model_edit(&loaded, &edit);
    let saved: AppConfig = serde_json::from_slice(&serde_json::to_vec(&starred).unwrap()).unwrap();
    assert_eq!(
        saved.favorite_model_ids,
        ["anthropic::alpha".to_owned()].into()
    );
    assert_eq!(saved.selected_model_id, original.selected_model_id);
    let again = apply_model_edit(&saved, &edit);
    assert_eq!(again.favorite_model_ids, saved.favorite_model_ids);
    let unstarred = apply_model_edit(
        &saved,
        &ModelEdit::SetFavorite("anthropic::alpha".into(), false),
    );
    assert_eq!(serde_json::to_value(unstarred).unwrap(), old);
}
