//! Local home health, not a claim about the peer or about every configured relay.
use super::*;
use std::time::Instant;

const WATCH_TICK: Duration = Duration::from_secs(1);
const SUSPEND_THRESHOLD: Duration = Duration::from_secs(10);
const FAIL_AFTER: Duration = Duration::from_secs(15);
const INITIAL_QUARANTINE_HOLD: Duration = Duration::from_secs(60);
const MAX_QUARANTINE_HOLD: Duration = Duration::from_secs(900);
const STABLE_RESET_AFTER: Duration = Duration::from_secs(120);

fn detect_suspend_jump(
    mono_elapsed: Duration,
    wall_elapsed: Option<Duration>,
    expected_tick: Duration,
    threshold: Duration,
) -> bool {
    let limit = expected_tick.saturating_add(threshold);
    mono_elapsed > limit || wall_elapsed.is_some_and(|elapsed| elapsed > limit)
}

struct SuspendWatcher {
    mono: Instant,
    wall: SystemTime,
}

impl SuspendWatcher {
    fn new() -> Self {
        Self {
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn tick(&mut self, now: Instant) -> bool {
        let wall = SystemTime::now();
        let resumed = detect_suspend_jump(
            now.duration_since(self.mono),
            wall.duration_since(self.wall).ok(),
            WATCH_TICK,
            SUSPEND_THRESHOLD,
        );
        self.mono = now;
        self.wall = wall;
        resumed
    }
}

struct HeldRelay {
    until: Instant,
    slot: usize,
    config: Arc<iroh::RelayConfig>,
}

/// Only the selected home can demonstrate continuous health. An unobserved
/// relay keeps its last hold, but gets no credit for time off the map.
#[derive(Default)]
struct QuarantineTracker {
    holds: BTreeMap<usize, Duration>,
    observed: Option<(usize, bool, Instant)>,
}

impl QuarantineTracker {
    /// Returns the slot due for quarantine, if any. A change of home or of
    /// connectivity starts a new interval, not a continuation of the old one.
    fn observe(&mut self, slot: Option<usize>, connected: bool, now: Instant) -> Option<usize> {
        let Some(slot) = slot else {
            self.observed = None;
            return None;
        };
        let since = match self.observed {
            Some((last, up, since)) if last == slot && up == connected => since,
            _ => now,
        };
        self.observed = Some((slot, connected, since));
        let elapsed = now.duration_since(since);
        if connected && elapsed >= STABLE_RESET_AFTER {
            self.holds.remove(&slot);
        }
        if !connected && elapsed >= FAIL_AFTER {
            self.observed = None;
            return Some(slot);
        }
        None
    }

    fn quarantine(&mut self, slot: usize) -> Duration {
        *self
            .holds
            .entry(slot)
            .and_modify(|hold| *hold = (*hold * 2).min(MAX_QUARANTINE_HOLD))
            .or_insert(INITIAL_QUARANTINE_HOLD)
    }

    fn reset_all(&mut self) {
        self.holds.clear();
        self.observed = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayHealth {
    pub seq: u64,
    pub at_ms: u64,
    /// One-based index into the operator's map; no address or error text.
    pub relay: Option<usize>,
    pub state: &'static str,
}

fn record(shared: &Shared, relay: Option<usize>, state: &'static str) {
    let mut rows = lock(&shared.health);
    let seq = rows.front().map_or(1, |r| r.seq + 1);
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    rows.push_front(RelayHealth {
        seq,
        at_ms,
        relay,
        state,
    });
    rows.truncate(128);
    drop(rows);
    shared.wake_host();
}

/// Update the same lookup that add_peer populates. Tickets retain the full map for restoration.
fn refresh_routes(shared: &Shared) {
    for ticket in lock(&shared.tickets).values() {
        let id = EndpointId::from_bytes(&ticket.binding.endpoint).expect("validated binding");
        if let Some(info) = shared.lookup.get_endpoint_info(id) {
            let addr = shared.active_addr(info.into_endpoint_addr());
            shared.lookup.set_endpoint_info(addr);
        }
    }
}

/// Removing a home changes iroh's relay selection, not the selected path of an existing
/// QUIC connection. Let watch_close redial just those links, leaving direct paths alone.
fn close_failed_links(shared: &Shared, url: &RelayUrl) {
    let failed = TransportAddr::Relay(url.clone());
    for link in lock(&shared.links).values() {
        let paths = link.conn.paths();
        if paths
            .iter()
            .any(|p| p.is_selected() && p.remote_addr() == &failed)
        {
            link.conn.close(VarInt::from_u32(CLOSE_STOPPING), b"");
        }
    }
}

pub(super) async fn watch_home(shared: Arc<Shared>) {
    let urls: Vec<RelayUrl> = match &shared.config.relay {
        RelayChoice::Private(raw) => raw
            .iter()
            .map(|s| s.parse().expect("validated relay"))
            .collect(),
        _ => Vec::new(),
    };
    let mut status = shared.endpoint.home_relay_status();
    let mut stop = shared.stop.subscribe();
    let mut suspend = SuspendWatcher::new();
    let mut tracker = QuarantineTracker::default();
    let mut prev = None;
    let mut held: Option<HeldRelay> = None;
    while !*stop.borrow_and_update() {
        let now = Instant::now();
        let resumed = suspend.tick(now);
        let current = status.get();
        let home = current.first();
        let index = home
            .and_then(|r| urls.iter().position(|u| u == r.url()))
            .map(|i| i + 1);
        let state = match home {
            None => "selecting",
            Some(r) if r.is_connected() => "connected",
            Some(r) if r.auth_denied_reason().is_some() => "denied",
            Some(r) if r.last_error().is_some() => "failed",
            Some(_) => "connecting",
        };
        if resumed {
            // Neither outage time nor apparent stability during sleep counts.
            tracker.reset_all();
        }
        // Never remove a second home while the first is still quarantined,
        // but do count continuous uptime of the surviving home.
        let connected = state == "connected";
        let watched = index.filter(|_| connected || (urls.len() > 1 && held.is_none()));
        let failed = tracker.observe(watched, connected, now);
        let changed = !urls.is_empty() && prev != Some((index, state));
        if changed {
            record(&shared, index, state);
            prev = Some((index, state));
        }
        if let Some(home) = held.take_if(|h| resumed || now >= h.until) {
            let url = urls[home.slot - 1].clone();
            let _ = shared.endpoint.insert_relay(url, home.config).await;
            refresh_routes(&shared);
            record(&shared, Some(home.slot), "restored");
            prev = None;
        } else if resumed {
            refresh_routes(&shared);
        }
        if resumed || (changed && connected) {
            shared.reset_redial();
            shared.dial_wake.notify_one();
        }
        if resumed {
            record(&shared, index, "resumed");
        }
        if let Some(slot) = failed {
            let url = &urls[slot - 1];
            if let Some(config) = shared.endpoint.remove_relay(url).await {
                refresh_routes(&shared);
                close_failed_links(&shared, url);
                held = Some(HeldRelay {
                    until: now + tracker.quarantine(slot),
                    slot,
                    config,
                });
                record(&shared, Some(slot), "quarantined");
                prev = None;
            }
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(WATCH_TICK) => {}
        }
    }
}

/// Optional bearer credential for all private origins, never stored in tickets,
/// MeshConfig (Debug), CLI arguments, error details or receipts.
pub(super) fn token() -> Result<Option<String>, MeshFault> {
    let Some(path) = std::env::var_os("ONEIRON_IROH_RELAY_TOKEN_FILE") else {
        return Ok(None);
    };
    let fail =
        || MeshFault("expected an absolute private 0600 relay token file, one ASCII line".into());
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(fail())
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::fs::PermissionsExt;
        let path = std::path::Path::new(&path);
        if !path.is_absolute() || !path.symlink_metadata().map_err(|_| fail())?.is_file() {
            return Err(fail());
        }
        let file = std::fs::File::open(path).map_err(|_| fail())?;
        let meta = file.metadata().map_err(|_| fail())?;
        if !meta.is_file() || meta.permissions().mode() & 0o777 != 0o600 {
            return Err(fail());
        }
        let mut text = String::new();
        file.take(1026)
            .read_to_string(&mut text)
            .map_err(|_| fail())?;
        if text.ends_with('\n') {
            text.pop();
        }
        if !(32..=1024).contains(&text.len()) || !text.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(fail());
        }
        Ok(Some(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_jump_needs_only_one_forward_clock_beyond_the_tick_allowance() {
        let jump = |mono, wall: Option<u64>| {
            detect_suspend_jump(
                Duration::from_secs(mono),
                wall.map(Duration::from_secs),
                WATCH_TICK,
                SUSPEND_THRESHOLD,
            )
        };
        assert!(!jump(1, Some(1)));
        assert!(!jump(11, Some(11)));
        assert!(jump(1, Some(15)));
        assert!(jump(15, Some(1)));
        assert!(!jump(1, None));
        assert!(jump(15, None));
    }

    #[test]
    fn quarantine_escalates_per_slot_until_resume() {
        let mut tracker = QuarantineTracker::default();
        for seconds in [60, 120, 240, 480, 900, 900] {
            assert_eq!(tracker.quarantine(1), Duration::from_secs(seconds));
        }
        assert_eq!(tracker.quarantine(2), Duration::from_secs(60));
        tracker.reset_all();
        assert_eq!(tracker.quarantine(1), Duration::from_secs(60));
        assert_eq!(tracker.quarantine(2), Duration::from_secs(60));
    }

    #[test]
    fn only_continuous_connection_to_the_same_home_resets_its_streak() {
        let mut tracker = QuarantineTracker::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        tracker.quarantine(1);
        tracker.observe(Some(1), true, start);
        tracker.observe(Some(1), true, at(119));
        tracker.observe(Some(1), false, at(120));
        tracker.observe(Some(1), true, at(130));
        tracker.observe(Some(1), true, at(140));
        tracker.observe(Some(1), false, at(141));
        assert_eq!(tracker.observe(Some(1), false, at(156)), Some(1));
        assert_eq!(tracker.quarantine(1), Duration::from_secs(120));
        tracker.quarantine(2);
        tracker.observe(Some(1), true, at(300));
        tracker.observe(Some(1), true, at(420));
        assert_eq!(tracker.quarantine(1), Duration::from_secs(60));
        assert_eq!(tracker.quarantine(2), Duration::from_secs(120));
    }
}
