//! Non-roster bootstrap. One bidi stream per completed handshake, three ordered
//! exchanges: hello/challenge, proof/admission, confirm/redeem. Never install a link.
use crate::receipt::ReceiptBook;
use crate::{MeshConfig, Outcome, PeerTicket, RelayChoice, Side, alpn};
use iroh::endpoint::{Connection, QuicTransportConfig, RecvStream, SendStream, VarInt, presets};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr, RelayUrl, TransportAddr};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::time::timeout;

const LIMIT: usize = 16 * 1024;
const SLOTS: usize = 4;
const CLIENT_WINDOW: u32 = 64 * 1024;
pub const LIFETIME: Duration = Duration::from_secs(45);
const IO: &str = "iroh join stream failed";
const TIMEOUT: &str = "iroh join timed out";

fn exporter(conn: &Connection) -> Result<[u8; 32], &'static str> {
    let mut value = [0; 32];
    conn.export_keying_material(&mut value, b"EXPORTER-oneiron-machine-join-v1", alpn::JOIN)
        .map_err(|_| IO)?;
    Ok(value)
}

async fn read(stream: &mut RecvStream) -> Result<Vec<u8>, &'static str> {
    let mut len = [0; 2];
    stream.read_exact(&mut len).await.map_err(|_| IO)?;
    let len = usize::from(u16::from_be_bytes(len));
    if len > LIMIT {
        return Err(IO);
    }
    let mut body = vec![0; len];
    stream.read_exact(&mut body).await.map_err(|_| IO)?;
    Ok(body)
}

async fn write(stream: &mut SendStream, body: &[u8]) -> Result<(), &'static str> {
    if body.len() > LIMIT {
        return Err(IO);
    }
    stream
        .write_all(&(body.len() as u16).to_be_bytes())
        .await
        .map_err(|_| IO)?;
    stream.write_all(body).await.map_err(|_| IO)
}

fn join_candidates(route: &PeerTicket) -> Result<Vec<EndpointAddr>, &'static str> {
    let full = route.endpoint_addr().map_err(|_| "invalid join ticket")?;
    let direct: Vec<SocketAddr> = full.ip_addrs().copied().collect();
    let mut relays: Vec<RelayUrl> = Vec::new();
    for raw in &route.relays {
        if let Ok(url) = raw.parse::<RelayUrl>()
            && !relays.contains(&url)
        {
            relays.push(url);
        }
    }
    if relays.len() <= 1 {
        return Ok(vec![full]);
    }
    Ok(relays
        .into_iter()
        .map(|relay| {
            let mut addrs: Vec<TransportAddr> = Vec::with_capacity(direct.len().saturating_add(1));
            for &ip in &direct {
                addrs.push(TransportAddr::Ip(ip));
            }
            addrs.push(TransportAddr::Relay(relay));
            EndpointAddr::from_parts(full.id, addrs)
        })
        .collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Hello,
    Prove,
    Confirm,
}

/// `binding` is local TLS exporter material, NOT a peer-supplied field.
pub struct Request {
    pub binding: [u8; 32],
    pub step: Step,
    pub body: Vec<u8>,
    reply: oneshot::Sender<(bool, Vec<u8>)>,
}

impl Request {
    pub fn abandoned(&self) -> bool {
        self.reply.is_closed()
    }
    pub fn answer(self, ok: bool, body: Vec<u8>) {
        let _ = self.reply.send((ok, body));
    }
}

#[derive(Clone)]
pub struct Listener {
    tx: mpsc::Sender<Request>,
    rx: Arc<Mutex<mpsc::Receiver<Request>>>,
    slots: Arc<Semaphore>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Listener {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, rx) = mpsc::channel(SLOTS);
        Self {
            tx,
            rx: Arc::new(Mutex::new(rx)),
            slots: Arc::new(Semaphore::new(SLOTS)),
            wake,
        }
    }
    pub fn take(&self) -> Option<Request> {
        self.rx.lock().ok()?.try_recv().ok()
    }
    async fn run(&self, conn: &Connection) -> Result<bool, &'static str> {
        let binding = exporter(conn)?;
        let (mut send, mut recv) = conn.accept_bi().await.map_err(|_| IO)?;
        let mut accepted = false;
        for step in [Step::Hello, Step::Prove, Step::Confirm] {
            let body = read(&mut recv).await?;
            match step {
                Step::Prove if body.is_empty() => return Err(IO),
                Step::Hello | Step::Confirm if !body.is_empty() => return Err(IO),
                _ => {}
            }
            if step == Step::Confirm {
                let mut extra = [0; 1];
                if recv.read(&mut extra).await.map_err(|_| IO)?.is_some() {
                    return Err(IO);
                }
            }
            let (reply, wait) = oneshot::channel();
            self.tx
                .try_send(Request {
                    binding,
                    step,
                    body,
                    reply,
                })
                .map_err(|_| IO)?;
            (self.wake)();
            let (ok, bytes) = wait.await.map_err(|_| IO)?;
            write(&mut send, &bytes).await?;
            if !ok {
                break;
            }
            accepted = step == Step::Confirm;
        }
        send.finish().map_err(|_| IO)?;
        let _ = send.stopped().await;
        Ok(accepted)
    }
}

