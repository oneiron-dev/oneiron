//! The path between machines over iroh (OF-535, cross-arch-0019 `#iroh`): the host's `Port` on
//! `host_iroh_transport::Mesh`. A user's machines reach each other with no open inbound port, no tailnet and no SSH:
//! QUIC, hole-punched where the networks allow it and carried by a private relay where they do not.
//!
//! - **Identity.** The mesh starts in the first turn in which the Gate lends this machine's transport binding signer
//!   (`Gate::transport_binding_signer`: after the open of a vault, and on a joining copy once it answered its
//!   pairing link). Its endpoint id is derived from the machine's own key; the binding is signed by it.
//! - **Roster.** At the start of every turn the host hands the path the Gate (`Host::follow_roster`): each machine
//!   the mesh knows a binding of is judged by `Gate::verify_peer_membership` (in the vault, standing, with that
//!   key; or, before the log arrives, the machine whose pairing link this copy answered). Admitted machines are
//!   granted the replica protocol. A machine judged out after it was admitted is cut at once. The Gate still judges
//!   every unit that arrives (`receive`): the path's admission is no authority.
//! - **Lanes.** A frame of large bytes (`frame::PIECE`: an artifact's or a medium's piece) travels on a bulk stream
//!   of its own; every other frame (units, their parts and ends, words) on the connection's interactive stream, in
//!   order, compressed with zstd.
//! - **Owner's read.** The machine's ticket stands in `<keys>/iroh-ticket` (one line, for the joining machine or its
//!   QR code), path receipts in `<keys>/iroh-path-receipts.json` and private relay home transitions in
//!   `<keys>/iroh-relay-health.json`, all readable by the owner alone.

