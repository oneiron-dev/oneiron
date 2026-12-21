//! Opening request, safe preview, and deterministic answer binding (`checkin.request_opening`).
//!
//! Mandatory design rulings (`TO-THE-OPERATOR-20261219-0015`):
//! - `ApproveAlways` grants only `setting.key.<key>` to the single requester (`grant.give`);
//!   it never sets the Setting key `true`.
//! - Reads keep today's answer (no `gate.opening_required` and no ask by reading).
//! - `ApproveOnce` is offered only for an attached write (`target: Some(_)`); key-only requests
//!   (`target: None`) offer `ApproveAlways` and `Deny` only.

use crate::judge::ProvedActor;
use crate::types::{CallId, Origin};
use core_base::fingerprint::{Fingerprinter, Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::AskId;
use core_grant::Reach;
use core_pack_api::{ActInput, Audience, Recipient};
use core_people::acts::KeyClass;
use core_people::{PersonId, PersonKind, Proved, Strength};
use core_rows::scope::{Axis, Place};
use core_rows::store::RowKey;
use core_vault::VaultId;
use serde::{Deserialize, Serialize};

/// The verb name under which callers request an opening ask.
pub const REQUEST_OPENING: Name = Name::new("checkin.request_opening");

/// Fingerprint purpose for deterministic opening answer call names.
pub const PURPOSE_OPENING_ANSWER: Purpose = Purpose::new("gate.opening_answer");

/// Fingerprint purpose for digesting an attached target's frozen `ActInput` frame in previews.
pub const PURPOSE_OPENING_FRAME: Purpose = Purpose::new("gate.opening_frame");

/// Domain prefix for deterministic opening answer call names.
const CALL_NAME_PREFIX: &str = "checkin.opening.answer.v1:";

/// Format version tag bound inside the canonical answer digest.
const BINDING_FORMAT_VERSION: u64 = 1;

/// Fixed engine-owned warning for key-only opening requests (`target: None`).
/// Never interpolated with caller data.
pub const ENGINE_WARNING_KEY_ONLY: &str = concat!(
    "Always opens every verb under this key to the requester, at the place shown, ",
    "until you end it. The requester's note is not checked.",
);

/// Fixed engine-owned warning for opening requests with an attached act (`target: Some(_)`).
/// Never interpolated with caller data.
pub const ENGINE_WARNING_WITH_ACT: &str = concat!(
    "Once permits only the action shown. Always opens every verb under this key to ",
    "the requester, at the place shown, until you end it. The requester's note is not checked.",
);

/// Fixed engine-owned warning alias kept for existing callers (with-act text).
pub const ENGINE_WARNING: &str = ENGINE_WARNING_WITH_ACT;

/// Selects the fixed engine-owned warning text for an opening preview.
pub fn engine_warning(has_target: bool) -> &'static str {
    if has_target {
        ENGINE_WARNING_WITH_ACT
    } else {
        ENGINE_WARNING_KEY_ONLY
    }
}

/// Fixed engine-owned description of `ApproveAlways` Grant terms. Never interpolated with caller data.
pub const GRANT_TERMS_SUMMARY: &str = concat!(
    "ApproveAlways executes grant.give naming this Setting key for the requester alone; ",
    "it never sets the Setting key true."
);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningRequest {
    pub key: Name,
    pub requester_reason: String,
    pub target: Option<OpeningTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningTarget {
    pub verb: Name,
    pub frame: Vec<u8>, // exact core_pack_api::ActInput encoding
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningSource {
    Direct,
    Program { outer: CallId },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningChoice {
    ApproveOnce,
    ApproveAlways,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningBinding {
    pub vault: Option<VaultId>,
    pub machine: Id,
    pub ask: AskId,
    pub owner: PersonId,
    pub owner_kind: PersonKind,
    pub requester: PersonId,
    pub fork: Option<Id>,
    pub place: Place,
    pub reach: Reach,
    pub source: OpeningSource,
    pub proposal: CallId,
    pub request: OpeningRequest,
    pub effect: Option<Id>,
    pub named: Vec<(RowKey, Id)>,
}

/// One offered answer option in an [`OpeningPreview`], pairing its choice and permitted proof
/// with the exact deterministic answer call name bound to this ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedAnswer {
    pub choice: OpeningChoice,
    pub proof: core_checkin::ProofKind,
    pub call_name: String,
    pub call_id: CallId,
}

/// Exact proposed Grant terms for `ApproveAlways`: a `grant.give` naming `key` for `grantee`
/// alone at `reach`. Never sets the Setting key `true`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedGrantTerms {
    pub grantee: PersonId,
    pub key: Name,
    pub power: Option<Name>,
    pub reach: Reach,
    pub sets_setting_true: bool,
    pub summary: String,
}

/// Safe, typed projection of an attached target act, carrying action and non-secret operands
/// without dumping raw argument bytes, key material, or target row content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenActProjection {
    pub verb: Name,
    pub place: Place,
    pub frame_place: Option<Place>,
    pub audience: Vec<Audience>,
    pub payer: Option<Id>,
    pub amount: Option<u64>,
    pub recipients: Vec<Recipient>,
    pub binds: Vec<RowKey>,
    pub named: Vec<(RowKey, Id)>,
    pub effect: Option<Id>,
    pub args_len: u64,
    pub frame_digest: Id,
}

/// Safe, structured preview shown to the Owner for an opening ask.
///
/// `requester_reason` is preserved verbatim as clearly attributed data and is never interpolated
/// into `warning`, `grant_terms`, `target`, or `choices`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningPreview {
    pub ask: AskId,
    pub owner: PersonId,
    pub requester: PersonId,
    pub key: Name,
    pub reach: Reach,
    pub place: Place,
    pub source: OpeningSource,
    pub target: Option<FrozenActProjection>,
    pub requester_reason: String,
    pub warning: String,
    pub grant_terms: ProposedGrantTerms,
    pub choices: Vec<OfferedAnswer>,
}

