//! The path between two machines, door to door: a message for another machine is handed to that machine's door
//! (`give`), and what other machines handed to this machine's door waits there until the host takes it. The door of
//! another machine is a Unix socket on this machine: the peer's own door, or the Owner's forward of it (OpenSSH
//! carries a Unix socket from one machine to another). The path moves bytes only: every unit is judged by the Gate.
//!
//! A socket is no proof of who serves it: a forward, a door moved or a stale `--peer` can put another vault's machine
//! behind the path a machine id names (finding F06 of the batch read of M1). So every hand-over is one connection
//! that first asks the door to `prove` it is the machine the Gate chose: the door's machine signs a fresh nonce of
//! the sender with the key its id is made from (`core_replica::path::peer_proved`), and only then is `give` written
//! on that same connection. A door that does not prove it is that machine is handed nothing.

use core_base::register::Refusal;
use core_machine::MachineId;
use core_replica::path::Port;
use core_secret::{PublicKey, PurposeSigner, Signature};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub(crate) mod link;
mod units;

pub use link::{NetworkPeer, PeerTarget};
#[doc(hidden)]
pub use link::pump_lab;

/// The longest a hand-over waits for the other door's answer.
const GIVE_WAIT: Duration = Duration::from_secs(10);

/// What other machines handed to this machine's door, in the order it came, until the host takes it; and the key
/// the door proves this machine with to a machine that hands it units ([`Given::lend`]).
#[derive(Clone, Default)]
pub struct Given {
    held: Arc<Mutex<Vec<(MachineId, Vec<u8>)>>>,
    signer: Arc<Mutex<Option<PurposeSigner>>>,
    pub(crate) links: Arc<link::PeerLinks>,
}

