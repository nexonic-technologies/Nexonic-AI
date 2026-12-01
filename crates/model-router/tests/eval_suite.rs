use std::time::Instant;

use nexonic_model_router::{ModelEntry, ModelRouter, RouterConfig};

#[test]
fn eval_router_cost_guard_cooldown_and_context_efficiency() {
    let t0 = Instant::now();
    let mut router = ModelRouter::new(RouterConfig::default());

    let mixed_catalogue: Vec<ModelEntry> = (0..40)
        .map(|i| ModelEntry {
            id: if i % 4 == 0 {
                format!("free/model-{i}")
            } else {
                format!("paid/model-{i}")
            },
            name: format!("Model {i}"),
            is_free: i % 4 == 0,
            context_length: 32_768,
            images: i % 2 == 0,
        })
        .collect();
    router.update_catalogue(mixed_catalogue);

    let visible_ids: Vec<String> = router
        .visible_catalogue()
        .into_iter()
        .inspect(|m| assert!(m.is_free, "Free-only policy must block paid models"))
        .map(|m| m.id.clone())
        .collect();
    assert_eq!(visible_ids.len(), 10);

    for id in &visible_ids {
        router.mark_cooldown(id, 10_000);
    }
    assert_eq!(router.cooldown_count(10_050), 10);
    let after = 10_000 + router.config().cooldown_secs + 1;
    router.clear_expired_cooldowns(after);
    assert_eq!(router.cooldown_count(after), 0);

    let routing_us = t0.elapsed().as_micros();
    println!(
        "eval_router: visible_free={} routing_us={routing_us}",
        visible_ids.len()
    );

    #[cfg(feature = "local")]
    {
        use nexonic_model_router::local;
        let max_ctx = local::context_for_memory(16 * 1024 * 1024 * 1024);
        let short = local::turn_context_size(180, 256, max_ctx);
        let med = local::turn_context_size(1_900, 512, max_ctx);
        let max = local::turn_context_size(20_000, 1_024, max_ctx);
        assert_eq!(short, 2_048);
        assert_eq!(med, 4_096);
        assert_eq!(max, max_ctx);
        let saving_pct = (1.0 - (f64::from(short) / f64::from(max_ctx))) * 100.0;
        println!(
            "eval_local_kv: short={short} med={med} cap={max_ctx} kv_saving_pct={saving_pct:.1}"
        );
    }
}