use super::{DoorPath, FollowsRoster, Given};
use core_base::register::Refusal;
use core_gate::Gate;
use core_machine::MachineId;
use core_replica::path::Port;
use host_iroh_transport::BulkSendOutcome;
pub use host_iroh_transport::{
    Judgement, LONGEST_TICKET, Lane, Mesh, MeshConfig, MeshCounts, Outcome, PathKind, PathReceipt,
    PeerTicket, RelayChoice, RelayHealth, Side, TransportIdentity, alpn, words,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The file of the keys folder that holds this machine's ticket, one line.
pub const TICKET_FILE: &str = "iroh-ticket";
/// The file of the keys folder that holds the path receipts, newest first, as JSON.
pub const RECEIPTS_FILE: &str = "iroh-path-receipts.json";
/// The file of the keys folder that holds the sampled relay home transitions, newest first, as JSON.
pub const RELAY_HEALTH_FILE: &str = "iroh-relay-health.json";

/// The iroh path's choices, from the flags of `run` and `machine join`.
#[derive(Clone, Debug)]
pub struct IrohOptions {
    /// `--iroh off`: the host keeps the door-to-door path alone.
    pub off: bool,
    /// `--iroh relay-only`: no direct path at all, everything through the relay.
    pub direct_paths: bool,
    pub config: MeshConfig,
    /// The machines named by `--iroh-peer <ticket>`.
    pub peers: Vec<PeerTicket>,
}

impl Default for IrohOptions {
    fn default() -> IrohOptions {
        IrohOptions {
            off: false,
            direct_paths: true,
            config: MeshConfig::default(),
            peers: Vec::new(),
        }
    }
}

impl IrohOptions {
    /// Reads one flag that names the iroh path; `None` when the flag is not one of them.
    /// - `--iroh on|off|relay-only`
    /// - `--iroh-listen <ip:port>` (repeatable; default: every interface, a free port)
    /// - `--iroh-relay <https URL>` (repeatable: the private relay map) or `--iroh-relay public-for-development`
    /// - `--iroh-relay-root <file>` (a PEM or DER certificate trusted for the private relay)
    /// - `--iroh-peer <ticket>` or `--iroh-peer @<file>` (a peer's ticket line)
    pub fn read_flag(&mut self, flag: &str, value: &str) -> Option<Result<(), String>> {
        Some(match flag {
            "--iroh" => match value {
                "on" => {
                    self.off = false;
                    self.direct_paths = true;
                    Ok(())
                }
                "off" => {
                    self.off = true;
                    Ok(())
                }
                "relay-only" => {
                    self.off = false;
                    self.direct_paths = false;
                    Ok(())
                }
                other => Err(format!("--iroh takes on, off or relay-only: {other}")),
            },
            "--iroh-listen" => match value.parse::<SocketAddr>() {
                Ok(addr)
                    if self
                        .config
                        .listen
                        .iter()
                        .any(|kept| kept.is_ipv4() == addr.is_ipv4()) =>
                {
                    Err(format!(
                        "--iroh-listen takes one IPv4 and one IPv6 address: {value} is a second of its family"
                    ))
                }
                Ok(addr) => {
                    self.config.listen.push(addr);
                    Ok(())
                }
                Err(_) => Err(format!("--iroh-listen takes an ip:port: {value}")),
            },
            "--iroh-relay" if value == "public-for-development" => {
                if self.config.relay != RelayChoice::Disabled {
                    return Some(Err("do not mix public and private relays".into()));
                }
                self.config.relay = RelayChoice::PublicForDevelopment;
                Ok(())
            }
            "--iroh-relay" => {
                if !value.starts_with("https://")
                    || self.config.relay == RelayChoice::PublicForDevelopment
                {
                    return Some(Err(
                        "use private HTTPS origins only; do not mix relay modes".into(),
                    ));
                }
                let prev = self.config.relay.clone();
                match &mut self.config.relay {
                    RelayChoice::Private(urls) => urls.push(value.to_string()),
                    other => *other = RelayChoice::Private(vec![value.to_string()]),
                }
                if let Err(err) = self.config.check() {
                    self.config.relay = prev;
                    return Some(Err(err));
                }
                Ok(())
            }
            "--iroh-relay-root" => {
                read_roots(Path::new(value)).map(|roots| self.config.relay_roots.extend(roots))
            }
            "--iroh-peer" => {
                let text = match value.strip_prefix('@') {
                    Some(file) => match read_bounded_bytes(Path::new(file), LONGEST_TICKET + 64) {
                        Ok(bytes) => match String::from_utf8(bytes) {
                            Ok(text) => text,
                            Err(_) => return Some(Err(format!("--iroh-peer {file} is not UTF-8"))),
                        },
                        Err(e) => return Some(Err(format!("--iroh-peer cannot read {file}: {e}"))),
                    },
                    None => value.to_string(),
                };
                match PeerTicket::from_text(&text) {
                    Ok(ticket) => {
                        self.keep_peer(ticket);
                        Ok(())
                    }
                    Err(fault) => Err(format!("--iroh-peer: {fault}")),
                }
            }
            _ => return None,
        })
    }
    /// The machines named by `--iroh-peer`, which the host meets.
    pub fn peer_machines(&self) -> Vec<MachineId> {
        self.peers.iter().map(PeerTicket::machine).collect()
    }
    /// Keeps a peer's ticket, in place of an older one of the same machine.
    pub fn keep_peer(&mut self, ticket: PeerTicket) {
        match self
            .peers
            .iter_mut()
            .find(|kept| kept.machine() == ticket.machine())
        {
            Some(kept) => *kept = ticket,
            None => self.peers.push(ticket),
        }
    }
}

const MAX_ROOT_CERT_FILE: usize = 1 << 20;

fn read_bounded_bytes(file: &Path, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    f.take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!("file exceeds the {limit}-byte bound"));
    }
    Ok(bytes)
}

fn read_roots(file: &Path) -> Result<Vec<Vec<u8>>, String> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    let bytes = read_bounded_bytes(file, MAX_ROOT_CERT_FILE)
        .map_err(|e| format!("--iroh-relay-root cannot read {}: {e}", file.display()))?;
    let pem: Vec<Vec<u8>> = CertificateDer::pem_slice_iter(&bytes)
        .map(|cert| {
            cert.map(|c| c.to_vec())
                .map_err(|_| "invalid relay certificate")
        })
        .collect::<Result<_, _>>()?;
    let roots = if !pem.is_empty() {
        pem
    } else if bytes.first() == Some(&0x30) {
        vec![bytes]
    } else {
        return Err("--iroh-relay-root holds no certificate (PEM or DER)".into());
    };
    let mut check = rustls::RootCertStore::empty();
    for der in &roots {
        check
            .add(CertificateDer::from(der.as_slice()))
            .map_err(|_| "invalid relay root DER")?;
    }
    Ok(roots)
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    options: Mutex<IrohOptions>,
    keys: Option<PathBuf>,
    mesh: Mutex<Option<Mesh>>,
    fault: Mutex<Option<String>>,
    wake: Mutex<Option<Wake>>,
    join: Mutex<Option<host_iroh_transport::join::Listener>>,
    offline: Mutex<bool>,
    /// The receipts of the meshes this path closed (newest first): a mesh that starts again carries them on.
    earlier_receipts: Mutex<Vec<PathReceipt>>,
    written_receipts: AtomicU64,
    written_health: AtomicU64,
    written_ticket: Mutex<String>,
}

