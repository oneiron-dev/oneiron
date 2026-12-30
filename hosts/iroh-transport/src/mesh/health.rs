//! Local home health, not a claim about the peer or about every configured relay.
use super::*;
use std::time::Instant;

const FAIL_AFTER: Duration = Duration::from_secs(15);
const HOLD: Duration = Duration::from_secs(60);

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
    let RelayChoice::Private(raw) = &shared.config.relay else {
        return;
    };
    let urls: Vec<RelayUrl> = raw
        .iter()
        .map(|s| s.parse().expect("validated relay"))
        .collect();
    let mut status = shared.endpoint.home_relay_status();
    let mut stop = shared.stop.subscribe();
    let mut prev = None;
    let mut down = None;
    let mut held = None;
    while !*stop.borrow_and_update() {
        let now = Instant::now();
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
        if prev != Some((index, state)) {
            if state == "connected" {
                lock(&shared.redial).clear();
                shared.dial_wake.notify_one();
            }
            record(&shared, index, state);
            prev = Some((index, state));
        }
        // Let iroh choose and retry normally. A persistent disconnected home
        // (including a TLS or authorization failure) must not pin selection.
        if let Some((until, slot, url, config)) = held.take() {
            if now >= until {
                let _ = shared.endpoint.insert_relay(url, config).await;
                refresh_routes(&shared);
                record(&shared, Some(slot), "restored");
                prev = None;
            } else {
                held = Some((until, slot, url, config));
            }
            down = None;
        } else if let Some(slot) = index.filter(|_| urls.len() > 1 && state != "connected") {
            match down {
                Some((i, since)) if i == slot => {
                    if now.duration_since(since) >= FAIL_AFTER {
                        let url = urls[slot - 1].clone();
                        if let Some(config) = shared.endpoint.remove_relay(&url).await {
                            refresh_routes(&shared);
                            close_failed_links(&shared, &url);
                            held = Some((now + HOLD, slot, url, config));
                            record(&shared, Some(slot), "quarantined");
                            prev = None;
                        }
                        down = None;
                    }
                }
                _ => down = Some((slot, now)),
            }
        } else {
            down = None;
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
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