impl Given {
    fn held(&self) -> MutexGuard<'_, Vec<(MachineId, Vec<u8>)>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn signer(&self) -> MutexGuard<'_, Option<PurposeSigner>> {
        self.signer.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The door proves this machine with `signer` from now on (the Gate's `peer_signer`: this machine's own key,
    /// under the peer proof alone); `None`: it proves no machine, and no unit is handed to it.
    pub fn lend(&self, signer: Option<PurposeSigner>) {
        *self.signer() = signer;
    }
    /// The machine the door proves, when it is lent a key.
    pub fn proves(&self) -> Option<MachineId> {
        self.signer().as_ref().map(|signer| MachineId::of_key(&signer.public()))
    }
    /// Lends this machine's outside-door signing key (`core_machine::PURPOSE_WS_DOOR_PROOF`) used
    /// by outbound network peer links to prove this machine over a sealed TLS 1.3 channel binding.
    pub(crate) fn lend_ws_door(&self, signer: Option<PurposeSigner>) {
        self.links.set_ws_door_signer(signer);
    }
    /// The public key of the signer proved on outbound network peer links, when lent one.
    pub(crate) fn proves_ws_door_key(&self) -> Option<PublicKey> {
        self.links.ws_door_key()
    }
    /// Updates the live redial pace (`machine.peer_redial_ms`) for outbound network peer links.
    pub(crate) fn set_peer_redial_ms(&self, ms: u64) {
        self.links.set_redial_ms(ms);
    }
    /// Starts background network peer dialers and connects peer links to the door loop's hook.
    pub(crate) fn start_peer_links(&self, hook: link::PeerDoorHook) {
        self.links.start(self.clone(), hook);
    }
    /// Stops all network peer dialers and closes active peer links cleanly.
    pub(crate) fn stop_peer_links(&self) {
        self.links.stop();
    }
    /// Serves one mutually authenticated inbound peer link accepted on the outside WebSocket door.
    pub(crate) fn serve_accepted_peer(
        &self,
        peer: MachineId,
        key: PublicKey,
        peer_link: link::PeerLink<std::net::TcpStream>,
    ) {
        link::run_peer_link(peer_link, peer, key, link::LinkDir::Inbound, self);
    }
    /// Wakes the door's loop for a turn, when it is serving (a path beside the door has something for it).
    pub(crate) fn wake_door_loop(&self) {
        self.links.wake_door_loop();
    }
    /// Drops any queued inbound frames from `from` (used when disconnecting a removed peer).
    pub(crate) fn drop_from(&self, from: MachineId) {
        self.held().retain(|(sender, _)| *sender != from);
    }
    /// Test synchronization hook: holds the next peer-link install right after proof/upgrade and
    /// right before atomic installation on the door loop.
    #[doc(hidden)]
    pub fn on_next_peer_install(&self, hook: Box<dyn FnOnce(MachineId) + Send + 'static>) {
        self.links.set_install_hook(hook);
    }
    /// True while a live network peer link is currently installed for `peer`.
    #[doc(hidden)]
    pub fn is_peer_connected(&self, peer: MachineId) -> bool {
        self.links.is_connected(peer)
    }
    /// Registers a test observer notified whenever [`Given::put`] receives inbound frames.
    #[doc(hidden)]
    pub fn set_put_observer(&self, observer: Arc<dyn Fn(MachineId, usize) + Send + Sync>) {
        self.links.set_put_observer(observer);
    }
    /// The public key of the signer this door proves with, when it is lent one.
    pub fn proves_key(&self) -> Option<PublicKey> {
        self.signer().as_ref().map(PurposeSigner::public)
    }
    /// The answer of the door to one `prove`: its params are `from` (a machine as JSON) and `nonce` (in hex, drawn by
    /// `from` for this hand-over). The machine this door proves signs them: `machine`, `key` and `signature`.
    pub fn prove(&self, params: Option<&Value>) -> Result<Value, String> {
        let params = params.ok_or("prove names no machine and no nonce")?;
        let from = params.get("from").cloned().unwrap_or(Value::Null);
        let from: MachineId = serde_json::from_value(from.clone()).map_err(|e| format!("prove's from is no machine: {}", crate::forms::unquoted(&e.to_string(), &from)))?;
        let nonce = params.get("nonce").and_then(Value::as_str).and_then(core_base::hex::decode_vec_any_case).ok_or("prove's nonce is not hex")?;
        let signer = self.signer();
        let signer = signer.as_ref().ok_or("this door proves no machine: the host keeps no key its machine's id is made from")?;
        let (key, me) = (signer.public(), MachineId::of_key(&signer.public()));
        let signature = signer.sign(&core_replica::path::peer_proof_message(from, me, &nonce));
        Ok(json!({ "machine": serde_json::to_value(me).map_err(|e| e.to_string())?, "key": serde_json::to_value(key).map_err(|e| e.to_string())?, "signature": serde_json::to_value(signature).map_err(|e| e.to_string())? }))
    }
    /// Keeps the messages `from` handed in.
    pub fn put(&self, from: MachineId, messages: Vec<Vec<u8>>) {
        let count = messages.len();
        self.held().extend(messages.into_iter().map(|message| (from, message)));
        self.links.notify_put(from, count);
    }
    /// Everything handed in so far.
    pub fn take(&self) -> Vec<(MachineId, Vec<u8>)> {
        std::mem::take(&mut *self.held())
    }
    /// The answer of the door to one `give`: its params are `from` (a machine as JSON) and `units` (each in hex).
    pub fn give(&self, params: Option<&Value>) -> Result<Value, String> {
        let params = params.ok_or("give names no machine and no units")?;
        let from = params.get("from").cloned().unwrap_or(Value::Null);
        let from: MachineId = serde_json::from_value(from.clone()).map_err(|e| format!("give's from is no machine: {}", crate::forms::unquoted(&e.to_string(), &from)))?;
        let units = params.get("units").and_then(Value::as_array).ok_or("give holds no list of units")?;
        self.accept(from, units.iter().map(Value::as_str))
    }
    /// Draws a fresh one-shot 32-byte nonce for a requesting peer machine's `peer_read` on this connection.
    pub fn draw_fetch_challenge(&self, params: Option<&Value>) -> Result<(MachineId, [u8; 32], Value), String> {
        if self.proves().is_none() {
            return Err("this door proves no machine: cannot challenge peer_read".into());
        }
        let params = params.ok_or("fetch_challenge names no requesting machine")?;
        let from = params.get("from").cloned().unwrap_or(Value::Null);
        let from: MachineId = serde_json::from_value(from.clone()).map_err(|e| {
            format!("fetch_challenge's from is no machine: {}", crate::forms::unquoted(&e.to_string(), &from))
        })?;
        let mut nonce = [0u8; 32];
        getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
        Ok((from, nonce, json!({ "nonce": core_base::hex::encode(&nonce) })))
    }
    /// Verifies a peer machine's signature over the one-shot `fetch_challenge` nonce and the
    /// encoded `PeerReadRequest` hash. Returns the proved requesting machine id and raw request bytes.
    pub fn verify_peer_read(
        &self,
        expected: Option<(MachineId, [u8; 32])>,
        params: Option<&Value>,
    ) -> Result<(MachineId, Vec<u8>), String> {
        let Some((expected_from, nonce)) = expected else {
            return Err("peer_read requires fetch_challenge on the same connection first".into());
        };
        let Some(me) = self.proves() else {
            return Err("this door proves no machine".into());
        };
        let params = params.ok_or("peer_read names no parameters")?;
        let from_val = params.get("from").cloned().unwrap_or(Value::Null);
        let from: MachineId = serde_json::from_value(from_val.clone()).map_err(|e| {
            format!("peer_read's from is no machine: {}", crate::forms::unquoted(&e.to_string(), &from_val))
        })?;
        if from != expected_from {
            return Err("peer_read's from does not match fetch_challenge's from".into());
        }
        let key: PublicKey = params
            .get("key")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .ok_or("peer_read holds no valid public key")?;
        let signature: Signature = params
            .get("signature")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .ok_or("peer_read holds no valid signature")?;
        let req_bytes = params
            .get("request")
            .and_then(Value::as_str)
            .and_then(core_base::hex::decode_vec_any_case)
            .ok_or("peer_read's request is not hex")?;
        let req_hash = core_base::fingerprint::file_hash(&req_bytes);
        if !core_replica::path::peer_fetch_proved(from, me, &nonce, &req_hash, &key, &signature) {
            return Err("peer_read's machine proof does not verify".into());
        }
        Ok((from, req_bytes))
    }
    /// Signs a `peer_read` request from this machine to `to` over `nonce` and `request_hash`.
    fn sign_peer_fetch(
        &self,
        to: MachineId,
        nonce: &[u8],
        request_hash: &[u8; 32],
    ) -> Result<(MachineId, PublicKey, Signature), String> {
        let signer = self.signer();
        let signer = signer
            .as_ref()
            .ok_or("this host keeps no machine key to authenticate peer_read")?;
        let key = signer.public();
        let me = MachineId::of_key(&key);
        let msg = core_replica::path::peer_fetch_proof_message(me, to, nonce, request_hash);
        let signature = signer.sign(&msg);
        Ok((me, key, signature))
    }
}

/// The path door to door: the door of each machine this machine hands messages to, and what was handed to its own.
#[derive(Clone, Default)]
pub struct DoorPath {
    doors: Arc<Mutex<BTreeMap<MachineId, PathBuf>>>,
    given: Given,
}

impl DoorPath {
    pub fn new() -> DoorPath {
        DoorPath::default()
    }
    /// The door `machine` is reached at, from now on: either a Unix socket path or a network
    /// outside-door address (`host:port`, `ws://...`, `wss://...`).
    pub fn peer(&self, machine: MachineId, door: impl Into<PathBuf>) {
        let path = door.into();
        if let Some(raw) = path.to_str()
            && let Ok(PeerTarget::Network(net)) = PeerTarget::parse(raw)
        {
            self.doors
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&machine);
            self.given.links.set_target(machine, net);
            return;
        }
        self.given.links.remove_target(machine);
        self.doors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(machine, path);
    }
    /// Parses `raw` as either a Unix socket path or a network outside-door address and records it
    /// for `machine`, refusing malformed network URLs or unsupported schemes.
    pub fn peer_addr(&self, machine: MachineId, raw: &str) -> Result<(), String> {
        match PeerTarget::parse(raw)? {
            PeerTarget::Unix(path) => {
                self.given.links.remove_target(machine);
                self.doors
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(machine, path);
            }
            PeerTarget::Network(net) => {
                self.doors
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&machine);
                self.given.links.set_target(machine, net);
            }
        }
        Ok(())
    }
    /// What other machines hand to this machine's door: the host's door keeps it here ([`crate::Host::hear_at_door`]).
    pub fn given(&self) -> Given {
        self.given.clone()
    }
    /// Whether a network peer link to `machine` is live now.
    pub(crate) fn linked(&self, machine: MachineId) -> bool {
        self.given.links.is_connected(machine)
    }
    /// Whether a door (a Unix socket, or a network target) is recorded for `machine`, reached or not.
    pub(crate) fn has_door(&self, machine: MachineId) -> bool {
        self.door_of(machine).is_some() || self.given.links.has_target(machine)
    }
    fn door_of(&self, machine: MachineId) -> Option<PathBuf> {
        self.doors.lock().unwrap_or_else(PoisonError::into_inner).get(&machine).cloned()
    }
}