impl Drop for Inner {
    /// The last clone of the path is dropped (the program stops): the mesh closes, and the receipts of its last
    /// closes are written for the owner.
    fn drop(&mut self) {
        let mesh = self
            .mesh
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut mesh) = mesh {
            mesh.close();
            if let Some(keys) = &self.keys {
                write_receipts(keys, &mesh);
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The host's path over iroh. Clones share one mesh.
#[derive(Clone)]
pub struct IrohPath {
    inner: Arc<Inner>,
}

impl IrohPath {
    /// A path that starts its mesh at the first turn the Gate lends the transport signer. `keys` is where the ticket
    /// and the receipts are written for the owner (none: nothing is written).
    pub fn new(options: IrohOptions, keys: Option<PathBuf>) -> IrohPath {
        IrohPath {
            inner: Arc::new(Inner {
                options: Mutex::new(options),
                keys,
                mesh: Mutex::new(None),
                fault: Mutex::new(None),
                wake: Mutex::new(None),
                join: Mutex::new(None),
                offline: Mutex::new(false),
                earlier_receipts: Mutex::new(Vec::new()),
                written_receipts: AtomicU64::new(0),
                written_health: AtomicU64::new(0),
                written_ticket: Mutex::new(String::new()),
            }),
        }
    }
    fn with_mesh<R>(&self, f: impl FnOnce(&Mesh) -> R) -> Option<R> {
        lock(&self.inner.mesh).as_ref().map(f)
    }
    /// What wakes the host's loop when frames arrive or a dial ends (the door's loop while it serves).
    pub fn wake_with(&self, wake: Wake) {
        *lock(&self.inner.wake) = Some(wake.clone());
        self.with_mesh(|mesh| mesh.set_wake(wake));
    }
    /// Whether the mesh runs.
    pub fn started(&self) -> bool {
        self.with_mesh(|_| ()).is_some()
    }
    /// Why the mesh did not start, when it did not.
    pub fn fault(&self) -> Option<String> {
        lock(&self.inner.fault).clone()
    }
    /// This machine's ticket, once the mesh runs (waiting a little for its first addresses).
    pub fn ticket(&self) -> Option<PeerTicket> {
        self.with_mesh(Mesh::ticket)
    }
    pub(crate) fn ticket_now(&self) -> Option<PeerTicket> {
        self.with_mesh(Mesh::ticket_now)
    }
    /// Takes a peer's ticket: validated first, handed to a running mesh at once, and kept for a mesh that starts later.
    pub fn add_peer(&self, ticket: PeerTicket) -> Result<MachineId, String> {
        ticket.check().map_err(|fault| fault.to_string())?;
        let machine = ticket.machine();
        if let Some(Err(fault)) = self.with_mesh(|mesh| mesh.add_peer(ticket.clone())) {
            return Err(fault.to_string());
        }
        lock(&self.inner.options).keep_peer(ticket);
        Ok(machine)
    }
    /// Whether the mesh has a way to `machine`: a live connection, or a ticket to dial.
    pub fn routes_to(&self, machine: MachineId) -> bool {
        self.with_mesh(|mesh| mesh.has_route(machine))
            .unwrap_or(false)
    }
    pub fn is_connected(&self, machine: MachineId) -> bool {
        self.with_mesh(|mesh| mesh.is_connected(machine))
            .unwrap_or(false)
    }
    pub fn path_to(&self, machine: MachineId) -> Option<PathKind> {
        self.with_mesh(|mesh| mesh.path_to(machine)).flatten()
    }
    /// The path receipts, newest first (preserved across offline periods).
    pub fn receipts(&self) -> Vec<PathReceipt> {
        self.with_mesh(Mesh::receipts)
            .unwrap_or_else(|| lock(&self.inner.earlier_receipts).clone())
    }
    /// Sampled local relay home transitions, newest first.
    pub fn relay_health(&self) -> Vec<RelayHealth> {
        self.with_mesh(Mesh::relay_health).unwrap_or_default()
    }
    pub fn counts(&self) -> MeshCounts {
        self.with_mesh(Mesh::counts).unwrap_or_default()
    }
    /// Holds (or releases) the reading of bulk streams after their first piece (`Mesh::hold_bulk_receive`).
    #[doc(hidden)]
    pub fn hold_bulk_receive(&self, hold: bool) {
        self.with_mesh(|mesh| mesh.hold_bulk_receive(hold));
    }
    /// Takes the machine off the network (its endpoint closes, every connection with it; a send is refused) or puts
    /// it back (the next turn binds again, on the same addresses, with the same identity and the peers it knew).
    pub fn set_offline(&self, offline: bool) {
        *lock(&self.inner.offline) = offline;
        if offline {
            let mesh = lock(&self.inner.mesh).take();
            if let Some(mut mesh) = mesh {
                // The options are the one store of the peers' tickets (every ticket a mesh holds came through them).
                let mut options = lock(&self.inner.options);
                if options.direct_paths {
                    // The machine comes back where its peers' tickets say it is: the same sockets, the same port
                    // (one of each family, as the endpoint binds them).
                    let mut listen: Vec<SocketAddr> = Vec::new();
                    for addr in mesh.bound() {
                        if !listen.iter().any(|kept| kept.is_ipv4() == addr.is_ipv4()) {
                            listen.push(addr);
                        }
                    }
                    options.config.listen = listen;
                }
                drop(options);
                mesh.close();
                if let Some(keys) = &self.inner.keys
                    && write_receipts(keys, &mesh)
                {
                    self.inner
                        .written_receipts
                        .store(mesh.receipts_seq(), Ordering::Relaxed);
                }
                *lock(&self.inner.earlier_receipts) = mesh.receipts();
            }
        } else {
            *lock(&self.inner.fault) = None;
        }
    }

    /// Starts the mesh when it is not running and the Gate lends the transport signer.
    fn start_if_ready(&self, gate: &Gate) {
        if lock(&self.inner.mesh).is_some()
            || *lock(&self.inner.offline)
            || lock(&self.inner.fault).is_some()
        {
            return;
        }
        let options = lock(&self.inner.options).clone();
        if options.off {
            return;
        }
        let Some(signer) = gate.transport_binding_signer() else {
            return;
        };
        let started = TransportIdentity::of_machine(&signer)
            .map_err(|fault| fault.to_string())
            .and_then(|identity| {
                Mesh::start_with_join(
                    &identity,
                    options.config.clone(),
                    options.direct_paths,
                    lock(&self.inner.join).clone(),
                )
                .map_err(|fault| fault.to_string())
            });
        let mesh = match started {
            Ok(mesh) => mesh,
            Err(why) => {
                eprintln!(
                    "host.iroh: the iroh path did not start, the door-to-door path stays: {why}"
                );
                *lock(&self.inner.fault) = Some(why);
                return;
            }
        };
        if let Some(wake) = lock(&self.inner.wake).clone() {
            mesh.set_wake(wake);
        }
        mesh.carry_receipts(std::mem::take(&mut *lock(&self.inner.earlier_receipts)));
        for ticket in &options.peers {
            if let Err(fault) = mesh.add_peer(ticket.clone()) {
                eprintln!(
                    "host.iroh: the ticket of {} is not taken: {fault}",
                    ticket.machine()
                );
            }
        }
        let relay = match &options.config.relay {
            RelayChoice::Disabled => "no relay".to_string(),
            RelayChoice::Private(urls) => format!("private relays {}", urls.join(", ")),
            RelayChoice::PublicForDevelopment => {
                "n0's public relays (development only)".to_string()
            }
        };
        eprintln!(
            "host.iroh: endpoint {} of the machine {} bound at {:?}, {relay}{}",
            mesh.endpoint_id().fmt_short(),
            mesh.machine(),
            mesh.bound(),
            self.inner
                .keys
                .as_ref()
                .map_or_else(String::new, |k| format!(
                    "; ticket in {}",
                    k.join(TICKET_FILE).display()
                )),
        );
        self.inner.written_health.store(0, Ordering::Relaxed);
        *lock(&self.inner.mesh) = Some(mesh);
    }

    /// Writes the ticket and the receipts for the owner when they changed.
    fn write_for_owner(&self, mesh: &Mesh) {
        let Some(keys) = &self.inner.keys else {
            return;
        };
        let ticket = mesh.ticket_now().to_text();
        let mut written = lock(&self.inner.written_ticket);
        if *written != ticket
            && write_private(&keys.join(TICKET_FILE), format!("{ticket}\n").as_bytes()).is_ok()
        {
            *written = ticket;
        }
        drop(written);
        let health = mesh.relay_health();
        if let Some(head) = health.first()
            && head.seq != self.inner.written_health.load(Ordering::Relaxed)
        {
            let rows: Vec<_> = health
                .iter()
                .map(|r| {
                    json!({
                        "seq": r.seq,
                        "at_ms": r.at_ms,
                        "relay": r.relay,
                        "state": r.state,
                    })
                })
                .collect();
            let bytes = json!({ "receipts": rows }).to_string();
            if write_private(&keys.join(RELAY_HEALTH_FILE), bytes.as_bytes()).is_ok() {
                self.inner.written_health.store(head.seq, Ordering::Relaxed);
            }
        }
        let seq = mesh.receipts_seq();
        if self.inner.written_receipts.load(Ordering::Relaxed) != seq && write_receipts(keys, mesh)
        {
            self.inner.written_receipts.store(seq, Ordering::Relaxed);
        }
    }
}

/// Writes the mesh's receipts, newest first, for the owner; `true` when written.
fn write_receipts(keys: &Path, mesh: &Mesh) -> bool {
    let rows: Vec<Value> = mesh.receipts().iter().map(receipt_json).collect();
    let text = serde_json::to_vec_pretty(
        &json!({ "endpoint": mesh.endpoint_id().fmt_short().to_string(), "receipts": rows }),
    )
    .expect("receipts encode");
    write_private(&keys.join(RECEIPTS_FILE), &text).is_ok()
}

/// One receipt as the owner reads it.
pub fn receipt_json(receipt: &PathReceipt) -> Value {
    let mut row = json!({
        "seq": receipt.seq,
        "at_ms": receipt.at_ms,
        "side": receipt.side.word(),
        "endpoint": receipt.endpoint,
        "machine": receipt.machine.map(|m| serde_json::to_value(m).expect("a machine id encodes")),
        "protocol": receipt.protocol,
        "outcome": receipt.outcome.word(),
        "repeats": receipt.repeats,
    });
    match &receipt.outcome {
        Outcome::Connected(path) | Outcome::PathChanged(path) => row["path"] = json!(path.word()),
        Outcome::Refused(word) | Outcome::Closed(word) => row["word"] = json!(word),
    }
    row
}

/// Writes a file the owner alone reads (mode 0600), whole or not at all, using an exclusive per-call temporary
/// file (`O_CREAT | O_EXCL`, mode 0600) so there is no create-then-chmod window, symlink risk, or writer collision.
fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    static NEXT_TMP: AtomicU64 = AtomicU64::new(1);
    let parent = file.parent().unwrap_or_else(|| Path::new("."));
    let stem = file.file_name().and_then(|n| n.to_str()).unwrap_or("iroh");
    let seq = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{stem}.{}.{seq}.tmp", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        out.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        out.write_all(bytes)?;
        out.sync_all()?;
        Ok(())
    })();
    if let Err(err) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, file) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// A frame of large bytes travels on a bulk stream of its own; every other frame in order on the interactive one.
