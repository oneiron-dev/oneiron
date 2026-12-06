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

/// The longest a hand-over waits for the other door's answer.
const GIVE_WAIT: Duration = Duration::from_secs(10);

/// What other machines handed to this machine's door, in the order it came, until the host takes it; and the key
/// the door proves this machine with to a machine that hands it units ([`Given::lend`]).
#[derive(Clone, Default)]
pub struct Given {
    held: Arc<Mutex<Vec<(MachineId, Vec<u8>)>>>,
    signer: Arc<Mutex<Option<PurposeSigner>>>,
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
        self.held().extend(messages.into_iter().map(|message| (from, message)));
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
        let units = units
            .iter()
            .map(|unit| unit.as_str().and_then(core_base::hex::decode_vec_any_case).ok_or("a unit of give is not hex"))
            .collect::<Result<Vec<_>, _>>()?;
        let count = units.len();
        self.put(from, units);
        Ok(json!({ "taken": count }))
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
    /// The door `machine` is reached at, from now on.
    pub fn peer(&self, machine: MachineId, door: impl Into<PathBuf>) {
        self.doors.lock().unwrap_or_else(PoisonError::into_inner).insert(machine, door.into());
    }
    /// What other machines hand to this machine's door: the host's door keeps it here ([`crate::Host::hear_at_door`]).
    pub fn given(&self) -> Given {
        self.given.clone()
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
    let mut nonce = [0u8; 32];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let proof = exchange(&mut stream, &mut answers, "prove", &json!({ "from": from_json, "nonce": core_base::hex::encode(&nonce) }))?;
    let key: Option<PublicKey> = proof.get("key").and_then(|key| serde_json::from_value(key.clone()).ok());
    let signature: Option<Signature> = proof.get("signature").and_then(|signature| serde_json::from_value(signature.clone()).ok());
    match (key, signature) {
        (Some(key), Some(signature)) if core_replica::path::peer_proved(from, to, &nonce, &key, &signature) => {}
        (Some(key), Some(_)) if MachineId::of_key(&key) != to => return Err(format!("the door does not prove it is that machine: the machine {} answers there", MachineId::of_key(&key))),
        _ => return Err("the door does not prove it is that machine: its proof does not verify".into()),
    }
    let units: Vec<String> = messages.iter().map(|m| core_base::hex::encode(m)).collect();
    exchange(&mut stream, &mut answers, "give", &json!({ "from": from_json, "units": units }))
}

/// One request and its answer on a connection that stays open: the `result`, or the `error` as text.
fn exchange(stream: &mut UnixStream, answers: &mut BufReader<UnixStream>, method: &str, params: &Value) -> Result<Value, String> {
    writeln!(stream, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).and_then(|()| stream.flush()).map_err(|e| e.to_string())?;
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
        let Some(door) = self.door_of(to) else {
            return Err(unreachable(to, "no door is known for it (run --peer <machine>=<door>)"));
        };
        give(&door, from, to, &units).map(|_| ()).map_err(|why| unreachable(to, why))
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.given.take()
    }
}
