//! Joining-machine outside-door admission and RPC serving (row
//! `a-box-becomes-a-machine-of-the-vault-by-one-line`).
//!
//! Law L1 lives in the type separation: [`AdmittedMachineJoin`] carries no
//! [`core_gate::call::BoundKey`] and can only be constructed by [`bind_machine_join_connection`]
//! after the Gate proves the joining box's key against the named pairing link. Therefore a
//! joining-machine connection can never reach [`super::ws_rpc::Route::serve`],
//! `Gate::call_bound`, `SubOpen`, or any verb or read other than `machine.redeem` for its own
//! link.

use super::ws_rpc::{Route, line, stopped};
use super::ws_sub::sub_line;
use super::{Asked, Ends, Reply, What, refused};
use crate::Host;
use crate::ws::{Answer, Complete, DoorHandler, Sink, Socket, Wire};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::machine::REDEEM;
use core_gate::types::{CallAnswer, CallId};
use core_machine::acts::{KIND_PAIRED, Paired};
use core_machine::pairing::{
    PURPOSE_PAIRING_POSSESSION, PairingAnswer, PairingLink, PairingLinkId, pairing_message,
    redeem_at,
};
use core_machine::rows::TABLE_LINK;
use core_machine::{Admission, DeviceClass, MachineId};
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::{PublicKey, Signature};
use core_vault::VaultId;
use host_door_client::fresh_bytes;
use host_door_client::machine::{
    MACHINE_JOIN_WAITING, MachineJoinProof, PURPOSE_MACHINE_JOIN_PROOF,
    PURPOSE_SEALED_MACHINE_JOIN_PROOF, machine_join_challenge_message,
    sealed_machine_join_challenge_message,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

/// What the loop's trace calls the joining-machine redeem step on the outside door.
pub(super) const METHOD_REDEEM: &str = "ws.machine.redeem";

const WAITING_PAIRINGS_FILE: &str = "waiting_pairings.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JoinState {
    /// The pairing link is still waiting in `TABLE_LINK` and has not been redeemed yet.
    Waiting,
    /// This box's key was already paired on this exact link and machine (repeat after lost
    /// answer or after an Owner approved a waiting pairing).
    AlreadyPaired(MachineId),
}

/// One outside-door connection proved for a single pairing link by the joining box's key.
/// Private fields ensure it is only constructed by [`bind_machine_join_connection`].
/// Carries no [`core_gate::call::BoundKey`].
#[derive(Clone)]
pub(super) struct AdmittedMachineJoin {
    call: CallId,
    link: PairingLinkId,
    key: PublicKey,
    device: DeviceClass,
    possession: Signature,
    state: JoinState,
}

impl fmt::Debug for AdmittedMachineJoin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdmittedMachineJoin")
            .field("call", &self.call)
            .field("link", &self.link)
            .field("key", &self.key)
            .field("device", &self.device)
            .field("state", &self.state)
            .finish()
    }
}

/// Single redeem step queued onto the door's main loop for one admitted joining-machine
/// connection.
pub(super) struct MachineJoinRedeem {
    admitted: AdmittedMachineJoin,
    answer: PairingAnswer,
    peer_door: Option<PathBuf>,
}

/// A joining machine's pairing answer held on a showing machine that keeps no Owner key in its
/// keystore, waiting for one press of the Owner (`oneiron [--as <keys>] machine approve`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WaitingPairing {
    pub link: PairingLinkId,
    pub machine: MachineId,
    pub key: PublicKey,
    pub device: DeviceClass,
    pub answer_raw: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_door: Option<String>,
}

fn waiting_pairings_path(keys_dir: &Path) -> PathBuf {
    keys_dir.join(WAITING_PAIRINGS_FILE)
}

