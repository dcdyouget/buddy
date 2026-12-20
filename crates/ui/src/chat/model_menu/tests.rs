use super::*;
use buddy_engine::models::{ModelInfo, ProviderConfig};

fn model(id: &str, provider: &str, name: &str, ctx: u32, latency: Option<u32>) -> ModelInfo {
    serde_json::from_value(serde_json::json!({
        "id": id, "provider_id": provider, "display_name": name, "context_window": ctx, "latency_ms": latency
    }))
    .unwrap()
}

fn provider(id: &str, name: &str, enabled: &[&str]) -> ProviderConfig {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": name, "base_url": "http://x", "api_key": "k", "enabled_model_ids": enabled
    }))
    .unwrap()
}

#[test]
fn detail_follows_v1_template() {
    assert_eq!(
        detail_text(Some("OpenAI"), 128000, Some(230)),
        "OpenAI · 128K 上下文 · 230ms"
    );
    assert_eq!(
        detail_text(Some("OpenAI"), 128000, None),
        "OpenAI · 128K 上下文"
    );
    assert_eq!(detail_text(None, 200000, Some(5)), "200K 上下文 · 5ms");
    assert_eq!(
        detail_text(Some("X"), 0, Some(9)),
        "X · 9ms",
        "上下文为 0 时不显示，也没有多余分隔"
    );
    assert_eq!(detail_text(None, 0, None), "");
}

#[test]
fn menu_includes_all_cached_models_and_ignores_legacy_enable_flags() {
    let providers = vec![
        provider("p1", "甲", &["p1::a", "p1::b"]),
        provider("p2", "乙", &["p2::c"]),
    ];
    let models = vec![
        model("p1::a", "p1", "A", 8000, None),
        model("p1::x", "p1", "X", 8000, None),
        model("p2::c", "p2", "C", 16000, Some(10)),
        model("p3::z", "p3", "Z（Provider 已删）", 8000, None),
    ];
    let catalog = Catalog::new(&AppConfig {
        providers,
        models,
        ..Default::default()
    });
    let rows = &catalog.rows;
    assert_eq!(
        rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["p1::a", "p1::x", "p2::c"]
    );
    assert_eq!(catalog.matches(Catalog::DEFAULT_GROUP, "x"), [1]);
    assert_eq!(catalog.matches(Catalog::DEFAULT_GROUP, "甲"), [0, 1]);
    assert_eq!(rows[2].detail, "乙 · 16K 上下文 · 10ms");
}

#[test]
fn menu_height_is_capped_and_has_room_for_the_empty_hint() {
    assert_eq!(menu_size(0), menu_size(3));
    assert_eq!(menu_size(2), menu_size(3));
    assert_eq!(menu_size(7), (MENU_WIDTH, MENU_MAX_HEIGHT));
    assert_eq!(menu_size(50), menu_size(7));
    assert_eq!(menu_size(5).1 - menu_size(4).1, ROW_HEIGHT);
}

#[test]
fn model_search_includes_raw_ids_beyond_the_initial_viewport() {
    let p = provider("test", "Buddy Lab", &[]);
    let models: Vec<_> = (0..1200)
        .map(|n| model(&format!("test::model-{n:04}"), "test", "名称", 8000, None))
        .collect();
    let catalog = Catalog::new(&AppConfig {
        providers: vec![p],
        models,
        ..Default::default()
    });
    let rows = &catalog.rows;
    assert_eq!(rows.len(), 1200);
    assert_eq!(
        catalog.matches(Catalog::DEFAULT_GROUP, " MODEL-1199 "),
        [1199]
    );
    assert_eq!(
        catalog.matches(Catalog::DEFAULT_GROUP, "buddy lab").len(),
        1200
    );
    assert!(
        catalog
            .matches(Catalog::DEFAULT_GROUP, "not-in-catalog")
            .is_empty()
    );
}

#[test]
fn favorites_are_a_view_and_search_is_scoped_to_the_active_group() {
    let mut config = AppConfig {
        providers: vec![provider("a", "甲", &[]), provider("b", "乙", &[])],
        models: vec![
            model("a::chat", "a", "同名", 8_000, None),
            model("b::chat", "b", "同名", 8_000, None),
        ],
        favorite_model_ids: ["b::chat".to_string()].into(),
        selected_model_id: "a::chat".into(),
        ..Default::default()
    };
    for m in &mut config.models {
        m.api_model_id = Some("chat".into());
    }
    let catalog = Catalog::new(&config);
    assert_eq!(catalog.groups[0], Group::Favorites);
    assert_eq!(catalog.groups[1], Group::All);
    assert_eq!(catalog.matches(0, "同名"), [1]);
    assert!(catalog.matches(0, "甲").is_empty());
    assert_eq!(catalog.matches(1, " CHAT "), [0, 1]);
    assert_eq!(catalog.matches(2, "CHAT"), [0]);
    assert_eq!(catalog.matches(3, "CHAT"), [1]);
    assert_eq!(catalog.selected, "a::chat");
    config.providers.remove(1);
    let single = Catalog::new(&config);
    assert_eq!(single.groups.len(), 2);
    assert_eq!(single.matches(Catalog::DEFAULT_GROUP, ""), [0]);
    assert!(single.matches(0, "").is_empty());
}

#[test]
fn keyboard_navigation_keeps_tabs_in_view_when_providers_overflow() {
    for index in 0..22 {
        let start = render::tab_start(22, 8, index);
        assert!((start..start + 6).contains(&index));
        assert!(start + 6 <= 22);
    }
    assert_eq!(render::tab_start(3, 7, 1), 0);
}
