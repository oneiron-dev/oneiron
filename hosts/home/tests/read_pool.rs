use host_home::read_pool::resolve_config_from as resolve;
use host_node::door::read_pool::{MAX_QUEUE_CAPACITY, MAX_WORKERS, ReadPoolConfig};
use proptest::prelude::*;

#[test]
fn resolve_config_honors_defaults_disable_and_clamps() {
    let default = resolve(None, None);
    assert!(default.is_enabled() && (2..=16).contains(&default.workers));
    assert_eq!(
        default.queue_capacity,
        ReadPoolConfig::default_queue_capacity_for(default.workers)
    );
    assert!(default.queue_capacity >= 64);
    for invalid in ["not-a-number", "", "-1", "18446744073709551616"] {
        assert_eq!(resolve(Some(invalid), Some("0")), default);
        assert_eq!(resolve(Some("8"), Some(invalid)), resolve(Some("8"), None));
    }
    assert_eq!(resolve(Some("0"), Some("512")), ReadPoolConfig::disabled());
    assert_eq!(
        resolve(Some("8"), Some("256")),
        ReadPoolConfig::bounded(8, 256)
    );
    let max = resolve(Some("9999"), Some("999999"));
    assert_eq!(
        (max.workers, max.queue_capacity),
        (MAX_WORKERS, MAX_QUEUE_CAPACITY)
    );
}

proptest! {
    #[test]
    fn numeric_pool_limits_survive_padding_and_round_trip(
        workers in prop_oneof![0..=2*MAX_WORKERS, any::<usize>()],
        slots in prop_oneof![0..=2*MAX_QUEUE_CAPACITY, any::<usize>()],
    ) {
        let parsed = resolve(Some(&format!(" {workers}\t")), Some(&format!("\n{slots} ")));
        prop_assert_eq!(parsed.is_enabled(), workers != 0);
        prop_assert_eq!(parsed.workers, workers.min(MAX_WORKERS));
        let expected = match (workers, slots) {
            (0, _) => 0,
            (_, 0) => workers.saturating_mul(16).clamp(64, MAX_QUEUE_CAPACITY),
            _ => slots.min(MAX_QUEUE_CAPACITY),
        };
        prop_assert_eq!(parsed.queue_capacity, expected);
        let (threads, queue) = (parsed.workers.to_string(), parsed.queue_capacity.to_string());
        prop_assert_eq!(resolve(Some(&threads), Some(&queue)), parsed);
    }
}