/// The path's refusal, with Replica's word: the other machine is not reached now.
fn unreachable(to: MachineId, why: impl std::fmt::Display) -> Refusal {
    Refusal::new(core_replica::words::PEER_UNREACHABLE, format!("the door of the machine {to} is not reached: {why}"))
}

/// Hands `messages` from `from` to the machine `to` at the door at `door`, on one connection: the door first proves
/// it is `to` (its key is the one `to` is made from, and it signed the nonce drawn here for this hand-over), and only
/// then are the messages written. Its answer; a door that does not prove it is `to` is handed nothing.
pub fn give(door: &Path, from: MachineId, to: MachineId, messages: &[Vec<u8>]) -> Result<Value, String> {
    let mut stream = UnixStream::connect(door).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(GIVE_WAIT)).and_then(|()| stream.set_write_timeout(Some(GIVE_WAIT))).map_err(|e| e.to_string())?;
    let mut answers = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let from_json = serde_json::to_value(from).map_err(|e| e.to_string())?;
    let (nonce, key, signature) = door_proof(&mut stream, &mut answers, &from_json)?;
    match (key, signature) {
        (Some(key), Some(signature)) if core_replica::path::peer_proved(from, to, &nonce, &key, &signature) => {}
        other => return Err(proof_error(to, other)),
    }
    units::write(&mut stream, from, messages).map_err(|e| e.to_string())?;
    answer(&mut answers)
}