fn lane_of(frame: &[u8]) -> Lane {
    match frame.first() {
        Some(&crate::frame::PIECE) => Lane::Bulk,
        _ => Lane::Interactive,
    }
}

fn not_started(to: MachineId) -> Refusal {
    Refusal::new(
        core_replica::words::PEER_UNREACHABLE,
        format!(
            "the iroh path to the machine {to} has not started (no transport key is lent yet, or it is off)"
        ),
    )
}

impl Port for IrohPath {
    fn send(
        &mut self,
        _from: MachineId,
        to: MachineId,
        units: Vec<Vec<u8>>,
    ) -> Result<(), Refusal> {
        let frames = units
            .into_iter()
            .map(|frame| (lane_of(&frame), frame))
            .collect();
        self.with_mesh(|mesh| mesh.send(to, frames))
            .ok_or_else(|| not_started(to))?
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.with_mesh(Mesh::take).unwrap_or_default()
    }
    fn take_up_to(&mut self, _at: MachineId, max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        self.with_mesh(|mesh| mesh.take_up_to(max_bytes))
            .unwrap_or_default()
    }
    fn send_bulk_keyed(
        &mut self,
        _from: MachineId,
        to: MachineId,
        key: [u8; 32],
        frame: Vec<u8>,
    ) -> Result<bool, Refusal> {
        self.with_mesh(|mesh| mesh.send_bulk_keyed(to, key, frame))
            .ok_or_else(|| not_started(to))?
            .map(|outcome| match outcome {
                BulkSendOutcome::Sent => true,
                BulkSendOutcome::AlreadyInFlight => false,
            })
    }
    fn is_bulk_in_flight(&self, to: MachineId, key: [u8; 32]) -> bool {
        self.with_mesh(|mesh| mesh.is_bulk_in_flight(to, key))
            .unwrap_or(false)
    }
    fn bulk_outbound_fits(&self, to: MachineId, frame_bytes: usize) -> bool {
        self.with_mesh(|mesh| mesh.bulk_outbound_room(to))
            .flatten()
            .is_none_or(|room| {
                room.available_frames > 0
                    && (room.available_bytes >= frame_bytes
                        || (room.available_bytes == room.max_bytes && frame_bytes > room.max_bytes))
            })
    }
    fn peer_bulk_bytes_in(&self, from: MachineId) -> u64 {
        self.with_mesh(|mesh| mesh.peer_bulk_bytes_in(from))
            .unwrap_or(0)
    }
}

