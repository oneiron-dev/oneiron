//! The configuration of one machine's mesh.

use iroh::RelayUrl;
use std::net::SocketAddr;
use std::time::Duration;

/// Maximum number of relays accepted in a private relay map.
const MAX_PRIVATE_RELAYS: usize = 4;

/// The environment variable that lets a release build use n0's public relays. They are for development and local
/// tests alone (cross-arch-0024 §4: production uses the house's own `iroh-relay` or Iroh Services).
pub const PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR: &str = "ONEIRON_PUBLIC_RELAYS_FOR_DEVELOPMENT";

/// Which relays carry what cannot go direct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayChoice {
    /// No relay: only direct paths (one network, a self-hoster's tailnet underneath, a fixed address).
    Disabled,
    /// A private relay map: the house's or the self-hoster's own `iroh-relay` servers, by URL.
    Private(Vec<String>),
    /// n0's public relays, for development alone: a release build refuses it unless
    /// [`PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR`] is `1`.
    PublicForDevelopment,
}

#[derive(Clone, Debug)]
pub struct MeshConfig {
    /// The addresses the endpoint binds; empty: every interface, a free port (IPv4 and IPv6), so a self-hoster who
    /// runs Tailscale or Headscale underneath is reached on that interface as on any other.
    pub listen: Vec<SocketAddr>,
    pub relay: RelayChoice,
    /// Root certificates (DER) trusted for a private relay besides the web's roots: a relay with a certificate of the
    /// self-hoster's own authority.
    pub relay_roots: Vec<Vec<u8>>,
    /// How long one dial (with its binding's presentation) may take.
    pub dial_wait: Duration,
    /// How long a peer that presented its binding waits for this machine's roster to judge it.
    pub judge_wait: Duration,
    /// The receive window of one stream: a bulk frame larger than it waits on its own stream, never on the
    /// interactive one.
    pub stream_window: u32,
    /// The receive window of a whole connection: kept well above a stream's, so a stalled bulk stream cannot take
    /// the room of the interactive one.
    pub connection_window: u32,
    /// The largest frame (and interactive block) taken from a peer; a peer that sends a larger one is cut.
    pub largest_frame: usize,
    /// The largest batch (the frames of one send, held until its last block is read) taken from a peer; a peer that
    /// sends a larger one is cut, and a send larger than it is refused here before a byte leaves.
    /// A lone frame may always carry its four-byte length in addition to its payload.
    pub largest_batch: usize,
    /// How many path receipts are kept.
    pub receipts_kept: usize,
}

impl Default for MeshConfig {
    fn default() -> MeshConfig {
        MeshConfig {
            listen: Vec::new(),
            relay: RelayChoice::Disabled,
            relay_roots: Vec::new(),
            dial_wait: Duration::from_secs(15),
            judge_wait: Duration::from_secs(10),
            stream_window: 1 << 20,
            connection_window: 64 << 20,
            largest_frame: 512 << 20,
            largest_batch: 512 << 20,
            receipts_kept: 512,
        }
    }
}

impl MeshConfig {
    pub(crate) fn relay_tls(&self) -> Option<iroh::tls::CaTlsConfig> {
        if self.relay_roots.is_empty() {
            return None;
        }
        let roots = self
            .relay_roots
            .iter()
            .cloned()
            .map(rustls::pki_types::CertificateDer::from);
        Some(iroh::tls::CaTlsConfig::embedded().with_extra_roots(roots))
    }

    /// Refuses n0's public relays in a release build unless the development variable is `1`, and rejects invalid
    /// relay URLs or degenerate limits before the endpoint binds.
    pub fn check(&self) -> Result<(), String> {
        let allow_dev_env =
            std::env::var_os(PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR).is_some_and(|v| v == "1");
        self.check_for_build(cfg!(debug_assertions), allow_dev_env)
    }

    /// Checks this configuration for an explicit build mode (`is_debug`) and development-relay switch
    /// (`allow_dev_env`).
    pub fn check_for_build(&self, is_debug: bool, allow_dev_env: bool) -> Result<(), String> {
        if self.relay == RelayChoice::PublicForDevelopment && !is_debug && !allow_dev_env {
            return Err(format!(
                "n0's public relays are for development alone; a release build uses a private relay map (set {PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR}=1 to develop with them)"
            ));
        }
        if let RelayChoice::Private(urls) = &self.relay {
            if !(1..=MAX_PRIVATE_RELAYS).contains(&urls.len()) {
                return Err("a private relay map takes 1 to 4 HTTPS origins".into());
            }
            let mut seen = std::collections::BTreeSet::new();
            for raw in urls {
                // Reject path syntax before URL parsing can normalize dot segments away.
                let authority = raw
                    .strip_prefix("https://")
                    .ok_or("expected an HTTPS origin")?;
                let authority = authority.strip_suffix('/').unwrap_or(authority);
                if raw.len() > 256
                    || authority.contains(['/', '@', '\\'])
                    || raw.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err("expected a private HTTPS origin".into());
                }
                let url = raw
                    .parse::<RelayUrl>()
                    .map_err(|_| "invalid private relay URL")?;
                let host = url.host_str().unwrap_or_default().trim_end_matches('.');
                if url.scheme() != "https"
                    || host.is_empty()
                    || url.port() == Some(0)
                    || url.path() != "/"
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                    || !seen.insert((host.to_owned(), url.port_or_known_default()))
                {
                    return Err(
                        "private relays must be distinct HTTPS origins without credentials, path, query or fragment"
                            .into(),
                    );
                }
            }
        } else if !self.relay_roots.is_empty() {
            return Err("extra relay roots require a private relay map".into());
        }
        if self.largest_frame == 0 {
            return Err("the largest frame must be at least one byte".into());
        }
        if self.largest_batch < self.largest_frame {
            return Err("a batch must be allowed at least one frame of the largest size".into());
        }
        if self.stream_window == 0 {
            return Err("the stream's window must be non-zero".into());
        }
        if self.connection_window <= self.stream_window {
            return Err("the connection's window must be larger than one stream's".into());
        }
        if self.dial_wait.is_zero() || self.judge_wait.is_zero() {
            return Err("dial_wait and judge_wait must be non-zero".into());
        }
        if self.receipts_kept == 0 {
            return Err("receipts_kept must be at least one".into());
        }
        Ok(())
    }
}

#[test]
fn default_batch_fits_one_maximum_frame_on_a_release_build() {
    let config = MeshConfig::default();
    assert!(config.check_for_build(false, false).is_ok());
    assert_eq!(config.largest_batch, 512 << 20);
    assert_eq!(config.largest_frame, config.largest_batch);
}
