//! Process startup configuration and tuning for `host_node`'s bounded read-worker pool.
//!
//! Environment overrides (both optional):
//! - `ONEIRON_READ_POOL_WORKERS`: worker thread count (`0` disables off-loop reads; `1..=64`
//!   sets an explicit bounded pool size; unset defaults to `available_parallelism().clamp(2, 16)`).
//! - `ONEIRON_READ_POOL_QUEUE_CAPACITY`: bounded queue depth (`1..=4096`; unset defaults to
//!   `(workers * 16).clamp(64, 4096)`).

use host_node::door::read_pool::{ReadPoolConfig, install_config};

/// Environment variable overriding the read-pool worker thread count.
pub const ENV_WORKERS: &str = "ONEIRON_READ_POOL_WORKERS";
/// Environment variable overriding the read-pool bounded queue capacity.
pub const ENV_QUEUE_CAPACITY: &str = "ONEIRON_READ_POOL_QUEUE_CAPACITY";

/// Resolves the [`ReadPoolConfig`] from the current process environment.
pub fn resolve_config() -> ReadPoolConfig {
    let workers = std::env::var(ENV_WORKERS).ok();
    let queue_capacity = std::env::var(ENV_QUEUE_CAPACITY).ok();
    resolve_config_from(workers.as_deref(), queue_capacity.as_deref())
}

/// Pure, deterministic parser for read-pool overrides (tested without mutating process env).
pub fn resolve_config_from(workers: Option<&str>, queue_capacity: Option<&str>) -> ReadPoolConfig {
    let default = ReadPoolConfig::default();
    let parsed_workers = workers
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<usize>().ok());
    if parsed_workers == Some(0) {
        return ReadPoolConfig::disabled();
    }
    let effective_workers = parsed_workers.unwrap_or(default.workers);
    let parsed_queue = queue_capacity
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0);
    let effective_queue = parsed_queue
        .unwrap_or_else(|| ReadPoolConfig::default_queue_capacity_for(effective_workers));
    ReadPoolConfig::bounded(effective_workers, effective_queue)
}

/// Resolves and installs the read-pool configuration into `host_node`.
pub fn install() -> ReadPoolConfig {
    let config = resolve_config();
    install_config(config);
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_node::door::read_pool::{MAX_QUEUE_CAPACITY, MAX_WORKERS};

    #[test]
    fn resolve_config_honors_defaults_disable_and_clamps() {
        let def = resolve_config_from(None, None);
        assert!(def.is_enabled());
        assert!((2..=16).contains(&def.workers));
        assert!(def.queue_capacity >= 64);

        let disabled = resolve_config_from(Some("0"), Some("512"));
        assert!(!disabled.is_enabled());
        assert_eq!(disabled, ReadPoolConfig::disabled());

        let custom = resolve_config_from(Some("8"), Some("256"));
        assert_eq!(custom, ReadPoolConfig::bounded(8, 256));

        let clamped = resolve_config_from(Some("9999"), Some("999999"));
        assert_eq!(clamped.workers, MAX_WORKERS);
        assert_eq!(clamped.queue_capacity, MAX_QUEUE_CAPACITY);

        let invalid = resolve_config_from(Some("not-a-number"), Some("0"));
        assert_eq!(invalid.workers, def.workers);
        assert_eq!(
            invalid.queue_capacity,
            ReadPoolConfig::default_queue_capacity_for(def.workers)
        );
    }
}