fn load_waiting(keys_dir: &Path) -> Vec<WaitingPairing> {
    let path = waiting_pairings_path(keys_dir);
    let Ok(bytes) = std::fs::read(&path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_waiting(keys_dir: &Path, entries: &[WaitingPairing]) -> io::Result<()> {
    let path = waiting_pairings_path(keys_dir);
    if entries.is_empty() {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    let tmp = keys_dir.join(format!(
        "{WAITING_PAIRINGS_FILE}.{}.tmp",
        std::process::id()
    ));
    let bytes = serde_json::to_vec_pretty(entries)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, &bytes)?;
    }
    std::fs::rename(&tmp, &path)
}

/// Lists waiting pairings whose link row still exists in `snap`, pruning stale entries whose links
/// were redeemed or removed.
pub(super) fn list_live_waiting(keys_dir: &Path, snap: &dyn View) -> Vec<WaitingPairing> {
    let loaded = load_waiting(keys_dir);
    if loaded.is_empty() {
        return loaded;
    }
    let live: Vec<WaitingPairing> = loaded
        .iter()
        .filter(|e| snap.get(&RowKey::by_id(TABLE_LINK, e.link.0)).is_some())
        .cloned()
        .collect();
    if live.len() != loaded.len() {
        let _ = save_waiting(keys_dir, &live);
    }
    live
}

/// Removes any waiting pairing recorded for `machine` (called when `machine.redeem` lands) and
/// returns its recorded `peer_door` path if one was kept.
pub(crate) fn take_waiting_for_machine(keys_dir: &Path, machine: MachineId) -> Option<PathBuf> {
    let loaded = load_waiting(keys_dir);
    if loaded.is_empty() {
        return None;
    }
    let original_len = loaded.len();
    let mut found_door: Option<PathBuf> = None;
    let mut kept = Vec::with_capacity(original_len);
    for entry in loaded {
        if entry.machine == machine {
            if found_door.is_none() {
                found_door = entry.peer_door.map(PathBuf::from);
            }
        } else {
            kept.push(entry);
        }
    }
    if kept.len() != original_len {
        let _ = save_waiting(keys_dir, &kept);
    }
    found_door
}

fn record_waiting(keys_dir: &Path, snap: &dyn View, entry: WaitingPairing) -> Result<(), Refusal> {
    let mut live = list_live_waiting(keys_dir, snap);
    if let Some(existing) = live.iter().find(|e| e.link == entry.link)
        && existing.key != entry.key
    {
        return Err(Refusal::new(
            core_machine::words::LINK_USED,
            "another joining machine is already waiting on this pairing link",
        ));
    }
    live.retain(|e| e.link != entry.link);
    live.push(entry);
    save_waiting(keys_dir, &live).map_err(|e| {
        Refusal::new(
            core_machine::words::PAYLOAD_UNREADABLE,
            format!("could not record waiting pairing on this machine: {e}"),
        )
    })
}

/// THE ONE MAPPING for a link that is no longer in `TABLE_LINK`: maps a proved pairing proof to
/// `JoinState::AlreadyPaired(machine)` when this exact key was already paired via this exact link
/// on this machine (still in and not past its temporary cutoff), or to the exact refusal word
/// (`machine.link_used`, `machine.bad_possession`, `machine.removed`, or
/// `grant.end_not_allowed`).
#[allow(clippy::too_many_arguments)]
fn already_paired_on_this_link(
    host: &Host,
    snap: &dyn View,
    this_machine: MachineId,
    link_id: &PairingLinkId,
    key: &PublicKey,
    device: DeviceClass,
    possession: &Signature,
    now: Moment,
) -> Result<JoinState, Refusal> {
    let used = || {
        Refusal::new(
            core_machine::words::LINK_USED,
            "no such waiting link here: it was used, or shown elsewhere",
        )
    };
    let machine = MachineId::of_key(key);
    let Some((admission, started, is_in, temporary)) = host.gate.machine_join_record(&machine)
    else {
        return Err(used());
    };
    match admission {
        Admission::Paired { link, admitted_on }
            if link == *link_id && admitted_on == this_machine => {}
        _ => return Err(used()),
    }
    let Some(act_id) = started else {
        return Err(used());
    };
    let Some(act) = core_vault::log::act(snap, &act_id) else {
        return Err(used());
    };
    if act.body.kind != KIND_PAIRED {
        return Err(used());
    }
    let Some(paired) = Paired::from_bytes(&act.body.payload) else {
        return Err(Refusal::new(
            core_machine::words::PAYLOAD_UNREADABLE,
            "the paired act for this machine does not read",
        ));
    };
    if paired.link != *link_id || paired.key != *key || paired.admitted_on != this_machine {
        return Err(used());
    }
    let message = pairing_message(
        &paired.link,
        &paired.challenge,
        &paired.pin_print,
        key,
        device,
    );
    if device != paired.device
        || !core_secret::verify(key, PURPOSE_PAIRING_POSSESSION, &message, possession)
    {
        return Err(Refusal::new(
            core_machine::words::BAD_POSSESSION,
            "the joining machine did not prove its key over this link's challenge, pin and device class",
        ));
    }
    if !is_in {
        return Err(Refusal::new(
            core_machine::words::REMOVED,
            "this machine was removed, for good",
        ));
    }
    if let Some(t) = temporary
        && t.cutoff <= now
    {
        return Err(Refusal::new(
            core_grant::words::END_NOT_ALLOWED,
            "the temporary pairing link's end is already past",
        ));
    }
    Ok(JoinState::AlreadyPaired(machine))
}

/// Classifies a joining machine's proved pairing link against the current store snapshot.
/// Checks `TABLE_LINK` first and routes any missing link row straight to
/// [`already_paired_on_this_link`] with no prior key-uniqueness early return.
fn classify_machine_join(
    host: &Host,
    snap: &dyn View,
    this_machine: MachineId,
    proof: &MachineJoinProof,
    now: Moment,
) -> Result<JoinState, Refusal> {
    let key = RowKey::by_id(TABLE_LINK, proof.link.0);
    let Some(row) = snap.get(&key) else {
        return already_paired_on_this_link(
            host,
            snap,
            this_machine,
            &proof.link,
            &proof.key,
            proof.device,
            &proof.possession,
            now,
        );
    };
    let link = PairingLink::from_row(&row).map_err(|_| {
        Refusal::new(
            core_machine::words::PAYLOAD_UNREADABLE,
            "the link's row does not read",
        )
    })?;
    if link.shown_on != this_machine {
        return Err(Refusal::new(
            core_machine::words::LINK_NOT_HERE,
            "a pairing link is admitted only by the machine that showed it",
        ));
    }
    if let Some(t) = link.temporary
        && t.cutoff <= now
    {
        return Err(Refusal::new(
            core_grant::words::END_NOT_ALLOWED,
            "the temporary pairing link's end is already past",
        ));
    }
    let offer = link.offer();
    let message = pairing_message(
        &link.id,
        &link.challenge,
        &offer.print(),
        &proof.key,
        proof.device,
    );
    if !core_secret::verify(
        &proof.key,
        PURPOSE_PAIRING_POSSESSION,
        &message,
        &proof.possession,
    ) {
        return Err(Refusal::new(
            core_machine::words::BAD_POSSESSION,
            "the joining machine did not prove its key over this link's challenge, pin and device class",
        ));
    }
    let live_waiting = list_live_waiting(&host.keys_dir, snap);
    if let Some(existing) = live_waiting.iter().find(|e| e.link == proof.link)
        && existing.key != proof.key
    {
        return Err(Refusal::new(
            core_machine::words::LINK_USED,
            "another joining machine is already waiting on this pairing link",
        ));
    }
    host.gate.check_new_machine_key(&proof.key)?;
    Ok(JoinState::Waiting)
}

/// Verifies one joining-machine upgrade handshake on the door's main loop, spending the issued
/// challenge once and constructing an [`AdmittedMachineJoin`] only when `proof` proves possession
/// of `proof.key` over the upgrade challenge AND either matches a live waiting link or maps
/// through [`already_paired_on_this_link`] to an already-paired machine for this exact link.
pub(super) fn bind_machine_join_connection(
    host: &mut Host,
    call: CallId,
    proof: MachineJoinProof,
    channel_binding: Option<[u8; 32]>,
) -> Result<AdmittedMachineJoin, Refusal> {
    let Some(asked) = host.asked.remove(&call) else {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the upgrade challenge was not issued by this host or was already spent",
        ));
    };
    let snap = host.gate.store_snapshot();
    core_vault::end::serves(core_vault::end::read_end(&snap)?.as_ref())?;
    let challenge = host.gate.challenge_for(call, asked);
    let (purpose, msg) = match channel_binding.as_ref() {
        Some(binding) => (
            PURPOSE_SEALED_MACHINE_JOIN_PROOF,
            sealed_machine_join_challenge_message(&challenge, &proof.link, binding),
        ),
        None => (
            PURPOSE_MACHINE_JOIN_PROOF,
            machine_join_challenge_message(&challenge, &proof.link),
        ),
    };
    if !core_secret::verify(&proof.key, purpose, &msg, &proof.challenge_signature) {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the joining machine's upgrade signature does not verify",
        ));
    }
    if !host.gate.standing().rooted {
        return Err(Refusal::new(
            core_machine::words::NO_ROOT,
            "a vault with no root is one machine: no machine pairs",
        ));
    }
    let this_machine = MachineId(host.gate.machine());
    let state = classify_machine_join(host, &snap, this_machine, &proof, asked.authority)?;
    Ok(AdmittedMachineJoin {
        call,
        link: proof.link,
        key: proof.key,
        device: proof.device,
        possession: proof.possession,
        state,
    })
}