impl FollowsRoster for IrohPath {
    fn follow(&self, gate: &Gate) -> Vec<MachineId> {
        self.start_if_ready(gate);
        let guard = lock(&self.inner.mesh);
        let Some(mesh) = guard.as_ref() else {
            return Vec::new();
        };
        let replica: BTreeSet<Vec<u8>> = BTreeSet::from([alpn::REPLICA.to_vec()]);
        let lost = mesh.follow(
            &mut |machine, key| match gate.verify_peer_membership(machine, key) {
                Ok(()) => Judgement::Admitted(replica.clone()),
                Err(refusal) => Judgement::Refused(refusal.word.as_str().to_string()),
            },
        );
        for machine in lost {
            eprintln!(
                "host.iroh: the machine {machine} no longer stands in the vault: its connection is cut"
            );
        }
        self.write_for_owner(mesh);
        mesh.take_new_links()
    }
}

/// How long a door that refused a hand-over stands behind the machine's ticket.
const DOOR_FAILED_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// The path of `run` and `machine join`. A batch goes on ONE of the two, chosen before it is sent: iroh while its
/// connection to the machine is live; else the door to door path while its WebSocket peer link is live, or while a
/// door is recorded for the machine that has not refused in the last minute; else iroh when the mesh holds the
/// machine's ticket; else the door to door path. The mesh dials every ticketed machine of itself, whatever carries
/// the batches meanwhile, and takes over once it is connected. A Unix door recorded for a machine of another
/// computer refuses at once and then stands behind the ticket. What arrived on either is taken.
pub struct DoorAndIrohPath {
    door: DoorPath,
    iroh: IrohPath,
    door_failed: std::collections::BTreeMap<MachineId, std::time::Instant>,
}

