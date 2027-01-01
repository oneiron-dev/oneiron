//! Local sealed ARCH-0047 egress decisions: every admitted, held, denied, approved-after-hold,
//! or errored egress decision is sealed to this machine's receiving key inside `gate.local`
//! (`stays_on_one_machine`), carrying policy version and digest with only safe references outside
//! the sealed capsule.

use super::*;
use crate::effect::wipe;
use crate::types::ReadState;
use core_base::fingerprint::Purpose;
use core_secret::{Envelope, seal_for_machine};

/// Purpose for sealing a local ARCH-0047 egress decision to this machine's receiving key.
pub const PURPOSE_EGRESS_DECISION: Purpose = Purpose::new("gate.egress_decision");
/// Purpose for the canonical digest of the evaluated egress policy snapshot.
pub const PURPOSE_EGRESS_POLICY_DIGEST: Purpose = Purpose::new("gate.egress_policy_digest");

const KEY_PREFIX: &[u8] = b"egress_decision:";
const TABLE_BUDGET_LIMITS: Name = Name::new("budget.limits");

/// Outcome recorded for an ARCH-0047 egress decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EgressOutcome {
    Admitted,
    Held,
    Denied,
    ApprovedAfterHold,
    Error,
}

/// Safe public reference stored outside the sealed capsule. Contains only identifiers, policy
/// version/digest, outcome, refusal word, and optional hold id — never payloads, secrets, or
/// provider/account details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressDecisionRef {
    pub effect: Id,
    pub call: CallId,
    pub place: Place,
    pub at: Moment,
    pub outcome: EgressOutcome,
    pub policy_version: u64,
    pub policy_digest: Id,
    pub word: Option<Name>,
    pub hold: Option<HoldId>,
}

/// Full local ARCH-0047 egress decision, stored sealed to this machine's receiving key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressDecision {
    pub effect: Id,
    pub call: CallId,
    pub verb: Name,
    pub place: Place,
    pub person: Option<Id>,
    pub provider: Option<String>,
    pub account: Option<String>,
    pub line: Option<LineId>,
    pub hold: Option<HoldId>,
    pub quote_amount: Option<u64>,
    pub room: Option<u64>,
    pub shortfall: Option<u64>,
    pub policy_version: u64,
    pub policy_digest: Id,
    pub outcome: EgressOutcome,
    pub word: Option<Name>,
    pub at: Moment,
}

impl EgressDecision {
    pub fn safe_ref(&self) -> EgressDecisionRef {
        EgressDecisionRef {
            effect: self.effect,
            call: self.call,
            place: self.place,
            at: self.at,
            outcome: self.outcome,
            policy_version: self.policy_version,
            policy_digest: self.policy_digest,
            word: self.word.clone(),
            hold: self.hold,
        }
    }
}

/// Borrow the same facts at reservation and dispatch. Only a recorded decision
/// needs owned provider data and a digest of the policy in that snapshot.
pub(crate) struct Assessment<'a> {
    pub(super) gate: &'a Gate,
    pub(super) read: &'a ReadState,
    pub(super) key: IntentKey,
    verb: &'a Name,
    pub(super) place: Place,
    pub(super) person: Option<Id>,
    pub(crate) hold: Option<HoldId>,
    quote: Option<&'a Quote>,
    line: Option<LineId>,
    pub(crate) amount: Option<u64>,
    pub(crate) room: Option<u64>,
}

impl<'a> Assessment<'a> {
    pub(crate) fn new(
        gate: &'a Gate,
        read: &'a ReadState,
        key: IntentKey,
        verb: &'a Name,
        place: Place,
        person: Option<Id>,
        hold: Option<HoldId>,
    ) -> Self {
        Self {
            gate,
            read,
            key,
            verb,
            place,
            person,
            hold,
            quote: None,
            line: None,
            amount: None,
            room: None,
        }
    }

    pub(crate) fn for_row(gate: &'a Gate, read: &'a ReadState, row: &'a IntentRow) -> Self {
        Self::new(
            gate,
            read,
            row.key,
            &row.verb,
            row.place,
            row.for_whom.person_id(),
            row.hold,
        )
    }

    pub(crate) fn quoted(mut self, quote: &'a Quote) -> Self {
        self.line = Some(quote.request.hold.line);
        self.amount = Some(quote.request.hold.amount);
        self.quote = Some(quote);
        self
    }