impl Route {
    /// Serves one joining-machine WebSocket connection on the calling thread. Only `machine.redeem`
    /// for `admitted.link` and `admitted.key` may reach the door loop; every other verb, door
    /// method, read, subscription, or link is refused with no Gate dispatch.
    pub(super) fn serve_machine_join<S: Socket>(
        &self,
        mut wire: Wire<S>,
        admitted: AdmittedMachineJoin,
    ) -> io::Result<()> {
        let mut handler = MachineJoinConnHandler {
            route: self,
            admitted: Some(admitted),
        };
        wire.pump_door(&mut handler)
    }

    fn submit_machine_redeem(
        &self,
        redeem: MachineJoinRedeem,
        complete: Complete<Answer>,
    ) -> io::Result<()> {
        let asked = Asked {
            what: What::MachineJoinRedeem(Box::new(redeem)),
            reply: Reply::Rpc(complete),
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct MachineJoinConnHandler<'a> {
    route: &'a Route,
    admitted: Option<AdmittedMachineJoin>,
}

type RpcErr = (i64, String, Option<Value>);

fn unbound_refusal() -> RpcErr {
    refused(Refusal::new(
        core_people::words::KEY_NOT_BOUND,
        "a joining machine connection is admitted only for its own pairing redeem",
    ))
}

fn wrong_link_refusal() -> RpcErr {
    refused(Refusal::new(
        core_machine::words::LINK_NOT_HERE,
        "this connection is admitted only for its own pairing link",
    ))
}

fn bad_possession_refusal() -> RpcErr {
    refused(Refusal::new(
        core_machine::words::BAD_POSSESSION,
        "the pairing answer does not match this connection's proved key, device and possession",
    ))
}

fn bad_request(why: &str) -> RpcErr {
    (-32602, why.to_owned(), None)
}

fn parse_rpc_object(request: &[u8]) -> Result<serde_json::Map<String, Value>, RpcErr> {
    let text = std::str::from_utf8(request).map_err(|_| bad_request("the call is no JSON text"))?;
    if !text.trim_start().starts_with('{') {
        return Err(bad_request("the call is no JSON object"));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(bad_request("the call does not read as a JSON object")),
    }
}

fn parse_peer_door(value: Option<&Value>) -> Result<Option<PathBuf>, RpcErr> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.is_empty() || s.contains('\0') || !Path::new(s).is_absolute() {
                return Err(bad_request("peer_door must be a non-empty absolute path"));
            }
            Ok(Some(PathBuf::from(s)))
        }
        _ => Err(bad_request("peer_door must be a string or null")),
    }
}

