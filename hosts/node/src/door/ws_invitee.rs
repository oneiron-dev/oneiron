//! Invitee-scoped outside-door admission and RPC serving (row
//! `an-invited-person-comes-in-at-the-outside-door-by-one-line`).
//!
//! Law L1 lives in the type separation: [`AdmittedInvitee`] carries no [`core_gate::call::BoundKey`]
//! and can only be constructed by [`bind_invitee_connection`] after the Gate proves the unbound key
//! against the named invitation. Therefore an invitee connection can never reach
//! [`super::ws_rpc::Route::serve`], `Gate::call_bound`, `SubOpen`, or any verb or read other than
//! `people.accept_invite` on its own invitation.

use super::ws_rpc::{Route, line, stopped};
use super::ws_sub::sub_line;
use super::{Asked, Ends, Reply, What, refused};
use crate::Host;
use crate::forms::Forms;
use crate::ws::{Answer, Complete, DoorHandler, Sink, Socket, Wire};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::people;
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
use core_people::acts::KeyClass;
use core_people::invitee::{AcceptArgs, AcceptWith};
use core_people::{InvitationId, Presented};
use core_rows::scope::Place;
use core_rows::store::View;
use core_secret::{PublicKey, Signature};
use core_vault::{ActBody, SignedAct};
use host_door_client::invite::InviteeProof;
use serde_json::{Value, json};
use std::fmt;
use std::io;
use std::sync::atomic::Ordering;
use std::time::Instant;
use zeroize::Zeroizing;

/// What the loop's trace calls invitee accept steps on the outside door.
pub(super) const METHOD_PREPARE: &str = "ws.invitee.prepare";
pub(super) const METHOD_LAND: &str = "ws.invitee.land";

/// One outside-door connection proved for a single waiting invitation by a key that speaks for
/// nobody. Private fields ensure it is only constructed by [`bind_invitee_connection`].
#[derive(Clone)]
pub(super) struct AdmittedInvitee {
    call: CallId,
    asked: Times,
    invitation: InvitationId,
    secret: Zeroizing<[u8; 32]>,
    key: PublicKey,
    signature: Signature,
    channel_binding: Option<[u8; 32]>,
}

impl fmt::Debug for AdmittedInvitee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdmittedInvitee")
            .field("call", &self.call)
            .field("invitation", &self.invitation)
            .field("secret", &"[hidden]")
            .field("key", &self.key)
            .finish()
    }
}

/// Prepare step queued onto the door's main loop for one admitted invitee connection.
pub(super) struct InviteePrepare {
    admitted: AdmittedInvitee,
}

/// Land step queued onto the door's main loop for one admitted invitee connection.
pub(super) struct InviteeLand {
    admitted: AdmittedInvitee,
    signed_act: Option<SignedAct>,
}

/// Verifies one invitee upgrade handshake on the door's main loop, spending the issued challenge
/// once and constructing an [`AdmittedInvitee`] only when `proof.key` speaks for nobody and proves
/// `proof.invitation`.
pub(super) fn bind_invitee_connection(
    host: &mut Host,
    call: CallId,
    proof: InviteeProof,
    channel_binding: Option<[u8; 32]>,
) -> Result<AdmittedInvitee, Refusal> {
    let Some(asked) = host.asked.remove(&call) else {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the upgrade challenge was not issued by this host or was already spent",
        ));
    };
    let snap = host.gate.store_snapshot();
    let admitted = AdmittedInvitee {
        call,
        asked,
        invitation: proof.invitation,
        secret: Zeroizing::new(proof.secret),
        key: proof.key,
        signature: proof.signature.clone(),
        channel_binding,
    };
    verify_or_prepare_invitee(host, &snap, &admitted)?;
    Ok(admitted)
}

/// Verifies an invitee proof on the door's main loop for both bind and prepare steps, returning
/// `Ok(Some(ActBody))` in a rooted vault and `Ok(None)` in an unrooted vault. Every verification
/// refusal from either branch reaches [`map_invitee_refusal`].
fn verify_or_prepare_invitee(
    host: &Host,
    snap: &dyn View,
    admitted: &AdmittedInvitee,
) -> Result<Option<ActBody>, Refusal> {
    core_vault::end::serves(core_vault::end::read_end(snap)?.as_ref())?;
    let challenge = host.gate.challenge_for(admitted.call, admitted.asked);
    let place = core_vault::log::log_place();
    let result = if host.gate.standing().rooted {
        let req = invitee_accept_req(host, admitted, None, place);
        host.gate
            .prepare_invitee_accept(&req, admitted.asked)
            .map(Some)
    } else {
        check_key_unbound_unrooted(host, snap, &admitted.key).and_then(|()| {
            let presented = core_people::PresentedInvitee {
                invitation: admitted.invitation,
                secret: *admitted.secret,
                key: admitted.key,
                signature: admitted.signature.clone(),
            };
            match admitted.channel_binding.as_ref() {
                Some(binding) => core_people::invitee::prove_invitee_sealed(
                    snap, &presented, &challenge, binding,
                )
                .map(|_| None),
                None => {
                    core_people::invitee::prove_invitee(snap, &presented, &challenge).map(|_| None)
                }
            }
        })
    };
    result.map_err(|refusal| map_invitee_refusal(host, snap, admitted, &challenge, refusal))
}