impl DoorAndIrohPath {
    pub fn new(door: DoorPath, iroh: IrohPath) -> DoorAndIrohPath {
        DoorAndIrohPath {
            door,
            iroh,
            door_failed: std::collections::BTreeMap::new(),
        }
    }

    fn send_on_route<T>(
        &mut self,
        to: MachineId,
        send: impl FnOnce(&mut dyn Port) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        if self.iroh.is_connected(to) {
            return send(&mut self.iroh);
        }
        let door_recently_failed = self
            .door_failed
            .get(&to)
            .is_some_and(|at| at.elapsed() < DOOR_FAILED_FOR);
        let door_first = self.door.linked(to) || (self.door.has_door(to) && !door_recently_failed);
        if self.iroh.routes_to(to) && !door_first {
            return send(&mut self.iroh);
        }
        let sent = send(&mut self.door);
        if sent.is_err() && self.iroh.routes_to(to) {
            let now = std::time::Instant::now();
            self.door_failed
                .retain(|_, at| now.saturating_duration_since(*at) < DOOR_FAILED_FOR);
            self.door_failed.insert(to, now);
        } else if sent.is_ok() {
            self.door_failed.remove(&to);
        }
        sent
    }
}

impl Port for DoorAndIrohPath {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.send_on_route(to, |path| path.send(from, to, units))
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        let mut arrived = self.door.take(at);
        arrived.extend(self.iroh.take(at));
        arrived
    }
    fn take_up_to(&mut self, at: MachineId, max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        let mut arrived = self.door.take_up_to(at, max_bytes);
        let used: usize = arrived.iter().map(|(_, f)| f.len()).sum();
        // Leave a turn for at least one mesh frame even when the door used the whole budget.
        let rem = max_bytes.saturating_sub(used).max(1);
        arrived.extend(self.iroh.take_up_to(at, rem));
        arrived
    }
    fn send_bulk_keyed(
        &mut self,
        from: MachineId,
        to: MachineId,
        key: [u8; 32],
        frame: Vec<u8>,
    ) -> Result<bool, Refusal> {
        self.send_on_route(to, |path| path.send_bulk_keyed(from, to, key, frame))
    }
    fn is_bulk_in_flight(&self, to: MachineId, key: [u8; 32]) -> bool {
        self.iroh.is_connected(to) && self.iroh.is_bulk_in_flight(to, key)
    }
    fn bulk_outbound_fits(&self, to: MachineId, frame_bytes: usize) -> bool {
        !self.iroh.is_connected(to) || self.iroh.bulk_outbound_fits(to, frame_bytes)
    }
    fn peer_bulk_bytes_in(&self, from: MachineId) -> u64 {
        self.iroh.peer_bulk_bytes_in(from)
    }
}