fn parse_machine_redeem(
    map: &serde_json::Map<String, Value>,
    admitted: &AdmittedMachineJoin,
) -> Result<(PairingAnswer, Option<PathBuf>), RpcErr> {
    let allowed = ["verb", "answer", "answer_raw", "peer_door"];
    if map.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(bad_request("unknown field in machine redeem request"));
    }
    let has_raw = map.get("answer_raw").is_some_and(|v| !v.is_null());
    let has_json = map.get("answer").is_some_and(|v| !v.is_null());
    let answer: PairingAnswer = match (has_raw, has_json) {
        (true, false) => {
            let Some(hex) = map.get("answer_raw").and_then(Value::as_str) else {
                return Err(bad_request("answer_raw must be a hex string"));
            };
            let raw = core_base::hex::decode_vec_any_case(hex)
                .ok_or_else(|| bad_request("answer_raw is not hex"))?;
            postcard::from_bytes(&raw)
                .map_err(|_| bad_request("answer_raw does not decode as a PairingAnswer"))?
        }
        (false, true) => serde_json::from_value(map["answer"].clone())
            .map_err(|_| bad_request("answer does not decode as a PairingAnswer"))?,
        _ => {
            return Err(bad_request(
                "machine redeem takes exactly one of answer or answer_raw",
            ));
        }
    };
    if answer.link != admitted.link {
        return Err(wrong_link_refusal());
    }
    if answer.key != admitted.key
        || answer.device != admitted.device
        || answer.possession != admitted.possession
    {
        return Err(bad_possession_refusal());
    }
    let peer_door = parse_peer_door(map.get("peer_door"))?;
    Ok((answer, peer_door))
}