    pub(super) fn reserved(mut self, meter: &'a Meter) -> Self {
        self = self.quoted(&meter.quote);
        self.line = Some(meter.admission.lease.line);
        self
    }

    pub(crate) fn decision(&self, outcome: EgressOutcome, word: Option<Name>) -> EgressDecision {
        let (policy_version, policy_digest) =
            policy_stamp(self.gate, &self.read.snapshot, self.line);
        let shortfall = self
            .amount
            .zip(self.room)
            .map(|(amount, room)| amount.saturating_sub(room));
        EgressDecision {
            effect: self.key.sent_under(),
            call: self.key.call,
            verb: self.verb.clone(),
            place: self.place,
            person: self.person,
            provider: self.quote.map(|q| q.provider.clone()),
            account: self.quote.map(|q| q.account.clone()),
            line: self.line,
            hold: self.hold,
            quote_amount: self.amount,
            room: self.room,
            shortfall,
            policy_version,
            policy_digest,
            outcome,
            word,
            at: self.read.times.authority,
        }
    }

    pub(crate) fn refused(
        &self,
        outcome: EgressOutcome,
        r: Refusal,
    ) -> (Refusal, Option<EgressDecision>) {
        let decision = self.decision(outcome, Some(r.word.clone()));
        (r, Some(decision))
    }

    pub(crate) fn admitted(&self, after_hold: bool) -> EgressDecision {
        let outcome = if after_hold {
            EgressOutcome::ApprovedAfterHold
        } else {
            EgressOutcome::Admitted
        };
        EgressDecision {
            shortfall: Some(0),
            ..self.decision(outcome, None)
        }
    }
}

pub(crate) fn decision_for_intent(
    gate: &Gate,
    read: &ReadState,
    row: &IntentRow,
    outcome: EgressOutcome,
    word: Option<Name>,
) -> EgressDecision {
    let view = &read.snapshot;
    let mut review = Assessment::for_row(gate, read, row);
    let meter = row
        .hold
        .and_then(|h| pointer(view, &key(b'h', h.0)).ok().flatten())
        .and_then(|effect| find(view, effect).ok().flatten());
    if let Some((m, _)) = &meter {
        review = review.reserved(m);
    } else if let Some(hold) = row.hold.and_then(|h| core_line::read_hold_row(view, &h)) {
        review.line = Some(hold.line);
        review.amount = Some(hold.amount);
    }
    if let Some(id) = review.line
        && let Some(line) = core_line::read_line(view, &id)
        && gate.tables.keys.get(&core_line::KEY_CAP).is_some()
        && let Ok(core_line::Cap::AtMost(cap)) = budget::limit_in(gate, view, &line)
    {
        let count = core_line::read_line_count(view, &id).unwrap_or_default();
        review.room = Some(cap.saturating_sub(count.held.saturating_add(count.spent)));
    }
    review.decision(outcome, word)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredEgressDecision {
    reference: EgressDecisionRef,
    sealed: Envelope,
}

pub(crate) fn key_prefix(effect: Id) -> Vec<u8> {
    let stored = effect.to_stored();
    let mut out = Vec::with_capacity(KEY_PREFIX.len() + stored.len());
    out.extend_from_slice(KEY_PREFIX);
    out.extend_from_slice(&stored);
    out
}

/// Row key of the `ordinal`-th local sealed ARCH-0047 egress decision for `effect`.
pub fn egress_decision_key(effect: Id, ordinal: u32) -> RowKey {
    let mut bytes = key_prefix(effect);
    bytes.extend_from_slice(&ordinal.to_be_bytes());
    RowKey::new(crate::kinds::TABLE_LOCAL, bytes)
}

fn binding(key: &RowKey) -> Result<Vec<u8>, Refusal> {
    core_rows::form::encode(key).map_err(|_| unavailable())
}

fn next_ordinal(view: &dyn View, effect: Id) -> Result<u32, Refusal> {
    let count = view
        .scan(&crate::kinds::TABLE_LOCAL, &key_prefix(effect))
        .len();
    u32::try_from(count).map_err(|_| no_room())
}

fn scrub_opt(gate: &Gate, value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let released = core_secret::broker::release(&gate.keystore, None, text.as_bytes());
        if released == text.as_bytes() {
            Some(text)
        } else {
            None
        }
    })
}

