//! Calls beside the usual ones: for another person, at a narrower place, on a second machine; and the accept of a link.

use super::{Device, Lab, at, decode, done, encode, granted};
use core_base::register::Name;
use core_checkin::{ProofKind, Reply};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach};
use core_gate::HeldId;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::read_held;
use core_gate::commit::commit_at;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::Invited;
use core_gate::open::{plan_of, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd};
use core_grant::fold::Give;
use core_pack_api::ActInput;
use core_rows::memory::Source;
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, RowKey};
use serde::Serialize;

impl Lab {
    /// A call `who` makes for another holder.
    pub fn call_for<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        for_whom: Holder,
        verb: Name,
        args: &T,
    ) -> CallAnswer {
        let frame = self.frame(&verb, encode(args), vault_place());
        let mut req = self.request(verb, frame, vault_place());
        req.for_whom = Some(for_whom);
        self.tell(who, &req)
    }

    /// The Owner's Grant of these powers at `place` alone.
    pub fn give_at(&mut self, holder: Holder, powers: &[Name], place: Place) -> GrantId {
        let powers = powers.iter().cloned().collect();
        let give = Give::new(holder, None, powers, Reach::At(place), GrantKind::Ordinary);
        let receipt = self.owner(GIVE, &give);
        granted(&receipt)
    }

    /// The accept of an invitation by link, with a new device's own proof.
    pub fn join(&mut self, label: &str, invited: &Invited, secret: [u8; 32]) -> Device {
        let device = Device::new(invited.person);
        let (call, t) = (format!("join-{label}"), self.next());
        let joined = accept_on_own_proof(
            &mut self.gate,
            &device.keys,
            &device.key,
            invited.invitation,
            secret,
            &call,
            vault_place(),
            t,
        );
        done(joined.unwrap());
        device
    }

    /// A record of `kind` with this text, kept at `place` by `who`: its key.
    pub fn keep<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        kind: Name,
        text: &str,
        place: Place,
    ) -> RowKey {
        let record = PutRecordInput {
            kind,
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: self.clock.to_le_bytes().to_vec(),
        };
        decode(&done(self.call_at(who, PUT_RECORD, &record, place)).0)
    }

    /// The Owner's yes by hand to the ask of a held act, where the ask wants no key.
    pub fn confirm_by_hand(&mut self, held: HeldId) -> CallAnswer {
        let act = read_held(&self.rows(), &held).unwrap().0;
        let args = AnswerArgs {
            ask: act.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: act.effect,
        };
        self.call_at(super::OWNER, ANSWER, &args, act.place)
    }

    /// Rows as a commit of the host's own puts them, past every verb: a damaged or an older vault.
    pub fn plant(&mut self, batch: Batch) {
        let t = self.next();
        let call = CallId::of(&[b"planted", &t.recording.0.to_le_bytes()]);
        let (owner, end) = (Holder::person(self.owner), ReceiptEnd::Applied);
        let plan = plan_of(call, PUT_RECORD, owner, Origin::Host, end, batch);
        commit_at(&mut self.gate, plan, t).unwrap();
    }

    /// The vault's folder: its store's files.
    pub fn store_folder(&self) -> std::path::PathBuf {
        self.dir.path().join("vault")
    }

    /// This vault and a paired machine hold the same after it.
    pub fn exchange(&mut self, peer: &mut Gate) {
        let t = self.next();
        assert!(exchange_until_quiet(&mut self.gate, peer, t, 8).quiet);
    }
}

/// A call of `device` on another machine's Gate at `ms`, at the vault's own place.
pub fn call_on<T: Serialize>(
    gate: &mut Gate,
    device: &Device,
    verb: Name,
    args: &T,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[b"on another machine", &ms.to_le_bytes()]);
    let args = encode(args);
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    let req = CallReq {
        call,
        verb,
        input: input.encode(),
        presented: device.present(gate, call, at(ms)),
        for_whom: None,
        place: vault_place(),
    };
    gate.call(req, at(ms))
}