impl DoorHandler for MachineJoinConnHandler<'_> {
    fn on_rpc(&mut self, request: Vec<u8>, complete: Complete<Answer>) -> io::Result<()> {
        let map = match parse_rpc_object(&request) {
            Ok(map) => map,
            Err(err) => return complete(line(Err(err)).into_bytes().into()),
        };
        if map.contains_key("method") {
            return complete(line(Err(unbound_refusal())).into_bytes().into());
        }
        let Some(verb_str) = map.get("verb").and_then(Value::as_str) else {
            return complete(
                line(Err(bad_request("the call names no verb")))
                    .into_bytes()
                    .into(),
            );
        };
        let Ok(verb) = Name::parse(verb_str) else {
            return complete(
                line(Err(bad_request("the call's verb is no name")))
                    .into_bytes()
                    .into(),
            );
        };
        // Every verb and read other than `machine.redeem` is refused as an unbound key.
        if verb != REDEEM {
            return complete(line(Err(unbound_refusal())).into_bytes().into());
        }
        let Some(admitted) = &self.admitted else {
            let used = refused(Refusal::new(
                core_machine::words::LINK_USED,
                "the pairing redeem has already been submitted on this connection",
            ));
            return complete(Answer::last(line(Err(used)).into_bytes()));
        };
        match parse_machine_redeem(&map, admitted) {
            Ok((answer, peer_door)) => {
                // Take `self.admitted` so at most one redeem RPC is ever dispatched on this wire.
                let admitted = self.admitted.take().expect("admitted checked above");
                self.route.submit_machine_redeem(
                    MachineJoinRedeem {
                        admitted,
                        answer,
                        peer_door,
                    },
                    complete,
                )
            }
            Err(err) => complete(line(Err(err)).into_bytes().into()),
        }
    }

    fn on_sub_open(
        &mut self,
        id: u64,
        generation: u64,
        _request: Vec<u8>,
        sink: Sink,
    ) -> io::Result<()> {
        let commit = self.route.commit.load(Ordering::Relaxed);
        let bytes = sub_line(Err(unbound_refusal()), commit).into_bytes();
        sink.push_sub(id, generation, bytes, false, false)
    }

    fn on_sub_close(&mut self, _id: u64, _generation: u64) -> io::Result<()> {
        Ok(())
    }

    fn on_close(&mut self) {}
}

fn done_reply(
    machine: MachineId,
    vault: VaultId,
    admitted_on: MachineId,
    peer_door: Option<&Path>,
    already_paired: bool,
) -> String {
    line(Ok(json!({
        "answer": "done",
        "machine": machine,
        "vault": vault,
        "admitted_on": admitted_on,
        "peer_door": peer_door.and_then(|p| p.to_str()),
        "already_paired": already_paired,
    })))
}

fn waiting_reply(
    link: PairingLinkId,
    machine: MachineId,
    vault: VaultId,
    admitted_on: MachineId,
) -> String {
    line(Ok(json!({
        "answer": "waiting",
        "word": MACHINE_JOIN_WAITING,
        "why": "pairing answer waits on the showing machine for one press of the Owner",
        "link": link,
        "machine": machine,
        "vault": vault,
        "admitted_on": admitted_on,
    })))
}