pub(crate) struct Handler(pub Listener, pub Arc<Mutex<ReceiptBook>>);

impl std::fmt::Debug for Handler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Join")
    }
}

impl ProtocolHandler for Handler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let outcome = if let Ok(_slot) = self.0.slots.try_acquire() {
            if let Some(path) = conn.paths().iter().find(|p| p.is_selected()) {
                let kind = if path.is_relay() {
                    crate::PathKind::Relayed
                } else {
                    crate::PathKind::Direct
                };
                if let Ok(mut book) = self.1.lock() {
                    book.note(
                        Side::Accepted,
                        conn.remote_id().fmt_short().to_string(),
                        None,
                        alpn::JOIN,
                        Outcome::Connected(kind),
                    );
                }
            }
            match timeout(LIFETIME, self.0.run(&conn)).await {
                Ok(Ok(true)) => Outcome::Closed("path.join_answered".into()),
                Ok(Ok(false)) => Outcome::Refused("path.join_refused".into()),
                _ => Outcome::Refused("path.join_incomplete".into()),
            }
        } else {
            Outcome::Refused("path.join_busy".into())
        };
        conn.close(VarInt::from_u32(0), b"");
        if let Ok(mut book) = self.1.lock() {
            book.note(
                Side::Accepted,
                conn.remote_id().fmt_short().to_string(),
                None,
                alpn::JOIN,
                outcome,
            );
        }
        (self.0.wake)();
        Ok(())
    }
}

/// Temporary outbound-only endpoint. Its random id has no roster authority. The
/// authenticated machine key is proved over this connection, not this random id.
pub struct Client {
    send: SendStream,
    recv: RecvStream,
    conn: Connection,
    endpoint: Endpoint,
    rt: Runtime,
}