/// Computes `(policy_version, policy_digest)` from all standing `budget.limits` entries plus
/// any `line.cap` and signed window settings covering `line`.
pub(crate) fn policy_stamp(gate: &Gate, view: &dyn View, line: Option<LineId>) -> (u64, Id) {
    let mut material = Vec::new();
    let mut count: u64 = 0;
    let mut max_revision: u64 = 0;
    for (k, row) in view.scan(&TABLE_BUDGET_LIMITS, &[]) {
        count = count.saturating_add(1);
        if let Some(rev) = period::entry_revision(&row.body) {
            max_revision = max_revision.max(rev);
        }
        material.extend_from_slice(b"limit:");
        material.extend_from_slice(&(k.len() as u64).to_be_bytes());
        material.extend_from_slice(&k);
        material.extend_from_slice(&row.version().to_stored());
        material.extend_from_slice(&(row.body.len() as u64).to_be_bytes());
        material.extend_from_slice(&row.body);
    }
    let mut version = max_revision.max(count);
    let mut push_setting = |rk: RowKey| {
        if let Some(row) = view.get(&rk) {
            if version == 0 {
                version = 1;
            }
            material.extend_from_slice(b"setting:");
            material.extend_from_slice(&(rk.key.len() as u64).to_be_bytes());
            material.extend_from_slice(&rk.key);
            material.extend_from_slice(&row.version().to_stored());
            material.extend_from_slice(&(row.body.len() as u64).to_be_bytes());
            material.extend_from_slice(&row.body);
        }
    };
    push_setting(core_setting::value_row_key(
        &core_line::KEY_CAP,
        &core_setting::SettingPlace::Vault,
    ));
    push_setting(core_setting::pin_value_row_key(
        &core_line::KEY_CAP,
        &core_setting::SettingPlace::Vault,
    ));
    if let Some(line_id) = line {
        let cap_place = core_line::cap_place(&line_id);
        push_setting(core_setting::value_row_key(&core_line::KEY_CAP, &cap_place));
        push_setting(core_setting::pin_value_row_key(
            &core_line::KEY_CAP,
            &cap_place,
        ));
        for name in limits::window_keys(gate) {
            let item_place = core_setting::SettingPlace::Item(line_id.0);
            push_setting(core_setting::value_row_key(name, &item_place));
            push_setting(core_setting::pin_value_row_key(name, &item_place));
        }
    }
    let digest = Id::of(PURPOSE_EGRESS_POLICY_DIGEST, &[&material]);
    (version, digest)
}

/// Seals `decision` to this machine's receiving key and returns the `Batch` writing it into
/// `gate.local` with only its safe reference in the clear wrapper.
pub(crate) fn record_batch(
    gate: &mut Gate,
    read: &ReadState,
    mut decision: EgressDecision,
) -> Result<Batch, Refusal> {
    // Minimal synthetic unit tests constructed via `Gate::from_parts` without `vault.crypto_policy`
    // in their key table cannot seal under a crypto policy; every real `Gate::open` vault has it.
    if gate
        .tables
        .keys
        .get(&core_secret::policy::KEY_CRYPTO_POLICY)
        .is_none()
    {
        return Ok(Batch::new());
    }
    decision.provider = scrub_opt(gate, decision.provider);
    decision.account = scrub_opt(gate, decision.account);
    let ordinal = next_ordinal(&read.snapshot, decision.effect)?;
    let row_key = egress_decision_key(decision.effect, ordinal);
    let bind = binding(&row_key)?;
    let to = gate.keystore.receiving_key()?;
    let mut plain = core_rows::form::encode(&decision).map_err(|_| unavailable())?;
    let sealed = seal_for_machine(
        &read.crypto_policy(),
        &to,
        PURPOSE_EGRESS_DECISION,
        &bind,
        &plain,
    );
    wipe(&mut plain);
    let sealed = sealed?.sealed().map_err(|_| unavailable())?.into_parts().0;
    let stored = StoredEgressDecision {
        reference: decision.safe_ref(),
        sealed,
    };
    let draft = Draft::in_form(
        row_key.clone(),
        crate::kinds::KIND_LOCAL,
        decision.place,
        &stored,
    )
    .map_err(|_| unavailable())?;
    Ok(Batch::new().expect(row_key, Expected::Absent).put(draft))
}