impl Host {
    /// Answers the joining machine's single `machine.redeem` RPC on the door's main loop and
    /// closes the joining connection.
    pub(super) fn answer_machine_redeem(&mut self, req: &MachineJoinRedeem) -> (String, Ends) {
        let times = self.clock.now();
        let snap = self.gate.store_snapshot();
        if let Err(r) =
            core_vault::end::read_end(&snap).and_then(|end| core_vault::end::serves(end.as_ref()))
        {
            return (line(Err(refused(r))), Ends::Connection);
        }
        let Some(vault) = self.gate.standing().vault else {
            return (
                line(Err(refused(Refusal::new(
                    core_machine::words::NO_ROOT,
                    "a vault with no root is one machine: no machine pairs",
                )))),
                Ends::Connection,
            );
        };
        let this_machine = MachineId(self.gate.machine());

        // Repeat after a lost answer or Owner approval: re-check standing through the one mapping.
        if matches!(req.admitted.state, JoinState::AlreadyPaired(_)) {
            return match already_paired_on_this_link(
                self,
                &snap,
                this_machine,
                &req.answer.link,
                &req.answer.key,
                req.answer.device,
                &req.answer.possession,
                times.authority,
            ) {
                Ok(JoinState::AlreadyPaired(machine)) => {
                    if let Some(peer_door) = &req.peer_door {
                        self.register_peer_door(machine, peer_door.clone());
                    } else {
                        self.meet(machine);
                    }
                    (
                        done_reply(
                            machine,
                            vault,
                            this_machine,
                            self.owner_door_path.as_deref(),
                            true,
                        ),
                        Ends::Connection,
                    )
                }
                Ok(JoinState::Waiting) => unreachable!(),
                Err(r) => (line(Err(refused(r))), Ends::Connection),
            };
        }

        // Dry-check the pairing link at the live commit moment before touching signing or state.
        if let Err(r) = redeem_at(&snap, this_machine, &req.answer, times.authority) {
            if r.word == core_machine::words::LINK_USED {
                return match already_paired_on_this_link(
                    self,
                    &snap,
                    this_machine,
                    &req.answer.link,
                    &req.answer.key,
                    req.answer.device,
                    &req.answer.possession,
                    times.authority,
                ) {
                    Ok(JoinState::AlreadyPaired(machine)) => {
                        if let Some(peer_door) = &req.peer_door {
                            self.register_peer_door(machine, peer_door.clone());
                        } else {
                            self.meet(machine);
                        }
                        (
                            done_reply(
                                machine,
                                vault,
                                this_machine,
                                self.owner_door_path.as_deref(),
                                true,
                            ),
                            Ends::Connection,
                        )
                    }
                    Ok(JoinState::Waiting) => unreachable!(),
                    Err(mapped) => (line(Err(refused(mapped))), Ends::Connection),
                };
            }
            return (line(Err(refused(r))), Ends::Connection);
        }

        let answer_raw_bytes = postcard::to_allocvec(&req.answer).expect("pairing answer encodes");
        let answer_raw_hex = core_base::hex::encode(&answer_raw_bytes);
        let joining_machine = MachineId::of_key(&req.answer.key);

        let record_for_owner = |host: &Host| -> Result<(), Refusal> {
            record_waiting(
                &host.keys_dir,
                &snap,
                WaitingPairing {
                    link: req.answer.link,
                    machine: joining_machine,
                    key: req.answer.key,
                    device: req.answer.device,
                    answer_raw: answer_raw_hex.clone(),
                    peer_door: req
                        .peer_door
                        .as_ref()
                        .and_then(|p| p.to_str().map(str::to_owned)),
                },
            )
        };

        // If this machine keeps no Owner signing key in its keystore, hold the answer here for
        // one press of the Owner (`oneiron [--as <keys>] machine approve`).
        if !self.can_sign_redeem_here() {
            if let Err(r) = record_for_owner(self) {
                return (line(Err(refused(r))), Ends::Connection);
            }
            return (
                waiting_reply(req.answer.link, joining_machine, vault, this_machine),
                Ends::Connection,
            );
        }

        let place = core_vault::log::log_place();
        let input = self.framed(&REDEEM, answer_raw_bytes, place);
        let call = CallId::of(&[b"ws.machine.redeem", &fresh_bytes()]);
        match self.call_with_this_machines_key(call, REDEEM, input, place) {
            Some(CallAnswer::Done { output, .. }) => {
                let machine: MachineId = match postcard::from_bytes(&output) {
                    Ok(m) => m,
                    Err(_) => {
                        return (
                            line(Err(refused(Refusal::new(
                                core_machine::words::PAYLOAD_UNREADABLE,
                                "redeem output did not decode as MachineId",
                            )))),
                            Ends::Connection,
                        );
                    }
                };
                let _ = take_waiting_for_machine(&self.keys_dir, machine);
                if let Some(peer_door) = &req.peer_door {
                    self.register_peer_door(machine, peer_door.clone());
                } else {
                    self.meet(machine);
                }
                (
                    done_reply(
                        machine,
                        vault,
                        this_machine,
                        self.owner_door_path.as_deref(),
                        false,
                    ),
                    Ends::Connection,
                )
            }
            Some(CallAnswer::Held { .. }) | None => {
                if let Err(r) = record_for_owner(self) {
                    return (line(Err(refused(r))), Ends::Connection);
                }
                (
                    waiting_reply(req.answer.link, joining_machine, vault, this_machine),
                    Ends::Connection,
                )
            }
            Some(CallAnswer::Refused { refusal, .. }) => {
                if refusal.word == core_machine::words::LINK_USED
                    || refusal.word == core_machine::words::KNOWN_KEY
                {
                    let fresh_snap = self.gate.store_snapshot();
                    let now = self.clock.now().authority;
                    if let Ok(JoinState::AlreadyPaired(machine)) = already_paired_on_this_link(
                        self,
                        &fresh_snap,
                        this_machine,
                        &req.answer.link,
                        &req.answer.key,
                        req.answer.device,
                        &req.answer.possession,
                        now,
                    ) {
                        if let Some(peer_door) = &req.peer_door {
                            self.register_peer_door(machine, peer_door.clone());
                        } else {
                            self.meet(machine);
                        }
                        return (
                            done_reply(
                                machine,
                                vault,
                                this_machine,
                                self.owner_door_path.as_deref(),
                                true,
                            ),
                            Ends::Connection,
                        );
                    }
                }
                (line(Err(refused(refusal))), Ends::Connection)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core_base::fingerprint::{Id, Purpose};
    use core_machine::MachineId;
    use core_machine::pairing::{ChallengeBoundPin, PairingLinkId};
    use core_vault::VaultId;
    use core_vault::checkpoint::{CheckpointId, PairingPin, QuorumPolicy};
    use host_door_client::machine::{MACHINE_LINE_PREFIX, MACHINE_LINE_UNREADABLE, MachineLine};
    use proptest::prelude::*;

    /// Minimum decoded byte length of a well-formed `MachineLine` (`postcard(LinePayload) || tag4`):
    /// version (1) + address=None (1) + link Id (34) + challenge (32) + vault Id (34)
    /// + checkpoint=None (1) + quorum (min 2) + shown_on Id (34) + tag4 (4) = 143 bytes.
    const MIN_VALID_MACHINE_LINE_BYTES: usize = 143;

    fn chat_safe_address() -> impl Strategy<Value = Option<String>> {
        prop_oneof![
            Just(None),
            "[a-z0-9.-]{1,32}:[1-9][0-9]{0,4}".prop_map(Some),
        ]
    }

    /// Arbitrary texts that provably cannot be a well-formed `MachineLine`.
    ///
    /// A well-formed machine line (after `str::trim()`) has the form
    /// `oneiron-machine-1-<lower-hex>`, where `<lower-hex>` is non-empty even-length lowercase
    /// hexadecimal decoding to `postcard(LinePayload { version: 1, address, offer }) || tag4`
    /// (at least `MIN_VALID_MACHINE_LINE_BYTES` = 143 bytes). Because its alphabet `[a-z0-9-]`
    /// (plus optional surrounding whitespace) lies inside `".*"`, an unrestricted string strategy
    /// can in principle draw a valid line. Each arm below stays strictly outside that language by
    /// construction so `random_text_is_never_read_as_a_machine_line` asserts unconditionally and
    /// never skips a case.
    fn unreadable_machine_line_text() -> impl Strategy<Value = String> {
        // 1. Arbitrary text whose trimmed form never starts with `MACHINE_LINE_PREFIX`.
        let wrong_prefix = any::<String>().prop_map(|s| {
            if s.trim().starts_with(MACHINE_LINE_PREFIX) {
                format!("!{s}")
            } else {
                s
            }
        });
        // 2. Right prefix followed by a suffix whose `trim_end()` is empty, odd-length, or
        //    contains a byte outside lowercase hex `[0-9a-f]`.
        let bad_hex = any::<String>().prop_map(|s| {
            let trimmed = s.trim_end();
            let valid_even_lower_hex = !trimmed.is_empty()
                && trimmed.len().is_multiple_of(2)
                && trimmed
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
            if valid_even_lower_hex {
                format!("{MACHINE_LINE_PREFIX}{trimmed}g")
            } else {
                format!("{MACHINE_LINE_PREFIX}{s}")
            }
        });
        // 3. Right prefix + valid lowercase hex strictly shorter than the minimum 143 bytes.
        let too_short = prop::collection::vec(any::<u8>(), 0..MIN_VALID_MACHINE_LINE_BYTES)
            .prop_map(|raw| format!("{MACHINE_LINE_PREFIX}{}", core_base::hex::encode(&raw)));
        // 4. Right prefix + valid lowercase hex whose first byte (`LinePayload.version`) != 1.
        let wrong_version = (
            any::<u8>().prop_map(|v| if v == 1 { 2 } else { v }),
            prop::collection::vec(any::<u8>(), 0..=200),
        )
            .prop_map(|(ver, mut rest)| {
                let mut raw = Vec::with_capacity(1 + rest.len());
                raw.push(ver);
                raw.append(&mut rest);
                format!("{MACHINE_LINE_PREFIX}{}", core_base::hex::encode(&raw))
            });
        prop_oneof![wrong_prefix, bad_hex, too_short, wrong_version]
    }

    proptest! {
        #[test]
        fn machine_line_round_trips_chat_safe_and_rejects_mutations(
            address in chat_safe_address(),
            has_checkpoint in any::<bool>(),
            vault_seed in any::<[u8; 8]>(),
            checkpoint_seed in any::<[u8; 8]>(),
            machine_seed in any::<[u8; 8]>(),
            link_seed in any::<[u8; 8]>(),
            challenge in any::<[u8; 32]>(),
            flip_pos in any::<usize>(),
        ) {
            let vault = VaultId(Id::of(Purpose::new("prop.vault"), &[&vault_seed]));
            let checkpoint = has_checkpoint.then(|| CheckpointId::of(&[&checkpoint_seed]));
            let shown_on = MachineId(Id::of(Purpose::new("prop.machine"), &[&machine_seed]));
            let link = PairingLinkId(Id::of(Purpose::new("prop.link"), &[&link_seed]));
            let offer = ChallengeBoundPin {
                link,
                challenge,
                pin: PairingPin {
                    vault,
                    checkpoint,
                    quorum: QuorumPolicy::owner_roots(std::iter::empty()),
                },
                shown_on,
            };
            let line = MachineLine::new(address, offer);
            let encoded = line.encode();
            prop_assert!(encoded.starts_with(MACHINE_LINE_PREFIX));
            prop_assert!(
                encoded
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            );
            let payload_len = encoded.len() - MACHINE_LINE_PREFIX.len();
            prop_assert!(payload_len / 2 >= MIN_VALID_MACHINE_LINE_BYTES);
            let parsed = MachineLine::parse(&encoded).expect("encoded machine line must parse");
            prop_assert_eq!(parsed, line);

            let idx = MACHINE_LINE_PREFIX.len() + (flip_pos % payload_len);
            let mut mutated = encoded.into_bytes();
            mutated[idx] = if mutated[idx] == b'a' { b'b' } else { b'a' };
            let mutated = String::from_utf8(mutated).unwrap();
            let err = MachineLine::parse(&mutated).expect_err("mutated machine line must refuse");
            prop_assert_eq!(err.word(), MACHINE_LINE_UNREADABLE);
        }

        #[test]
        fn random_text_is_never_read_as_a_machine_line(text in unreadable_machine_line_text()) {
            let parsed = MachineLine::parse(&text);
            prop_assert!(
                parsed.is_err(),
                "unreadable text must never parse as a machine line: {parsed:?}"
            );
            let err = parsed.unwrap_err();
            prop_assert_eq!(err.word(), MACHINE_LINE_UNREADABLE);
        }
    }
}