/// One request and its answer on a connection that stays open: the `result`, or the `error` as text.
fn exchange(stream: &mut UnixStream, answers: &mut BufReader<UnixStream>, method: &str, params: &Value) -> Result<Value, String> {
    writeln!(stream, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).and_then(|()| stream.flush()).map_err(|e| e.to_string())?;
    answer(answers)
}

fn answer(answers: &mut BufReader<UnixStream>) -> Result<Value, String> {
    let mut line = String::new();
    answers.read_line(&mut line).map_err(|e| e.to_string())?;
    if line.is_empty() {
        return Err("the door closed without an answer".into());
    }
    let answer: Value = serde_json::from_str(&line).map_err(|e| format!("the door's answer is no JSON: {e}"))?;
    match answer.get("result") {
        Some(result) => Ok(result.clone()),
        None => Err(answer.get("error").map_or_else(|| answer.to_string(), Value::to_string)),
    }
}

impl Port for DoorPath {
    fn send(&mut self, from: MachineId, to: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        let units = match self.given.links.try_send_units(to, units) {
            Ok(sent) => return sent.map_err(|why| unreachable(to, why)),
            Err(units) => units,
        };
        if self.given.links.has_target(to) {
            return Err(unreachable(to, "the network peer link is not connected now"));
        }
        let Some(door) = self.door_of(to) else {
            return Err(unreachable(to, "no door is known for it (run --peer <machine>=<door>)"));
        };
        give(&door, from, to, &units).map(|_| ()).map_err(|why| unreachable(to, why))
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.given.take()
    }
}