/// Canonicalizes `Reach::At(log_place())` to `Reach::Vault`.
pub fn normalize_reach(reach: Reach) -> Reach {
    match reach {
        Reach::At(place) if place == core_vault::log::log_place() => Reach::Vault,
        other => other,
    }
}

/// Decodes and validates an exact `core_pack_api::ActInput` frame with no trailing or
/// non-canonical bytes.
fn decode_target_frame(frame_bytes: &[u8]) -> Result<ActInput, Refusal> {
    let invalid = |why: &str| Refusal::new(crate::words::INPUT_UNREADABLE, why);
    let (frame, rest) = postcard::take_from_bytes::<ActInput>(frame_bytes)
        .map_err(|_| invalid("the opening target frame does not decode as ActInput"))?;
    if !rest.is_empty() || frame.encode() != frame_bytes {
        return Err(invalid(
            "the opening target frame is not an exact canonical ActInput encoding",
        ));
    }
    Ok(frame)
}

fn canonical_named(named: &[(RowKey, Id)]) -> Vec<(RowKey, Id)> {
    let mut out = named.to_vec();
    out.sort_by(|(ka, va), (kb, vb)| {
        ka.table
            .as_str()
            .cmp(kb.table.as_str())
            .then_with(|| ka.key.cmp(&kb.key))
            .then_with(|| va.cmp(vb))
    });
    out
}

fn encode_axis(fp: &mut Fingerprinter, axis: &Axis) {
    match axis {
        Axis::Whole => {
            fp.part(&[0]);
        }
        Axis::One(id) => {
            fp.part(&[1]);
            fp.part(&id.to_stored());
        }
    }
}

fn encode_place(fp: &mut Fingerprinter, place: &Place) {
    fp.part(&place.world.to_stored());
    encode_axis(fp, &place.facet);
    encode_axis(fp, &place.relationship);
    encode_axis(fp, &place.project);
}

fn encode_reach(fp: &mut Fingerprinter, reach: Reach) {
    match normalize_reach(reach) {
        Reach::Vault => {
            fp.part(&[0]);
        }
        Reach::At(place) => {
            fp.part(&[1]);
            encode_place(fp, &place);
        }
    }
}

fn encode_source(fp: &mut Fingerprinter, source: &OpeningSource) {
    match source {
        OpeningSource::Direct => {
            fp.part(&[0]);
        }
        OpeningSource::Program { outer } => {
            fp.part(&[1]);
            fp.part(&outer.0.to_stored());
        }
    }
}

fn encode_optional_id(fp: &mut Fingerprinter, value: Option<Id>) {
    fp.flag(value.is_some());
    if let Some(id) = value {
        fp.part(&id.to_stored());
    }
}

fn encode_target(fp: &mut Fingerprinter, target: Option<&OpeningTarget>) {
    fp.flag(target.is_some());
    if let Some(target) = target {
        fp.part(target.verb.as_str().as_bytes());
        fp.part(&target.frame);
    }
}

