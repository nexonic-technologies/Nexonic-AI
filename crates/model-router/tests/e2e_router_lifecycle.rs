use nexonic_model_router::{ModelEntry, ModelRouter, RouterConfig};

#[test]
fn openrouter_policy_and_cooldown_lifecycle_work_end_to_end() {
    let mut router = ModelRouter::new(RouterConfig::default());
    assert!(
        !router.config().allow_paid,
        "paid models must stay disabled by default"
    );

    router.update_catalogue(vec![
        ModelEntry {
            id: "free/alpha".into(),
            name: "Alpha Free".into(),
            is_free: true,
            context_length: 8192,
            images: false,
        },
        ModelEntry {
            id: "paid/vision-pro".into(),
            name: "Vision Pro".into(),
            is_free: false,
            context_length: 128_000,
            images: true,
        },
    ]);

    // Default free-only policy hides paid models
    assert_eq!(
        router
            .visible_catalogue()
            .into_iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["free/alpha"]
    );

    // Rate-limit puts model on cooldown until expiry
    router.mark_cooldown("free/alpha", 1_000);
    assert!(router.is_on_cooldown("free/alpha", 1_010));
    assert_eq!(router.cooldown_count(1_010), 1);
    router.clear_expired_cooldowns(1_000 + router.config().cooldown_secs + 1);
    assert_eq!(
        router.cooldown_count(1_000 + router.config().cooldown_secs + 1),
        0
    );

    // Opting in reveals paid vision models
    router.set_policy(true, Some("paid/vision-pro".into()));
    assert_eq!(router.visible_catalogue().len(), 2);
    assert_eq!(
        router.config().preferred_model.as_deref(),
        Some("paid/vision-pro")
    );
}

#[cfg(feature = "local")]
#[test]
fn local_context_scaling_adapts_without_model_weights() {
    use nexonic_model_router::local;
    let max_ctx = local::context_for_memory(16 * 1024 * 1024 * 1024);
    assert_eq!(max_ctx, 16_384);
    assert_eq!(local::context_for_memory(8 * 1024 * 1024 * 1024), 8_192);
    assert_eq!(local::context_for_memory(4 * 1024 * 1024 * 1024), 4_096);
    let short_ctx = local::turn_context_size(120, 256, max_ctx);
    let long_ctx = local::turn_context_size(3_600, 512, max_ctx);
    assert_eq!(short_ctx, 2_048);
    assert!(long_ctx > short_ctx && long_ctx <= max_ctx);
}