/// Maps a verification or accept refusal on the invitee's way in: a repeat after a lost answer
/// (where the invitee's key is already bound to the person admitted by this now-closed invitation,
/// carrying the valid secret and invitee signature) ends with `people.invitation_closed` rather
/// than `people.bad_proof`. Every other refusal stands unchanged.
fn map_invitee_refusal(
    host: &Host,
    snap: &dyn View,
    admitted: &AdmittedInvitee,
    challenge: &core_people::Challenge,
    refusal: Refusal,
) -> Refusal {
    if refusal.word == core_people::words::BAD_PROOF
        && let Some(closed) = closed_for_already_bound_key(host, snap, admitted, challenge)
    {
        return closed;
    }
    refusal
}

fn check_key_unbound_unrooted(
    host: &Host,
    snap: &dyn View,
    key: &PublicKey,
) -> Result<(), Refusal> {
    if host.gate.speaking_keys().iter().any(|(k, _)| k == key) {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "an already-bound key cannot authenticate as an invitee",
        ));
    }
    if core_machine::MachineId::of_key(key).0 == host.gate.machine() {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "a machine key cannot authenticate as an invitee",
        ));
    }
    for (_, row) in snap.scan(&core_machine::rows::TABLE_MACHINE, b"") {
        let machine = core_machine::rows::MachineRow::from_row(&row).map_err(|_| {
            Refusal::new(
                core_people::words::KEY_NOT_BOUND,
                "a machine row could not be read to verify key standing",
            )
        })?;
        if machine.record.key == *key {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "a machine key cannot authenticate as an invitee",
            ));
        }
    }
    Ok(())
}

fn closed_for_already_bound_key(
    host: &Host,
    snap: &dyn View,
    admitted: &AdmittedInvitee,
    challenge: &core_people::Challenge,
) -> Option<Refusal> {
    let person = host
        .gate
        .speaking_keys()
        .into_iter()
        .find_map(|(k, p)| (k == admitted.key).then_some(p))?;
    let (inv, _) = core_people::invitation::read_invitation(snap, &admitted.invitation)?;
    if inv.person != person || inv.state == core_people::InvitationState::Waiting {
        return None;
    }
    let inv_proof = inv.proof.as_ref()?;
    if core_people::invitee::secret_commitment(&inv.id, &admitted.secret) != inv_proof.secret {
        return None;
    }
    let (purpose, message) = match admitted.channel_binding.as_ref() {
        Some(binding) => (
            core_people::invitee::PURPOSE_SEALED_INVITEE_PROOF,
            core_people::invitee::sealed_invitee_message(challenge, &inv.id, binding),
        ),
        None => (
            core_people::invitee::PURPOSE_INVITEE_PROOF,
            core_people::invitee::invitee_message(challenge, &inv.id),
        ),
    };
    if !core_secret::verify(&admitted.key, purpose, &message, &admitted.signature) {
        return None;
    }
    Some(Refusal::new(
        core_people::words::INVITATION_CLOSED,
        "the invitation is closed",
    ))
}

fn invitee_accept_req(
    host: &Host,
    admitted: &AdmittedInvitee,
    signed: Option<SignedAct>,
    place: Place,
) -> CallReq {
    let args = AcceptArgs {
        with: AcceptWith::Key {
            class: KeyClass::Device,
            signed,
        },
        invitation: admitted.invitation,
        secret: *admitted.secret,
    };
    let raw_args = Zeroizing::new(postcard::to_allocvec(&args).expect("accept args encode"));
    let presented = match admitted.channel_binding {
        Some(channel_binding) => Presented::SealedKey {
            key: admitted.key,
            signature: admitted.signature.clone(),
            channel_binding,
        },
        None => Presented::Key {
            key: admitted.key,
            signature: admitted.signature.clone(),
        },
    };
    CallReq {
        call: admitted.call,
        verb: people::ACCEPT_INVITE,
        input: host.framed(&people::ACCEPT_INVITE, raw_args.to_vec(), place),
        presented,
        for_whom: None,
        place,
    }
}