fn encode_named(fp: &mut Fingerprinter, named: &[(RowKey, Id)]) {
    let sorted = canonical_named(named);
    fp.u64(sorted.len() as u64);
    for (row_key, version) in sorted {
        fp.part(row_key.table.as_str().as_bytes());
        fp.part(&row_key.key);
        fp.part(&version.to_stored());
    }
}

fn encode_terms(fp: &mut Fingerprinter, key: &Name, has_target: bool) {
    fp.part(engine_warning(has_target).as_bytes());
    fp.part(GRANT_TERMS_SUMMARY.as_bytes());
    fp.flag(false);
    let power = core_grant::judge::setting_key_power(key);
    fp.flag(power.is_some());
    if let Some(power) = power {
        fp.part(power.as_str().as_bytes());
    }
}

fn encode_choice(fp: &mut Fingerprinter, choice: OpeningChoice) {
    let tag: &[u8] = match choice {
        OpeningChoice::ApproveOnce => b"approve_once",
        OpeningChoice::ApproveAlways => b"approve_always",
        OpeningChoice::Deny => b"deny",
    };
    fp.part(tag);
}

fn encode_proof(fp: &mut Fingerprinter, proof: core_checkin::ProofKind) {
    let tag: &[u8] = match proof {
        core_checkin::ProofKind::ConfirmByHand => b"confirm_by_hand",
        core_checkin::ProofKind::HolderKey => b"holder_key",
        core_checkin::ProofKind::Quorum => b"quorum",
        core_checkin::ProofKind::DelayWindow => b"delay_window",
        core_checkin::ProofKind::ModelJudgement => b"model_judgement",
        core_checkin::ProofKind::FreshLogin => b"fresh_login",
    };
    fp.part(tag);
}

fn offered_choices(has_target: bool) -> &'static [OpeningChoice] {
    if has_target {
        &[
            OpeningChoice::ApproveOnce,
            OpeningChoice::ApproveAlways,
            OpeningChoice::Deny,
        ]
    } else {
        &[OpeningChoice::ApproveAlways, OpeningChoice::Deny]
    }
}

fn offered_proofs(owner_kind: PersonKind) -> &'static [core_checkin::ProofKind] {
    match owner_kind {
        PersonKind::Human => &[
            core_checkin::ProofKind::ConfirmByHand,
            core_checkin::ProofKind::HolderKey,
        ],
        PersonKind::Agent => &[core_checkin::ProofKind::HolderKey],
    }
}

/// Direct caller calls through `Gate::call` arrive with `Origin::Host`, the only direct caller
/// origin in `crate::types::Origin` (see `types.rs` and `judge::prove_actor`). Every nested,
/// resumed, job, outcome, work, first-commit, and rooting origin is rejected.
fn check_origin(origin: &Origin) -> Result<(), Refusal> {
    if matches!(origin, Origin::Host) {
        return Ok(());
    }
    Err(Refusal::new(
        core_checkin::words::OWNER_ONLY,
        "an opening answer requires a direct caller origin",
    ))
}

fn check_actor(owner: PersonId, actor: &ProvedActor) -> Result<&Proved, Refusal> {
    let ProvedActor::Person(proved) = actor else {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "an opening answer requires the direct Owner person, not a machine, pack, or carried call",
        ));
    };
    if proved.person != owner {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "only the named Owner may answer this opening ask",
        ));
    }
    Ok(proved)
}

fn check_choice(has_target: bool, choice: OpeningChoice) -> Result<(), Refusal> {
    if choice == OpeningChoice::ApproveOnce && !has_target {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "ApproveOnce is offered only for an attached write, never for a key-only request",
        ));
    }
    Ok(())
}

fn check_proof_kind(owner_kind: PersonKind, proof: core_checkin::ProofKind) -> Result<(), Refusal> {
    if proof == core_checkin::ProofKind::ModelJudgement {
        return Err(Refusal::new(
            core_checkin::words::MODEL_IS_NO_PROOF,
            "a model's judgement is never proof of an opening answer",
        ));
    }
    if !offered_proofs(owner_kind).contains(&proof) {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "this Owner kind does not accept that proof kind for an opening answer",
        ));
    }
    Ok(())
}

fn check_holder_key_evidence(
    proof: core_checkin::ProofKind,
    proved: &Proved,
) -> Result<(), Refusal> {
    if proof != core_checkin::ProofKind::HolderKey {
        return Ok(());
    }
    let has_real_key = matches!(
        proved.kind,
        core_people::ProofKind::Key {
            class: KeyClass::Device | KeyClass::RecoveryRoot,
            ..
        }
    );
    let strong_enough = proved.strength >= Strength::Key && proved.how().more_than_a_sign_in();
    if !has_real_key || !strong_enough {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "HolderKey requires real People key signature evidence, never a sign-in vouch or limited key",
        ));
    }
    Ok(())
}