impl Client {
    pub fn connect(ticket: &PeerTicket, config: &MeshConfig, direct: bool) -> Result<Self, String> {
        config.check()?;
        let mut route = ticket.clone();
        // A ticket is not permission to contact a third-party relay.
        route.relays = match &config.relay {
            RelayChoice::Private(urls) if urls.iter().all(|s| s.starts_with("https://")) => {
                urls.clone()
            }
            RelayChoice::Disabled => Vec::new(),
            _ => return Err("join needs private HTTPS relays or a direct path".into()),
        };
        if !direct {
            route.direct.clear();
        }
        if route.direct.is_empty() && route.relays.is_empty() {
            return Err("no join route".into());
        }
        let candidates = join_candidates(&route)?;
        let expected = candidates[0].id;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| IO)?;
        let (endpoint, conn, send, recv) = rt.block_on(async {
            let overall = tokio::time::Instant::now() + config.dial_wait;
            let mode = crate::mesh::relay_mode(&config.relay)
                .map_err(|_| "invalid join relay configuration")?;
            let transport = QuicTransportConfig::builder()
                .stream_receive_window(VarInt::from_u32(CLIENT_WINDOW))
                .receive_window(VarInt::from_u32(CLIENT_WINDOW))
                .send_window(u64::from(CLIENT_WINDOW))
                .max_concurrent_uni_streams(VarInt::from_u32(0))
                .max_concurrent_bidi_streams(VarInt::from_u32(0))
                .datagram_receive_buffer_size(None)
                .build();
            let mut builder = Endpoint::builder(presets::Minimal)
                .transport_config(transport)
                .relay_mode(mode);
            if !direct || !config.listen.is_empty() {
                builder = builder.clear_ip_transports();
            }
            if direct {
                for addr in &config.listen {
                    let mut local = *addr;
                    local.set_port(0);
                    builder = builder.bind_addr(local).map_err(|_| IO)?;
                }
            }
            if !config.relay_roots.is_empty() {
                let roots = config
                    .relay_roots
                    .iter()
                    .cloned()
                    .map(rustls::pki_types::CertificateDer::from);
                builder = builder
                    .ca_tls_config(iroh::tls::CaTlsConfig::embedded().with_extra_roots(roots));
            }
            let endpoint = tokio::time::timeout_at(overall, builder.bind())
                .await
                .map_err(|_| TIMEOUT)?
                .map_err(|_| IO)?;
            let count = candidates.len();
            let mut last_err = IO;
            for (idx, addr) in candidates.into_iter().enumerate() {
                let now = tokio::time::Instant::now();
                let remaining = overall.saturating_duration_since(now);
                if remaining.is_zero() {
                    last_err = TIMEOUT;
                    break;
                }
                let left = (count - idx) as u32;
                let step_deadline = now + (remaining / left);
                let step = tokio::time::timeout_at(step_deadline, async {
                    let conn = endpoint.connect(addr, alpn::JOIN).await.map_err(|_| IO)?;
                    if conn.remote_id() != expected {
                        conn.close(VarInt::from_u32(0), b"");
                        return Err(IO);
                    }
                    let (send, recv) = conn.open_bi().await.map_err(|_| IO)?;
                    Ok((conn, send, recv))
                })
                .await;
                match step {
                    Ok(Ok((conn, send, recv))) => return Ok((endpoint, conn, send, recv)),
                    Ok(Err(err)) => last_err = err,
                    Err(_) => last_err = TIMEOUT,
                }
            }
            let _ = timeout(Duration::from_secs(1), endpoint.close()).await;
            Err(last_err)
        })?;
        Ok(Self {
            send,
            recv,
            conn,
            endpoint,
            rt,
        })
    }
    pub fn binding(&self) -> Result<[u8; 32], &'static str> {
        exporter(&self.conn)
    }
    pub fn exchange(&mut self, body: &[u8], last: bool) -> Result<Vec<u8>, &'static str> {
        self.rt.block_on(async {
            timeout(Duration::from_secs(15), async {
                write(&mut self.send, body).await?;
                if last {
                    self.send.finish().map_err(|_| IO)?;
                }
                read(&mut self.recv).await
            })
            .await
            .map_err(|_| TIMEOUT)?
        })
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.conn.close(VarInt::from_u32(0), b"");
        self.rt.block_on(async {
            let _ = timeout(Duration::from_secs(2), self.endpoint.close()).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, TransportIdentity};
    use core_replica::path::PURPOSE_TRANSPORT_BINDING;
    use core_secret::Keystore;
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::Instant;

    fn sample_identity() -> TransportIdentity {
        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let signer = ks.signer_for(&handle, PURPOSE_TRANSPORT_BINDING).unwrap();
        TransportIdentity::of_machine(&signer).unwrap()
    }

    #[test]
    fn join_client_refuses_public_relays_and_splits_private_relay_candidates() {
        let id = sample_identity();
        let untrusted = PeerTicket {
            binding: id.binding().clone(),
            direct: Vec::new(),
            relays: vec!["https://untrusted.invalid".into()],
        };
        let pub_cfg = MeshConfig {
            relay: RelayChoice::PublicForDevelopment,
            ..MeshConfig::default()
        };
        assert!(Client::connect(&untrusted, &pub_cfg, false).is_err());
        let disabled = MeshConfig {
            relay: RelayChoice::Disabled,
            ..MeshConfig::default()
        };
        assert_eq!(
            Client::connect(&untrusted, &disabled, false)
                .err()
                .as_deref(),
            Some("no join route")
        );
        assert_eq!(
            Client::connect(&untrusted, &disabled, true)
                .err()
                .as_deref(),
            Some("no join route")
        );

        let paired = PeerTicket {
            binding: id.binding().clone(),
            direct: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4242)],
            relays: vec![
                "https://r1.example.org".into(),
                "https://r2.example.org".into(),
            ],
        };
        let candidates = join_candidates(&paired).unwrap();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].id, candidates[1].id);
        assert_eq!(candidates[0].relay_urls().count(), 1);
        assert_eq!(candidates[1].relay_urls().count(), 1);
        assert_ne!(
            candidates[0].relay_urls().next(),
            candidates[1].relay_urls().next()
        );
    }

    #[test]
    fn join_completes_three_step_exchange_with_matching_binding_without_installing_a_link() {
        let id = sample_identity();
        let config = MeshConfig {
            listen: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)],
            relay: RelayChoice::Disabled,
            ..MeshConfig::default()
        };
        let listener = Listener::new(Arc::new(|| {}));
        let mesh = Mesh::start_with_join(&id, config.clone(), true, Some(listener.clone()))
            .expect("mesh with join starts");
        let ticket = mesh.ticket();

        let server_listener = listener.clone();
        let server = std::thread::spawn(move || {
            let mut bindings = Vec::new();
            for (expected_step, expected_body, reply) in [
                (Step::Hello, b"".as_slice(), b"hello".as_slice()),
                (Step::Prove, b"proof".as_slice(), b"admitted".as_slice()),
                (Step::Confirm, b"".as_slice(), b"confirmed".as_slice()),
            ] {
                let deadline = Instant::now() + Duration::from_secs(10);
                let req = loop {
                    if let Some(req) = server_listener.take() {
                        break req;
                    }
                    assert!(Instant::now() < deadline, "missing {expected_step:?}");
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert_eq!(req.step, expected_step);
                assert_eq!(req.body, expected_body);
                bindings.push(req.binding);
                req.answer(true, reply.to_vec());
            }
            bindings
        });

        let mut client = Client::connect(&ticket, &config, true).expect("join connects");
        let client_binding = client.binding().expect("client exporter");
        assert_eq!(client.exchange(&[], false).unwrap(), b"hello");
        assert_eq!(client.exchange(b"proof", false).unwrap(), b"admitted");
        assert_eq!(client.exchange(&[], true).unwrap(), b"confirmed");
        drop(client);

        let bindings = server.join().unwrap();
        assert_eq!(bindings, vec![client_binding; 3]);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !mesh.receipts().iter().any(|r| {
            r.protocol == "oneiron/join/1"
                && r.outcome == Outcome::Closed("path.join_answered".into())
        }) {
            assert!(Instant::now() < deadline, "missing join_answered receipt");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(mesh.counts().connections, 0);
    }
}