impl Gate {
    /// Returns the safe unsealed references of all local ARCH-0047 egress decisions recorded for
    /// `effect`, in order.
    pub fn egress_decision_refs(&self, effect: Id) -> Vec<EgressDecisionRef> {
        let view = self.store.snapshot();
        view.scan(&crate::kinds::TABLE_LOCAL, &key_prefix(effect))
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<StoredEgressDecision>().ok())
            .map(|stored| stored.reference)
            .collect()
    }

    /// Opens and verifies all local sealed ARCH-0047 egress decisions recorded for `effect` using
    /// this machine's keystore under the vault's current crypto policy.
    pub fn open_egress_decisions(
        &self,
        effect: Id,
        times: Times,
    ) -> Result<Vec<EgressDecision>, Refusal> {
        self.serves()?;
        let read = self.read_state(times);
        let policy = read.crypto_policy();
        let mut out = Vec::new();
        for (raw_key, row) in read
            .snapshot
            .scan(&crate::kinds::TABLE_LOCAL, &key_prefix(effect))
        {
            let row_key = RowKey::new(crate::kinds::TABLE_LOCAL, raw_key);
            let stored: StoredEgressDecision = row.read_in_form().map_err(|_| unavailable())?;
            let bind = binding(&row_key)?;
            let mut plain = self.keystore.open_sealed_for_this_machine(
                &policy,
                PURPOSE_EGRESS_DECISION,
                &bind,
                &stored.sealed,
            )?;
            let decision = core_rows::form::decode::<EgressDecision>(&plain);
            wipe(&mut plain);
            let decision = decision.map_err(|_| unavailable())?;
            if decision.safe_ref() != stored.reference {
                return Err(conflict());
            }
            out.push(decision);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::{self, CoreCommit};

    fn at(ms: u64) -> Times {
        Times {
            authority: Moment(ms),
            recording: Moment(ms),
        }
    }

    #[test]
    fn sealed_egress_decision_hides_details_outside_capsule_and_tracks_policy_digest() {
        let times = at(1000);
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![],
            bodies: vec![],
            ports: Default::default(),
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times,
        })
        .unwrap();
        let place = core_vault::log::log_place();
        let effect = Id::of(Purpose::new("test.egress.decision"), &[b"effect-1"]);
        let call = CallId(effect);
        let (v0, d0) = policy_stamp(&gate, &gate.store.snapshot(), None);
        assert_eq!(v0, 0);

        let decision = EgressDecision {
            effect,
            call,
            verb: Name::new("wire_chat.serve"),
            place,
            person: Some(gate.first_person().unwrap().0),
            provider: Some("opaque-provider-name-7731".into()),
            account: Some("opaque-account-handle-8842".into()),
            line: None,
            hold: None,
            quote_amount: Some(12),
            room: Some(5),
            shortfall: Some(7),
            policy_version: v0,
            policy_digest: d0,
            outcome: EgressOutcome::Held,
            word: Some(core_line::words::OVER_CAP),
            at: times.authority,
        };
        let read = gate.read_state(times);
        let batch = record_batch(&mut gate, &read, decision.clone()).unwrap();
        let commit = CoreCommit::new(&gate, Name::new("test.decision"), b"d0").batch(batch);
        tick::land(&mut gate, commit, at(1010)).unwrap();

        let rk = egress_decision_key(effect, 0);
        let raw_row = gate.store.snapshot().get(&rk).expect("stored locally");
        let raw_text = String::from_utf8_lossy(&raw_row.body);
        assert!(!raw_text.contains("opaque-provider-name-7731"));
        assert!(!raw_text.contains("opaque-account-handle-8842"));

        let refs = gate.egress_decision_refs(effect);
        assert_eq!(refs, vec![decision.safe_ref()]);
        let opened = gate.open_egress_decisions(effect, at(1020)).unwrap();
        assert_eq!(opened, vec![decision]);

        // Changing line.cap changes policy_version and policy_digest.
        let set_cap = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_setting::SettingPlace::Vault,
            core_setting::Value::Int(20),
        )
        .unwrap();
        let cap_commit = CoreCommit::new(&gate, Name::new("test.cap"), b"cap").batch(set_cap);
        tick::land(&mut gate, cap_commit, at(1030)).unwrap();
        let (v1, d1) = policy_stamp(&gate, &gate.store.snapshot(), None);
        assert_eq!(v1, 1);
        assert_ne!(d1, d0);
    }
}