fn check_call_id(
    binding: &OpeningBinding,
    call: CallId,
    choice: OpeningChoice,
    proof: core_checkin::ProofKind,
) -> Result<(), Refusal> {
    if call == binding.proposal {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the opening proposal call id cannot serve as an answer call id",
        ));
    }
    if matches!(binding.source, OpeningSource::Program { outer } if call == outer) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a signed program start call id cannot serve as an opening answer",
        ));
    }
    let expected = CallId::of(&[binding.call_name(choice, proof).as_bytes()]);
    if call != expected {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the answer call id does not match this opening ask, choice, and proof",
        ));
    }
    Ok(())
}

fn project_target(
    binding: &OpeningBinding,
    target: &OpeningTarget,
) -> Result<FrozenActProjection, Refusal> {
    let frame = decode_target_frame(&target.frame)?;
    Ok(FrozenActProjection {
        verb: target.verb.clone(),
        place: binding.place,
        frame_place: frame.place,
        audience: frame.audience,
        payer: frame.payer,
        amount: frame.amount,
        recipients: frame.recipients,
        binds: frame.binds,
        named: canonical_named(&binding.named),
        effect: binding.effect,
        args_len: frame.args.len() as u64,
        frame_digest: Id::of(PURPOSE_OPENING_FRAME, &[&target.frame]),
    })
}

impl OpeningBinding {
    /// Computes the deterministic, domain-tagged answer call name binding every coordinate of
    /// this opening ask, its fixed engine warning and Grant terms, the choice, and the proof kind.
    pub fn call_name(&self, choice: OpeningChoice, proof: core_checkin::ProofKind) -> String {
        let mut fp = Fingerprinter::new(PURPOSE_OPENING_ANSWER);
        fp.u64(BINDING_FORMAT_VERSION);
        encode_optional_id(&mut fp, self.vault.map(|v| v.0));
        fp.part(&self.machine.to_stored());
        fp.part(&self.ask.0.to_stored());
        fp.part(&self.owner.0.to_stored());
        fp.part(&[match self.owner_kind {
            PersonKind::Human => 1,
            PersonKind::Agent => 2,
        }]);
        fp.part(&self.requester.0.to_stored());
        encode_optional_id(&mut fp, self.fork);
        fp.part(self.request.key.as_str().as_bytes());
        encode_reach(&mut fp, self.reach);
        encode_place(&mut fp, &self.place);
        encode_source(&mut fp, &self.source);
        fp.part(&self.proposal.0.to_stored());
        fp.part(self.request.requester_reason.as_bytes());
        encode_target(&mut fp, self.request.target.as_ref());
        encode_optional_id(&mut fp, self.effect);
        encode_named(&mut fp, &self.named);
        encode_terms(&mut fp, &self.request.key, self.request.target.is_some());
        encode_choice(&mut fp, choice);
        encode_proof(&mut fp, proof);
        format!("{CALL_NAME_PREFIX}{}", fp.finish().to_hex())
    }

    /// Builds a safe, structured preview of this opening ask for the Owner.
    ///
    /// Rejects attached targets whose `frame` does not decode as an exact `ActInput`, leaving
    /// key-only requests (`target: None`) valid. Preserves `requester_reason` verbatim as data
    /// without interpolating it into the fixed warning, Grant terms, projection, or choices.
    pub fn preview(&self) -> Result<OpeningPreview, Refusal> {
        let target = match &self.request.target {
            Some(target) => Some(project_target(self, target)?),
            None => None,
        };
        let reach = normalize_reach(self.reach);
        let grant_terms = ProposedGrantTerms {
            grantee: self.requester,
            key: self.request.key.clone(),
            power: core_grant::judge::setting_key_power(&self.request.key),
            reach,
            sets_setting_true: false,
            summary: GRANT_TERMS_SUMMARY.to_string(),
        };
        let mut choices = Vec::new();
        for &choice in offered_choices(self.request.target.is_some()) {
            for &proof in offered_proofs(self.owner_kind) {
                let call_name = self.call_name(choice, proof);
                let call_id = CallId::of(&[call_name.as_bytes()]);
                choices.push(OfferedAnswer {
                    choice,
                    proof,
                    call_name,
                    call_id,
                });
            }
        }
        Ok(OpeningPreview {
            ask: self.ask,
            owner: self.owner,
            requester: self.requester,
            key: self.request.key.clone(),
            reach,
            place: self.place,
            source: self.source.clone(),
            target,
            requester_reason: self.request.requester_reason.clone(),
            warning: engine_warning(self.request.target.is_some()).to_string(),
            grant_terms,
            choices,
        })
    }