/// The iroh path's wiring into `run` and `machine join`.
#[derive(Default)]
pub struct MeshWiring {
    pub options: IrohOptions,
    path: Option<IrohPath>,
}

impl MeshWiring {
    pub fn new() -> MeshWiring {
        MeshWiring::default()
    }
    /// Reads one flag of the iroh path; `None` when the flag is not one.
    pub fn read_flag(&mut self, flag: &str, value: &str) -> Option<Result<(), String>> {
        self.options.read_flag(flag, value)
    }
    /// The machines named by `--iroh-peer`, which the host meets.
    pub fn peer_machines(&self) -> Vec<MachineId> {
        self.options.peer_machines()
    }
    /// The host's path: the door-to-door path beside the iroh path (unless `--iroh off`).
    pub fn path_beside(&mut self, door: &DoorPath, keys: &Path) -> super::SharedPath {
        if self.options.off {
            return super::SharedPath::new(door.clone());
        }
        let iroh = IrohPath::new(self.options.clone(), Some(keys.to_path_buf()));
        self.path = Some(iroh.clone());
        super::SharedPath::new(DoorAndIrohPath::new(door.clone(), iroh))
    }
    /// Hands the host the iroh path to follow the roster with, and the door's loop as its waker.
    pub fn attach(&self, host: &mut crate::Host, given: Given) {
        if let Some(iroh) = &self.path {
            let wake: Wake = Arc::new(move || given.wake_door_loop());
            let listener = host_iroh_transport::join::Listener::new(wake.clone());
            *lock(&iroh.inner.join) = Some(listener.clone());
            host.iroh_join = Some(crate::door::ws_machine::JoinDesk::new(
                iroh.clone(),
                listener,
            ));
            iroh.wake_with(wake);
            host.follow_roster(Box::new(iroh.clone()));
        }
    }
    /// The iroh path, once [`MeshWiring::path_beside`] made it.
    pub fn path(&self) -> Option<&IrohPath> {
        self.path.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iroh_wireup_before_start_uses_the_door_for_pieces_and_arrivals() {
        let me = MachineId::of(&[b"here"]);
        let peer = MachineId::of(&[b"there"]);
        let mut iroh = IrohPath::new(IrohOptions::default(), None);
        let frame = crate::frame::piece(b"ask", b"piece");
        let key = crate::bulk_piece_key(b"ask");
        let refused = iroh
            .send_bulk_keyed(me, peer, key, frame.clone())
            .unwrap_err();
        assert_eq!(refused.word, core_replica::words::PEER_UNREACHABLE);
        assert!(iroh.bulk_outbound_fits(peer, frame.len()));

        let mut door = DoorPath::new();
        door.given().put(peer, vec![frame.clone()]);
        let expected = door.send(me, peer, vec![frame.clone()]).unwrap_err();
        let mut path = DoorAndIrohPath::new(door, iroh);
        assert!(!path.is_bulk_in_flight(peer, key));
        assert!(path.bulk_outbound_fits(peer, frame.len()));
        assert_eq!(path.peer_bulk_bytes_in(peer), 0);
        assert_eq!(path.take_up_to(me, 1), [(peer, frame.clone())]);
        let err = path.send_bulk_keyed(me, peer, key, frame).unwrap_err();
        assert_eq!(err.why, expected.why);
    }

    #[test]
    fn the_flags_of_the_iroh_path_read_into_its_options_and_a_wrong_one_is_refused() {
        let mut options = IrohOptions::default();
        assert!(
            options
                .read_flag("--iroh-listen", "127.0.0.1:0")
                .unwrap()
                .is_ok()
        );
        assert!(
            options
                .read_flag("--iroh-listen", "127.0.0.2:0")
                .unwrap()
                .is_err(),
            "one address of each family"
        );
        assert!(
            options
                .read_flag("--iroh-listen", "[::1]:0")
                .unwrap()
                .is_ok()
        );
        assert_eq!(options.config.listen.len(), 2);
        assert!(
            options
                .read_flag("--iroh-relay", "https://relay.example.org")
                .unwrap()
                .is_ok()
        );
        assert!(
            options
                .read_flag("--iroh-relay", "https://relay2.example.org")
                .unwrap()
                .is_ok()
        );
        assert_eq!(
            options.config.relay,
            RelayChoice::Private(vec![
                "https://relay.example.org".into(),
                "https://relay2.example.org".into()
            ])
        );
        assert!(options.read_flag("--iroh", "relay-only").unwrap().is_ok());
        assert!(!options.direct_paths);
        assert!(options.read_flag("--iroh", "sideways").unwrap().is_err());
        assert!(
            options
                .read_flag("--iroh-relay", "relay.example.org")
                .unwrap()
                .is_err(),
            "a relay is named by its URL"
        );
        assert!(
            options
                .read_flag("--iroh-peer", "oneiron-peer1:nonsense")
                .unwrap()
                .is_err()
        );
        assert!(
            options.read_flag("--peer", "x=y").is_none(),
            "the door's flags are not the iroh path's"
        );
        assert!(options.read_flag("--iroh", "off").unwrap().is_ok());
        assert!(options.off);
    }

    #[test]
    fn a_piece_of_large_bytes_takes_the_bulk_lane_and_every_other_frame_the_interactive_one() {
        assert_eq!(
            lane_of(&crate::frame::piece(b"ask", &[0u8; 64])),
            Lane::Bulk
        );
        assert_eq!(
            lane_of(&crate::frame::of(crate::frame::UNIT, b"unit")),
            Lane::Interactive
        );
        assert_eq!(
            lane_of(&crate::frame::commit(crate::frame::AT, 7)),
            Lane::Interactive
        );
        assert_eq!(lane_of(&[]), Lane::Interactive);
    }

    #[test]
    fn write_private_uses_atomic_0600_temp_files_and_refuses_oversized_ticket_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("oneiron-iroh-private-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join(TICKET_FILE);
        write_private(&target, b"first\n").unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"first\n");

        write_private(&target, b"second\n").unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"second\n");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "no temporary files left behind: {entries:?}"
        );

        let huge = dir.join("huge-ticket");
        std::fs::write(&huge, vec![b'a'; LONGEST_TICKET + 1024]).unwrap();
        let mut options = IrohOptions::default();
        assert!(
            options
                .read_flag("--iroh-peer", &format!("@{}", huge.display()))
                .unwrap()
                .is_err()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relay_flags_reject_mode_mixing_http_and_invalid_roots() {
        let mut opts = IrohOptions::default();
        assert!(
            opts.read_flag("--iroh-relay", "http://relay.example.org")
                .unwrap()
                .is_err()
        );
        assert!(
            opts.read_flag("--iroh-relay", "https://relay.example.org")
                .unwrap()
                .is_ok()
        );
        assert!(
            opts.read_flag("--iroh-relay", "https://relay.example.org:443/")
                .unwrap()
                .is_err(),
            "duplicate normalized origin must be refused"
        );
        assert!(
            opts.read_flag("--iroh-relay", "public-for-development")
                .unwrap()
                .is_err(),
            "cannot mix private and public relay modes"
        );
        assert_eq!(
            opts.config.relay,
            RelayChoice::Private(vec!["https://relay.example.org".into()])
        );

        let mut pub_opts = IrohOptions::default();
        assert!(
            pub_opts
                .read_flag("--iroh-relay", "public-for-development")
                .unwrap()
                .is_ok()
        );
        assert!(
            pub_opts
                .read_flag("--iroh-relay", "https://relay.example.org")
                .unwrap()
                .is_err(),
            "cannot add private relay after public mode"
        );

        let machine = proofs_host::Machine::new();
        let dir = machine.folder();

        let bad_der = dir.join("bad.der");
        std::fs::write(&bad_der, [0x30u8, 0x03, 0x01, 0x02, 0x03]).unwrap();
        assert!(read_roots(&bad_der).is_err());

        let bad_pem = dir.join("bad.pem");
        std::fs::write(
            &bad_pem,
            b"-----BEGIN CERTIFICATE-----\nnot-valid-base64!!!\n-----END CERTIFICATE-----\n",
        )
        .unwrap();
        assert!(read_roots(&bad_pem).is_err());
    }
}