fn door_proof(
    stream: &mut UnixStream,
    answers: &mut BufReader<UnixStream>,
    from_json: &Value,
) -> Result<([u8; 32], Option<PublicKey>, Option<Signature>), String> {
    let mut nonce = [0u8; 32];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let proof = exchange(
        stream,
        answers,
        "prove",
        &json!({ "from": from_json, "nonce": core_base::hex::encode(&nonce) }),
    )?;
    let key: Option<PublicKey> = proof
        .get("key")
        .and_then(|k| serde_json::from_value(k.clone()).ok());
    let signature: Option<Signature> = proof
        .get("signature")
        .and_then(|s| serde_json::from_value(s.clone()).ok());
    Ok((nonce, key, signature))
}

fn proof_error(to: MachineId, proof: (Option<PublicKey>, Option<Signature>)) -> String {
    match proof {
        (Some(key), Some(_)) if MachineId::of_key(&key) != to => format!(
            "the door does not prove it is that machine: the machine {} answers there",
            MachineId::of_key(&key)
        ),
        _ => "the door does not prove it is that machine: its proof does not verify".into(),
    }
}

/// Executes one mutually-authenticated `peer_read` RPC over a single connection to `door`:
/// 1. Verifies the serving door proves it is `to` (`prove`);
/// 2. Obtains a fresh one-shot nonce from `to` (`fetch_challenge`);
/// 3. Signs `(from, to, nonce, hash(request))` with this machine's own key and calls `peer_read`.
fn fetch_read_over_door(
    door: &Path,
    given: &Given,
    from: MachineId,
    to: MachineId,
    request: &core_gate::host::PeerReadRequest,
) -> Result<core_gate::host::PeerReadResponse, String> {
    let mut stream = UnixStream::connect(door).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(GIVE_WAIT))
        .and_then(|()| stream.set_write_timeout(Some(GIVE_WAIT)))
        .map_err(|e| e.to_string())?;
    let mut answers = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let from_json = serde_json::to_value(from).map_err(|e| e.to_string())?;

    // 1. Verify the peer door proves it is `to`.
    let (nonce, key, signature) = door_proof(&mut stream, &mut answers, &from_json)?;
    match (key, signature) {
        (Some(key), Some(signature))
            if core_replica::path::peer_proved(from, to, &nonce, &key, &signature) => {}
        other => return Err(proof_error(to, other)),
    }

    // 2. Request a one-shot challenge nonce from `to`.
    let chal = exchange(
        &mut stream,
        &mut answers,
        "fetch_challenge",
        &json!({ "from": from_json }),
    )?;
    let nonce_h = chal
        .get("nonce")
        .and_then(Value::as_str)
        .and_then(core_base::hex::decode_vec_any_case)
        .ok_or("fetch_challenge returned no valid hex nonce")?;

    // 3. Sign the request hash with this machine's own key and invoke `peer_read`.
    let req_bytes = postcard::to_allocvec(request).map_err(|e| e.to_string())?;
    let req_hash = core_base::fingerprint::file_hash(&req_bytes);
    let (signed_from, my_key, my_sig) = given.sign_peer_fetch(to, &nonce_h, &req_hash)?;
    if signed_from != from {
        return Err("the machine key lent to DoorPath does not match request.from_machine".into());
    }
    let reply = exchange(
        &mut stream,
        &mut answers,
        "peer_read",
        &json!({
            "from": from_json,
            "key": serde_json::to_value(my_key).map_err(|e| e.to_string())?,
            "signature": serde_json::to_value(my_sig).map_err(|e| e.to_string())?,
            "request": core_base::hex::encode(&req_bytes),
        }),
    )?;
    let resp_bytes = reply
        .get("response")
        .and_then(Value::as_str)
        .and_then(core_base::hex::decode_vec_any_case)
        .ok_or("peer_read returned no valid hex response")?;
    postcard::from_bytes(&resp_bytes).map_err(|e| format!("peer_read response does not decode: {e}"))
}