    /// Verifies that an incoming answer call is cryptographically and structurally bound to this
    /// exact opening ask, direct Owner caller, offered choice, and permitted proof evidence.
    pub fn check(
        &self,
        call: CallId,
        origin: &Origin,
        actor: &ProvedActor,
        choice: OpeningChoice,
        proof: core_checkin::ProofKind,
    ) -> Result<(), Refusal> {
        if let Some(target) = &self.request.target {
            decode_target_frame(&target.frame)?;
        }
        check_origin(origin)?;
        let proved = check_actor(self.owner, actor)?;
        check_choice(self.request.target.is_some(), choice)?;
        check_proof_kind(self.owner_kind, proof)?;
        check_holder_key_evidence(proof, proved)?;
        check_call_id(self, call, choice, proof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_checkin::ProofKind;

    const P: Purpose = Purpose::new("test.gate.opening");

    fn tid(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    fn world(label: &str) -> Place {
        Place::whole_world(tid(label))
    }

    fn sample_binding() -> OpeningBinding {
        let frame = ActInput {
            place: None,
            audience: vec![Audience::Person(tid("aud"))],
            payer: Some(tid("payer")),
            amount: Some(42),
            args: b"secret-body-bytes".to_vec(),
            recipients: vec![Recipient {
                role: core_pack_api::RecipientRole::To,
                address: "dest@example.test".into(),
            }],
            binds: vec![RowKey::new(Name::new("notes.item"), b"k1".to_vec())],
        }
        .encode();
        OpeningBinding {
            vault: Some(VaultId(tid("vault"))),
            machine: tid("machine"),
            ask: AskId(tid("ask")),
            owner: PersonId(tid("owner")),
            owner_kind: PersonKind::Human,
            requester: PersonId(tid("requester")),
            fork: Some(tid("fork")),
            place: world("home"),
            reach: Reach::Vault,
            source: OpeningSource::Direct,
            proposal: CallId(tid("proposal")),
            request: OpeningRequest {
                key: Name::new("mail.owner_open"),
                requester_reason: "need to send draft".into(),
                target: Some(OpeningTarget {
                    verb: Name::new("mail.send"),
                    frame,
                }),
            },
            effect: Some(tid("effect")),
            named: vec![(
                RowKey::new(Name::new("notes.item"), b"k1".to_vec()),
                tid("v1"),
            )],
        }
    }

    #[test]
    fn reach_normalization_unifies_log_place_and_vault() {
        let a = sample_binding();
        let mut b = sample_binding();
        b.reach = Reach::At(core_vault::log::log_place());
        assert_eq!(
            a.call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey),
            b.call_name(OpeningChoice::ApproveOnce, ProofKind::HolderKey)
        );
        assert_eq!(b.preview().unwrap().reach, Reach::Vault);
    }

    #[test]
    fn named_ordering_is_canonical_in_call_name() {
        let k1 = (
            RowKey::new(Name::new("notes.item"), b"a".to_vec()),
            tid("v1"),
        );
        let k2 = (
            RowKey::new(Name::new("notes.item"), b"b".to_vec()),
            tid("v2"),
        );
        let mut a = sample_binding();
        let mut b = sample_binding();
        a.named = vec![k1.clone(), k2.clone()];
        b.named = vec![k2, k1];
        assert_eq!(
            a.call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey),
            b.call_name(OpeningChoice::ApproveAlways, ProofKind::HolderKey)
        );
    }

    #[test]
    fn malformed_target_frame_is_rejected_while_key_only_remains_valid() {
        let mut bad = sample_binding();
        bad.request.target.as_mut().unwrap().frame = vec![0xff, 0xff];
        assert_eq!(
            bad.preview().unwrap_err().word,
            crate::words::INPUT_UNREADABLE
        );

        let mut trailing = sample_binding();
        trailing.request.target.as_mut().unwrap().frame.push(0x00);
        assert_eq!(
            trailing.preview().unwrap_err().word,
            crate::words::INPUT_UNREADABLE
        );

        let mut key_only = sample_binding();
        key_only.request.target = None;
        let preview = key_only.preview().unwrap();
        assert!(preview.target.is_none());
        assert!(
            preview
                .choices
                .iter()
                .all(|c| c.choice != OpeningChoice::ApproveOnce)
        );
    }
}
