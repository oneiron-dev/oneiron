//! The invitee's own accept in two steps (People's second pass, "the calls the Gate must make" 2
//! to 5; ARCH-0043's `bind/prepare` and `bind/land`). The Gate does not hold the invitee's new key,
//! so their own device signs the act that admits them and binds that key.
//!
//! - Prepare ([`Gate::prepare_invitee_accept`]): the host sends the request of
//!   `people.accept_invite` with `signed: None`; the Gate proves the invitee as the call does (the
//!   same challenge for the call's id, People's `prove_invitee`) and answers the body to sign:
//!   People's draft of `people.invitee_accepted` framed as the new key's FIRST act (number 1, the
//!   heads of the log, the authority moment). Nothing is written.
//! - Land: the host calls `people.accept_invite` (`Gate::call`) with the signed act in `signed`;
//!   the Gate proves the invitee again, People's `accept_by_invitee` checks that the act is this
//!   invitee's accept of this invitation, and the act's one commit appends it as it is, folds it,
//!   and writes the closed invitation and the person's row (`call::hands`, `Step::AcceptInvite`).
//!
//! With no root there is no signed act: the host lands at once with `signed: None` and the accept
//! is rows (People's call 7).

use crate::Gate;
use crate::core_body::part_b::{self, people};
use crate::judge;
use crate::types::{CallReq, Origin, Times};
use core_base::register::Refusal;
use core_vault::ActBody;

impl Gate {
    /// The body of the invitee's accept for their own device to sign (the prepare step). `req` is
    /// the request the land step will send, with `signed: None`; its proof is the invitee's key
    /// over `core_people::invitee::invitee_message(&self.challenge_for(req.call, times), ..)`.
    // TRIAL[gate-a2-2]: the fixed `CallAnswer` has no answer "sign this first" and the Gate keeps no state between a host's two steps; built: a second door beside `call` that proves and drafts and writes nothing; the land is an ordinary `call` whose input carries the signed act.
    pub fn prepare_invitee_accept(&self, req: &CallReq, times: Times) -> Result<ActBody, Refusal> {
        if req.verb != people::ACCEPT_INVITE {
            return Err(Refusal::new(
                crate::words::NO_SUCH_VERB,
                format!("only {} has a prepare step", people::ACCEPT_INVITE),
            ));
        }
        let read = self.read_state(times);
        let vault = read.folded.vault.vault().ok_or_else(|| {
            Refusal::new(
                part_b::words::NEEDS_ROOT,
                "a vault with no root takes no signed act; the accept lands as rows at once",
            )
        })?;
        let challenge = self.challenge_for(req.call, times);
        let actor = judge::prove_actor(&read, req, &Origin::Host, &challenge)?;
        let proved = judge::invitee_of(&actor).ok_or_else(|| {
            Refusal::new(
                core_people::words::KEY_NOT_BOUND,
                "the caller is not an invitee proved by this invitation",
            )
        })?;
        let a: people::AcceptArgs = part_b::args(&req.verb, &req.input)?;
        let people::AcceptWith::Key { class, .. } = a.with else {
            return Err(Refusal::new(
                core_people::words::KEY_NOT_BOUND,
                "only an accept with a key of the invitee's own has a prepare step",
            ));
        };
        let draft =
            core_people::invitee::invitee_accept_draft(&read.snapshot, &proved, a.secret, class)?;
        let mut heads = core_vault::log::heads(&read.snapshot);
        heads.sort();
        Ok(draft.body(Some(vault), proved.key, 1, heads, times.authority))
    }
}

opened! {
/// What an invitee's host does, for the tests: the request of `people.accept_invite` proved by
/// the device's key (over the challenge and the invitation), then in a rooted vault the prepare
/// step, the device's signature of the body as its key's first act, and the land; with no root the
/// land at once.
#[cfg(any(test, feature = "opened_for_its_tests"))]
#[allow(clippy::too_many_arguments)]
pub fn accept_on_own_proof(
    gate: &mut Gate,
    keys: &core_secret::Keystore,
    key: &core_secret::KeyHandle,
    invitation: core_people::InvitationId,
    secret: [u8; 32],
    name: &str,
    place: core_rows::scope::Place,
    times: Times,
) -> Result<crate::types::CallAnswer, Refusal> {
    let call = crate::types::CallId::of(&[name.as_bytes()]);
    let request = |gate: &Gate, signed: Option<core_vault::SignedAct>| {
        let message = core_people::invitee::invitee_message(&gate.challenge_for(call, times), &invitation);
        let presented = core_people::Presented::Key {
            key: keys.public(key).expect("the device's key"),
            signature: keys.sign(key, core_people::invitee::PURPOSE_INVITEE_PROOF, &message).expect("the device's key signs"),
        };
        let args = people::AcceptArgs { invitation, secret, with: people::AcceptWith::Key { class: core_people::acts::KeyClass::Device, signed } };
        let from_input = gate.tables.verbs.get(&people::ACCEPT_INVITE).is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input);
        let input = core_pack_api::ActInput { place: from_input.then_some(place), args: postcard::to_allocvec(&args).expect("encodes"), ..core_pack_api::ActInput::default() }.encode();
        CallReq { call, verb: people::ACCEPT_INVITE, input, presented, for_whom: None, place }
    };
    let signed = if gate.folded.rooted {
        let body = gate.prepare_invitee_accept(&request(gate, None), times)?;
        Some(core_vault::SignedAct::sign(body, keys, key).expect("the device signs its own accept"))
    } else {
        None
    };
    let req = request(gate, signed);
    Ok(gate.call(req, times))
}
}
