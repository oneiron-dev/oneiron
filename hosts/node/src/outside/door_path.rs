//! The path between two machines, door to door: a message for another machine is handed to that machine's door
//! (`give`), and what other machines handed to this machine's door waits there until the host takes it. The door of
//! another machine is a Unix socket on this machine: the peer's own door, or the Owner's forward of it (OpenSSH
//! carries a Unix socket from one machine to another). The path moves bytes only: every unit is judged by the Gate.

use core_base::register::Refusal;
use core_machine::MachineId;
use core_replica::path::Port;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The longest a hand-over waits for the other door's answer.
const GIVE_WAIT: Duration = Duration::from_secs(10);

/// What other machines handed to this machine's door, in the order it came, until the host takes it.
#[derive(Clone, Default)]
pub struct Given(Arc<Mutex<Vec<(MachineId, Vec<u8>)>>>);

impl Given {
    fn held(&self) -> MutexGuard<'_, Vec<(MachineId, Vec<u8>)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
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

/// Hands `messages` from `from` to the door at `door`; its answer.
pub fn give(door: &Path, from: MachineId, messages: &[Vec<u8>]) -> Result<Value, String> {
    let units: Vec<String> = messages.iter().map(|m| core_base::hex::encode(m)).collect();
    let params = json!({ "from": serde_json::to_value(from).map_err(|e| e.to_string())?, "units": units });
    let answer = crate::door::ask_waiting(door, "give", &params, GIVE_WAIT).map_err(|e| e.to_string())?;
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
        give(&door, from, &units).map(|_| ()).map_err(|why| unreachable(to, why))
    }
    fn take(&mut self, _at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.given.take()
    }
}
