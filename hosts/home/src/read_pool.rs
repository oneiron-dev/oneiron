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

/// Invalid overrides fall back to the defaults. Only an explicit zero disables the pool.
pub fn resolve_config_from(workers: Option<&str>, queue_capacity: Option<&str>) -> ReadPoolConfig {
    fn number(value: Option<&str>) -> Option<usize> {
        value?.trim().parse().ok()
    }
    let workers = match number(workers) {
        Some(0) => return ReadPoolConfig::disabled(),
        Some(n) => n,
        None => ReadPoolConfig::default().workers,
    };
    let capacity = number(queue_capacity)
        .filter(|&n| n > 0)
        .unwrap_or_else(|| ReadPoolConfig::default_queue_capacity_for(workers));
    ReadPoolConfig::bounded(workers, capacity)
}

/// Resolves and installs the read-pool configuration into `host_node`.
pub fn install() -> ReadPoolConfig {
    let config = resolve_config();
    install_config(config);
    pack_recall_ranking::prewarm::configure_max_readers(config.workers);
    config
}