impl core_gate::host::PeerFetchPort for DoorPath {
    fn fetch_read(
        &self,
        to: MachineId,
        request: &core_gate::host::PeerReadRequest,
    ) -> Result<core_gate::host::PeerReadResponse, Refusal> {
        if let Some(resp) = self.given.links.try_fetch_read(to, request, GIVE_WAIT) {
            return resp.map_err(|why| unreachable(to, why));
        }
        if self.given.links.has_target(to) {
            return Err(unreachable(to, "the network peer link is not connected now"));
        }
        let Some(door) = self.door_of(to) else {
            return Err(unreachable(to, "no door is known for it (run --peer <machine>=<door>)"));
        };
        fetch_read_over_door(&door, &self.given, request.from_machine, to, request)
            .map_err(|why| unreachable(to, why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_secret::Keystore;
    use std::os::unix::net::UnixListener;

    // Units must not leave for a door that does not prove it is their machine.
    #[test]
    fn units_are_handed_only_to_a_door_that_proves_it_is_their_machine() {
        fn machine(label: &[u8]) -> MachineId {
            MachineId(Id::of(Purpose::new("test.door"), &[label]))
        }
        let (from, to) = (machine(b"sender"), machine(b"intended"));
        let mut keys = Keystore::in_memory();
        let impostor = keys.generate();
        let signer = keys
            .signer_for(&impostor, core_replica::path::PURPOSE_PEER_PROOF)
            .expect("the impostor's key signs");
        assert_ne!(MachineId::of_key(&signer.public()), to, "the impostor is another machine");
        let (key, signature) = (
            serde_json::to_value(signer.public()).expect("a key in JSON"),
            serde_json::to_value(signer.sign(b"an impostor's answer")).expect("a signature in JSON"),
        );

        let dir = tempfile::tempdir().expect("a folder");
        let door = dir.path().join("door.sock");
        let listener = UnixListener::bind(&door).expect("a door socket");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let served = {
            let seen = Arc::clone(&seen);
            std::thread::spawn(move || {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut answers = BufReader::new(stream.try_clone().expect("the door's other half"));
                let mut line = String::new();
                if answers.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                seen.lock().unwrap().push(line);
                let prove = json!({"jsonrpc": "2.0", "id": 1, "result": {"key": key, "signature": signature}});
                writeln!(stream, "{prove}").expect("the impostor answers");
                stream.flush().expect("the impostor answers");
                let mut line = String::new();
                if answers.read_line(&mut line).unwrap_or(0) > 0 {
                    seen.lock().unwrap().push(line);
                    writeln!(stream, "{}", r#"{"jsonrpc":"2.0","id":1,"result":{"taken":1}}"#)
                        .expect("the impostor takes the units");
                    stream.flush().expect("the impostor takes the units");
                }
            })
        };

        let handed = give(&door, from, to, &[b"a vault unit".to_vec()]);
        served.join().expect("the door thread ends");
        let seen = seen.lock().unwrap();
        assert!(handed.is_err(), "an unproved door was handed the units: {handed:?}");
        assert_eq!(seen.len(), 1, "the door saw more than the proof: {seen:?}");
        assert!(seen[0].contains(r#""prove""#), "the door saw no proof ask: {seen:?}");
    }
}