impl Route {
    /// Serves one invitee-admitted WebSocket connection on the calling thread. Only the prepare and
    /// land steps of `people.accept_invite` on `admitted.invitation` may reach the door loop; every
    /// other verb, read, subscription, or invitation is refused with no Gate dispatch.
    pub(super) fn serve_invitee<S: Socket>(
        &self,
        mut wire: Wire<S>,
        admitted: AdmittedInvitee,
    ) -> io::Result<()> {
        let mut handler = InviteeConnHandler {
            route: self,
            admitted: Some(admitted),
        };
        wire.pump_door(&mut handler)
    }

    fn submit_invitee_prepare(
        &self,
        prep: InviteePrepare,
        complete: Complete<Answer>,
    ) -> io::Result<()> {
        let asked = Asked {
            what: What::InviteePrepare(Box::new(prep)),
            reply: Reply::Rpc(complete),
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_invitee_land(&self, land: InviteeLand, complete: Complete<Answer>) -> io::Result<()> {
        let asked = Asked {
            what: What::InviteeLand(Box::new(land)),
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

struct InviteeConnHandler<'a> {
    route: &'a Route,
    admitted: Option<AdmittedInvitee>,
}

fn unbound_refusal() -> (i64, String, Option<Value>) {
    refused(Refusal::new(
        core_people::words::KEY_NOT_BOUND,
        "an unbound key is admitted only for its own invitation's accept",
    ))
}

fn wrong_invitation_refusal() -> (i64, String, Option<Value>) {
    refused(Refusal::new(
        core_people::words::NOT_THE_INVITEE,
        "this connection is admitted only for its own invitation",
    ))
}

type RpcErr = (i64, String, Option<Value>);

enum ParsedInviteeStep {
    Prepare,
    Land(Option<SignedAct>),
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

fn parse_signed_act_field(value: Option<&Value>) -> Result<Option<SignedAct>, RpcErr> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(hex)) => {
            let raw = core_base::hex::decode_vec_any_case(hex)
                .ok_or_else(|| bad_request("signed_act_raw is not hex"))?;
            let act = postcard::from_bytes::<SignedAct>(&raw)
                .map_err(|_| bad_request("signed_act_raw does not decode as a SignedAct"))?;
            Ok(Some(act))
        }
        _ => Err(bad_request("signed_act_raw must be a hex string or null")),
    }
}

fn parse_invitee_step(
    map: &serde_json::Map<String, Value>,
    admitted: &AdmittedInvitee,
) -> Result<ParsedInviteeStep, RpcErr> {
    if let Some(args_inv) = map.get("args").and_then(|a| a.get("invitation")) {
        let same = serde_json::from_value::<InvitationId>(args_inv.clone()).ok()
            == Some(admitted.invitation);
        return Err(if same {
            unbound_refusal()
        } else {
            wrong_invitation_refusal()
        });
    }
    let allowed = ["verb", "step", "invitation", "signed_act_raw"];
    if map.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(bad_request("unknown field in invitee accept request"));
    }
    if let Some(inv_val) = map.get("invitation").filter(|v| !v.is_null()) {
        let inv_id = serde_json::from_value::<InvitationId>(inv_val.clone())
            .map_err(|_| bad_request("invitation is not an InvitationId"))?;
        if inv_id != admitted.invitation {
            return Err(wrong_invitation_refusal());
        }
    }
    match map.get("step").and_then(Value::as_str) {
        Some("prepare") if map.get("signed_act_raw").is_some_and(|v| !v.is_null()) => {
            Err(bad_request("prepare takes no signed_act_raw"))
        }
        Some("prepare") => Ok(ParsedInviteeStep::Prepare),
        Some("land") => Ok(ParsedInviteeStep::Land(parse_signed_act_field(
            map.get("signed_act_raw"),
        )?)),
        _ => Err(bad_request(
            "invitee accept step must be \"prepare\" or \"land\"",
        )),
    }
}

impl DoorHandler for InviteeConnHandler<'_> {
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
        // Every verb and read other than `people.accept_invite` is refused as an unbound key.
        if verb != people::ACCEPT_INVITE {
            return complete(line(Err(unbound_refusal())).into_bytes().into());
        }
        let Some(admitted) = &self.admitted else {
            let closed = refused(Refusal::new(
                core_people::words::INVITATION_CLOSED,
                "the invitation accept has already been submitted on this connection",
            ));
            return complete(Answer::last(line(Err(closed)).into_bytes()));
        };
        match parse_invitee_step(&map, admitted) {
            Ok(ParsedInviteeStep::Prepare) => {
                let prep = InviteePrepare {
                    admitted: admitted.clone(),
                };
                self.route.submit_invitee_prepare(prep, complete)
            }
            Ok(ParsedInviteeStep::Land(signed_act)) => {
                // Take `self.admitted` so at most one land step is ever dispatched on this wire.
                let admitted = self.admitted.take().expect("admitted checked above");
                let land = InviteeLand {
                    admitted,
                    signed_act,
                };
                self.route.submit_invitee_land(land, complete)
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

impl Host {
    /// Answers the invitee's prepare step on the door's main loop.
    pub(super) fn answer_invitee_prepare(&mut self, prep: &InviteePrepare) -> (String, Ends) {
        let snap = self.gate.store_snapshot();
        match verify_or_prepare_invitee(self, &snap, &prep.admitted) {
            Ok(Some(body)) => {
                let raw = postcard::to_allocvec(&body).expect("act body encodes");
                let hex = core_base::hex::encode(&raw);
                (
                    line(Ok(json!({
                        "answer": "prepared",
                        "rooted": true,
                        "act_body_raw": hex,
                    }))),
                    Ends::Nothing,
                )
            }
            Ok(None) => (
                line(Ok(json!({
                    "answer": "prepared",
                    "rooted": false,
                    "act_body_raw": Value::Null,
                }))),
                Ends::Nothing,
            ),
            Err(r) => (line(Err(refused(r))), Ends::Connection),
        }
    }

    /// Answers the invitee's land step on the door's main loop and ends the invitee connection.
    pub(super) fn answer_invitee_land(&mut self, land: &InviteeLand) -> (String, Ends) {
        let times = self.clock.now();
        self.speakers_now();
        let place = core_vault::log::log_place();
        let req = invitee_accept_req(self, &land.admitted, land.signed_act.clone(), place);
        let answer = self.gate.call_asked_at(req, land.admitted.asked, times);
        self.vault_ids.refresh(&self.gate);
        let answer = match answer {
            CallAnswer::Refused { refusal, receipt } => {
                let snap = self.gate.store_snapshot();
                let challenge = self
                    .gate
                    .challenge_for(land.admitted.call, land.admitted.asked);
                let refusal = map_invitee_refusal(self, &snap, &land.admitted, &challenge, refusal);
                CallAnswer::Refused { refusal, receipt }
            }
            other => other,
        };
        let reply =
            line(self.call_answer_with(people::ACCEPT_INVITE, answer, Forms::rpc_result_value));
        (reply, Ends::Connection)
    }
}

#[cfg(test)]
mod tests {
    use core_base::fingerprint::{Id, Purpose};
    use core_people::InvitationId;
    use core_vault::VaultId;
    use host_door_client::invite::{INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, InviteLine};
    use proptest::prelude::*;

    fn chat_safe_address() -> impl Strategy<Value = Option<String>> {
        prop_oneof![
            Just(None),
            "[a-z0-9.-]{1,32}:[1-9][0-9]{0,4}".prop_map(Some),
        ]
    }

    proptest! {
        #[test]
        fn invite_line_round_trips_chat_safe_and_rejects_mutations(
            address in chat_safe_address(),
            rooted in any::<bool>(),
            vault_seed in any::<[u8; 8]>(),
            machine_seed in any::<[u8; 8]>(),
            inv_seed in any::<[u8; 8]>(),
            secret in any::<[u8; 32]>(),
            flip_pos in any::<usize>(),
        ) {
            let vault = rooted.then(|| VaultId(Id::of(Purpose::new("prop.vault"), &[&vault_seed])));
            let machine = Id::of(Purpose::new("prop.machine"), &[&machine_seed]);
            let invitation = InvitationId::of(&[&inv_seed]);
            let line = InviteLine::new(address, vault, machine, invitation, secret);
            let encoded = line.encode();
            prop_assert!(encoded.starts_with(INVITE_LINE_PREFIX));
            prop_assert!(
                encoded
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            );
            let parsed = InviteLine::parse(&encoded).expect("encoded line must parse");
            prop_assert_eq!(parsed, line);

            // Flipping any character in the hex payload breaks the integrity tag or hex check.
            let payload_len = encoded.len() - INVITE_LINE_PREFIX.len();
            let idx = INVITE_LINE_PREFIX.len() + (flip_pos % payload_len);
            let mut mutated = encoded.into_bytes();
            mutated[idx] = if mutated[idx] == b'a' { b'b' } else { b'a' };
            let mutated = String::from_utf8(mutated).unwrap();
            let err = InviteLine::parse(&mutated).expect_err("mutated line must refuse");
            prop_assert_eq!(err.word(), INVITE_LINE_UNREADABLE);
        }

        #[test]
        fn random_text_is_never_read_as_an_invite_line(text in ".*") {
            let parsed = InviteLine::parse(&text);
            prop_assert!(
                parsed.is_err(),
                "random text must not parse as an invite line: {parsed:?}"
            );
            let err = parsed.unwrap_err();
            prop_assert_eq!(err.word(), INVITE_LINE_UNREADABLE);
        }
    }
}
