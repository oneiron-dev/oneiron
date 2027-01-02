//! Missing-power request, safe preview, and deterministic answer binding (`checkin.request_opening`
//! and direct `held::hold_for_power`).
//!
//! Mandatory design rulings (`TO-THE-OPERATOR-20261219-0015` and 23 Dec Grants-only):
//! - `ApproveAlways` joins a single Grant change (`grant.give`); it never sets a Setting key `true`.
//! - Reads keep today's answer (no `gate.opening_required` and no ask by reading).
//! - `ApproveOnce` is offered only for an attached write (`target: Some(_)`); keyless standing
//!   requests (`target: None`) offer `ApproveAlways` and `Deny` only.
//! - One public reply vocabulary (`core_checkin::Reply`); old `OpeningChoice` is an alias for
//!   `Reply` while [`LegacyOpeningChoice`] decodes old 3-variant wire bytes.

use crate::judge::ProvedActor;
use crate::types::{CallId, Origin};
use core_base::fingerprint::{Fingerprinter, Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, Reply};
use core_grant::Reach;
use core_pack_api::{ActInput, Audience, Recipient};
use core_people::acts::KeyClass;
use core_people::{PersonId, PersonKind, Proved, Strength};
use core_rows::scope::{Axis, Place};
use core_rows::store::RowKey;
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The verb name under which callers explicitly request a missing-power opening.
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

/// Fixed engine-owned warning for an attached act that is approved once only (no `ApproveAlways` is offered).
/// Never interpolated with caller data.
pub const ENGINE_WARNING_ONCE_ONLY: &str = concat!(
    "Once permits only the action shown; no standing power is given. ",
    "The requester's note is not checked.",
);

/// Fixed engine-owned warning for an attached act that counts only under an Owner's own signature: the one yes commits
/// it as the approving Owner's act. Never interpolated with caller data.
pub const ENGINE_WARNING_OWNER_COMMITS: &str = concat!(
    "Once runs only the action shown, as your own act and under your signature. ",
    "Nobody gets the power to repeat it; a Grant shown above is given as it is shown. ",
    "The requester's note is not checked.",
);

/// Fixed engine-owned warning for an ask whose pack or Grant changed after it was asked about: only `Deny` is offered.
/// Never interpolated with caller data.
pub const ENGINE_WARNING_STALE: &str = concat!(
    "The pack or the Grant this action names has changed since it was asked for, ",
    "so it can no longer run: refuse it, and it can be asked for again.",
);

/// Fixed engine-owned consequence of `ApproveOnce` on an act the approving Owner commits.
pub const CONSEQUENCE_OWNER_COMMITS: &str = concat!(
    "Runs this exact held action once, as your own act and under your signature; ",
    "nobody gets the power to repeat it.",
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

/// Fixed engine-owned description of `ApproveAlways` for an exact act power (direct power route).
/// Never interpolated with caller data.
pub const EXACT_POWER_GRANT_TERMS_SUMMARY: &str = concat!(
    "ApproveAlways executes grant.give naming only this exact power at the shown reach; ",
    "it never mutates a Setting or mode row."
);

/// Fixed engine-owned consequence text for each offered answer choice. Never interpolated with
/// caller data.
pub fn answer_consequence(
    choice: Reply,
    target: Option<&GrantChangeTarget>,
    has_target: bool,
) -> &'static str {
    match choice {
        Reply::ApproveOnce => {
            "Permits only this exact held action once for the requester at this place; leaves no standing Grant."
        }
        Reply::ApproveAlways => match (target.map(|t| &t.beneficiary), has_target) {
            (Some(GrantBeneficiary::Role(_)), true) => {
                "Grants this power for the named role at the shown reach until taken back, and runs the held action."
            }
            (Some(GrantBeneficiary::Role(_)), false) => {
                "Grants this power for the named role at the shown reach until taken back."
            }
            (_, true) => {
                "Grants this power to the requester at the shown reach until taken back, and runs the held action."
            }
            (_, false) => "Grants this power to the requester at the shown reach until taken back.",
        },
        Reply::Deny => "Refuses this request; no action runs and no Grant is given.",
        Reply::StopAsking => {
            "Changes Check-in mode for already-authorized work; never grants a missing power."
        }
    }
}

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

/// Unified public reply vocabulary: aliases [`core_checkin::Reply`].
/// Old 3-variant wire encodings (`0 = ApproveOnce, 1 = ApproveAlways, 2 = Deny`) decode via
/// [`LegacyOpeningChoice`].
pub use core_checkin::Reply as OpeningChoice;

/// Old-wire decoder for the superseded 3-variant `OpeningChoice` enum.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LegacyOpeningChoice {
    ApproveOnce,
    ApproveAlways,
    Deny,
}

impl From<LegacyOpeningChoice> for Reply {
    fn from(old: LegacyOpeningChoice) -> Self {
        match old {
            LegacyOpeningChoice::ApproveOnce => Reply::ApproveOnce,
            LegacyOpeningChoice::ApproveAlways => Reply::ApproveAlways,
            LegacyOpeningChoice::Deny => Reply::Deny,
        }
    }
}

/// Who receives the durable Grant change on [`Reply::ApproveAlways`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantBeneficiary {
    /// Default: a personal Grant to the single requester.
    Person(PersonId),
    /// An explicit role covering the requester and act.
    Role(Name),
}

/// Bound beneficiary and reach of a durable [`Reply::ApproveAlways`] grant change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantChangeTarget {
    pub beneficiary: GrantBeneficiary,
    pub reach: Reach,
}

impl GrantChangeTarget {
    pub fn person(person: PersonId, reach: Reach) -> Self {
        Self {
            beneficiary: GrantBeneficiary::Person(person),
            reach: normalize_reach(reach),
        }
    }

    pub fn role(role: Name, reach: Reach) -> Self {
        Self {
            beneficiary: GrantBeneficiary::Role(role),
            reach: normalize_reach(reach),
        }
    }

    pub fn is_default_for(&self, requester: PersonId, reach: Reach) -> bool {
        self.beneficiary == GrantBeneficiary::Person(requester)
            && normalize_reach(self.reach) == normalize_reach(reach)
    }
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

/// One offered answer option in an [`OpeningPreview`], pairing its reply choice, permitted proof,
/// deterministic answer call name, fixed engine-owned consequence, and bound durable grant target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedAnswer {
    pub choice: Reply,
    pub proof: core_checkin::ProofKind,
    pub call_name: String,
    pub call_id: CallId,
    #[serde(default, deserialize_with = "read_trailing_string")]
    pub consequence: String,
    #[serde(default, deserialize_with = "read_trailing_option")]
    pub grant_target: Option<GrantChangeTarget>,
}

/// Exact proposed Grant terms for `ApproveAlways`: a `grant.give` naming `power` for the bound
/// beneficiary at `reach`. Never sets a Setting key `true`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedGrantTerms {
    pub grantee: PersonId,
    pub key: Name,
    pub power: Option<Name>,
    pub reach: Reach,
    pub sets_setting_true: bool,
    pub summary: String,
    #[serde(default, deserialize_with = "read_trailing_option")]
    pub beneficiary: Option<GrantBeneficiary>,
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

/// Safe, structured preview shown to an authorized holder / Owner for a missing-power ask.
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
    #[serde(default, deserialize_with = "read_trailing_bool_true")]
    pub risky: bool,
}

#[derive(Deserialize)]
struct LegacyOfferedAnswer {
    choice: LegacyOpeningChoice,
    proof: core_checkin::ProofKind,
    call_name: String,
    call_id: CallId,
}

#[derive(Deserialize)]
struct LegacyProposedGrantTerms {
    grantee: PersonId,
    key: Name,
    power: Option<Name>,
    reach: Reach,
    sets_setting_true: bool,
    summary: String,
}

#[derive(Deserialize)]
struct LegacyOpeningPreview {
    ask: AskId,
    owner: PersonId,
    requester: PersonId,
    key: Name,
    reach: Reach,
    place: Place,
    source: OpeningSource,
    target: Option<FrozenActProjection>,
    requester_reason: String,
    warning: String,
    grant_terms: LegacyProposedGrantTerms,
    choices: Vec<LegacyOfferedAnswer>,
}

/// Decodes old-wire [`OpeningPreview`] bytes encoded with the superseded 3-variant
/// `OpeningChoice`, 4-field `OfferedAnswer`, 6-field `ProposedGrantTerms`, and 12-field preview.
pub fn decode_legacy_preview(bytes: &[u8]) -> Result<OpeningPreview, Refusal> {
    let (old, rest) = postcard::take_from_bytes::<LegacyOpeningPreview>(bytes).map_err(|_| {
        Refusal::new(
            crate::words::INPUT_UNREADABLE,
            "legacy opening preview bytes failed to decode",
        )
    })?;
    if !rest.is_empty() {
        return Err(Refusal::new(
            crate::words::INPUT_UNREADABLE,
            "legacy opening preview carries trailing bytes",
        ));
    }
    let has_target = old.target.is_some();
    let default_target = GrantChangeTarget::person(old.requester, old.grant_terms.reach);
    let choices = old
        .choices
        .into_iter()
        .map(|c| {
            let reply = Reply::from(c.choice);
            let grant_target = (reply == Reply::ApproveAlways).then(|| default_target.clone());
            let consequence =
                answer_consequence(reply, grant_target.as_ref(), has_target).to_string();
            OfferedAnswer {
                choice: reply,
                proof: c.proof,
                call_name: c.call_name,
                call_id: c.call_id,
                consequence,
                grant_target,
            }
        })
        .collect();
    Ok(OpeningPreview {
        ask: old.ask,
        owner: old.owner,
        requester: old.requester,
        key: old.key,
        reach: old.reach,
        place: old.place,
        source: old.source,
        target: old.target,
        requester_reason: old.requester_reason,
        warning: old.warning,
        grant_terms: ProposedGrantTerms {
            grantee: old.grant_terms.grantee,
            key: old.grant_terms.key,
            power: old.grant_terms.power,
            reach: old.grant_terms.reach,
            sets_setting_true: old.grant_terms.sets_setting_true,
            summary: old.grant_terms.summary,
            beneficiary: Some(GrantBeneficiary::Person(old.grant_terms.grantee)),
        },
        choices,
        risky: true,
    })
}

/// The reader of an optional field at the end of a form: `None` where the bytes end before it, as they do from every
/// caller of before the field. Bytes that end inside it, and a value it does not take, are refused.
pub fn read_trailing_option<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct OptVisitor<'a, T>(&'a mut bool, std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for OptVisitor<'_, T> {
        type Value = Option<T>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an optional trailing field")
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(None)
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(None)
        }

        fn visit_some<D2: serde::Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            *self.0 = true;
            T::deserialize(deserializer).map(Some)
        }
    }

    let mut started = false;
    match d.deserialize_option(OptVisitor(&mut started, std::marker::PhantomData)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(None)
        }
        result => result,
    }
}

fn read_trailing_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    struct StrVisitor<'a>(&'a mut bool);

    impl<'de> serde::de::Visitor<'de> for StrVisitor<'_> {
        type Value = String;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a trailing string")
        }

        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(v.to_owned())
        }

        fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(v)
        }
    }

    let mut started = false;
    match d.deserialize_string(StrVisitor(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(String::new())
        }
        result => result,
    }
}

fn read_trailing_bool_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    struct BoolVisitor<'a>(&'a mut bool);

    impl<'de> serde::de::Visitor<'de> for BoolVisitor<'_> {
        type Value = bool;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a trailing bool")
        }

        fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(v)
        }
    }

    let mut started = false;
    match d.deserialize_bool(BoolVisitor(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(true)
        }
        result => result,
    }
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

fn encode_choice(fp: &mut Fingerprinter, choice: Reply) {
    let tag: &[u8] = match choice {
        Reply::ApproveOnce => b"approve_once",
        Reply::ApproveAlways => b"approve_always",
        Reply::Deny => b"deny",
        Reply::StopAsking => b"stop_asking",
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

fn encode_grant_target(fp: &mut Fingerprinter, target: &GrantChangeTarget) {
    fp.part(b"grant_target.v1");
    match &target.beneficiary {
        GrantBeneficiary::Person(person) => {
            fp.part(&[0]);
            fp.part(&person.0.to_stored());
        }
        GrantBeneficiary::Role(role) => {
            fp.part(&[1]);
            fp.part(role.as_str().as_bytes());
        }
    }
    encode_reach(fp, target.reach);
}

fn offered_choices(has_target: bool) -> &'static [Reply] {
    if has_target {
        &[Reply::ApproveOnce, Reply::ApproveAlways, Reply::Deny]
    } else {
        &[Reply::ApproveAlways, Reply::Deny]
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

fn check_choice(
    has_target: bool,
    choice: Reply,
    grant_target: Option<&GrantChangeTarget>,
) -> Result<(), Refusal> {
    if choice == Reply::StopAsking {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "StopAsking cannot settle a missing-power ask",
        ));
    }
    if choice == Reply::ApproveOnce && !has_target {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "ApproveOnce is offered only for an attached write, never for a key-only request",
        ));
    }
    if grant_target.is_some() && choice != Reply::ApproveAlways {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a durable Grant target applies only to ApproveAlways",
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
    choice: Reply,
    proof: core_checkin::ProofKind,
    grant_target: Option<&GrantChangeTarget>,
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
    let expected = CallId::of(&[binding
        .call_name_for(choice, proof, grant_target)
        .as_bytes()]);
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
    /// this ask, its fixed engine warning and Grant terms, the reply, and the proof kind.
    /// When `grant_target` names a non-default explicit role or Project scope, binds that exact
    /// beneficiary and reach too.
    pub fn call_name_for(
        &self,
        choice: Reply,
        proof: core_checkin::ProofKind,
        grant_target: Option<&GrantChangeTarget>,
    ) -> String {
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
        if let Some(custom) = grant_target
            && !custom.is_default_for(self.requester, self.reach)
        {
            encode_grant_target(&mut fp, custom);
        }
        format!("{CALL_NAME_PREFIX}{}", fp.finish().to_hex())
    }

    /// Computes the deterministic answer call name for the default requester-at-this-reach target.
    pub fn call_name(&self, choice: Reply, proof: core_checkin::ProofKind) -> String {
        self.call_name_for(choice, proof, None)
    }

    /// Builds a safe, structured preview of this ask for an authorized answerer, binding exact
    /// power, risky mark, per-answer consequences, and durable Grant beneficiary/reach before
    /// assent.
    pub fn preview_with(
        &self,
        exact_power: Option<Name>,
        risky: bool,
        durable_target: Option<&GrantChangeTarget>,
    ) -> Result<OpeningPreview, Refusal> {
        let target = match &self.request.target {
            Some(target) => Some(project_target(self, target)?),
            None => None,
        };
        let has_target = self.request.target.is_some();
        let reach = normalize_reach(self.reach);
        let bound_target = durable_target
            .cloned()
            .map(|t| GrantChangeTarget {
                beneficiary: t.beneficiary,
                reach: normalize_reach(t.reach),
            })
            .unwrap_or_else(|| GrantChangeTarget::person(self.requester, reach));
        let (power, summary) = match exact_power {
            Some(power) => (Some(power), EXACT_POWER_GRANT_TERMS_SUMMARY.to_string()),
            None => (
                core_grant::judge::setting_key_power(&self.request.key),
                GRANT_TERMS_SUMMARY.to_string(),
            ),
        };
        let grant_terms = ProposedGrantTerms {
            grantee: self.requester,
            key: self.request.key.clone(),
            power,
            reach: bound_target.reach,
            sets_setting_true: false,
            summary,
            beneficiary: Some(bound_target.beneficiary.clone()),
        };
        let mut choices = Vec::new();
        for &choice in offered_choices(has_target) {
            let opt_target = (choice == Reply::ApproveAlways).then(|| bound_target.clone());
            let consequence =
                answer_consequence(choice, opt_target.as_ref(), has_target).to_string();
            for &proof in offered_proofs(self.owner_kind) {
                let call_name = self.call_name_for(choice, proof, opt_target.as_ref());
                let call_id = CallId::of(&[call_name.as_bytes()]);
                choices.push(OfferedAnswer {
                    choice,
                    proof,
                    call_name,
                    call_id,
                    consequence: consequence.clone(),
                    grant_target: opt_target.clone(),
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
            warning: engine_warning(has_target).to_string(),
            grant_terms,
            choices,
            risky,
        })
    }

    /// Builds a safe, structured preview of this ask for the default requester-at-this-reach
    /// durable target.
    pub fn preview(&self) -> Result<OpeningPreview, Refusal> {
        self.preview_with(None, true, None)
    }

    /// Verifies that an incoming answer call is cryptographically and structurally bound to this
    /// exact ask, direct answerer, offered choice, permitted proof evidence, and optional explicit
    /// durable Grant target.
    pub fn check_for(
        &self,
        call: CallId,
        origin: &Origin,
        actor: &ProvedActor,
        choice: Reply,
        proof: core_checkin::ProofKind,
        grant_target: Option<&GrantChangeTarget>,
    ) -> Result<(), Refusal> {
        if let Some(target) = &self.request.target {
            decode_target_frame(&target.frame)?;
        }
        check_origin(origin)?;
        let proved = check_actor(self.owner, actor)?;
        check_choice(self.request.target.is_some(), choice, grant_target)?;
        check_proof_kind(self.owner_kind, proof)?;
        check_holder_key_evidence(proof, proved)?;
        check_call_id(self, call, choice, proof, grant_target)
    }

    /// Verifies an incoming answer call for the default requester-at-this-reach durable target.
    pub fn check(
        &self,
        call: CallId,
        origin: &Origin,
        actor: &ProvedActor,
        choice: Reply,
        proof: core_checkin::ProofKind,
    ) -> Result<(), Refusal> {
        self.check_for(call, origin, actor, choice, proof, None)
    }
}

/// Canonical target commitment for a signed once-yes (`checkin.once_yes`).
///
/// Built identically from a frozen held `ActInput` frame at answer time and from the resulting
/// signed act at fold time, so a once-yes cryptographically binds one exact write operation and
/// its operands across every machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnceTarget {
    ScopeAddToRoom {
        room: Id,
        who: Id,
        history: core_scope::log::History,
        role: Name,
    },
    ScopeSetRoomRole {
        room: Id,
        who: Id,
        role: Name,
    },
    ScopeRemoveFromRoom {
        room: Id,
        who: Id,
    },
    ScopeLinkRoomProject {
        room: Id,
        project: Id,
    },
    ScopeStartThread {
        room: Id,
        place: Place,
    },
    ScopeAddToThread {
        thread: Id,
        who: Id,
        history: core_scope::log::History,
    },
    ScopeRemoveFromThread {
        thread: Id,
        who: Id,
    },
    MachineSetName {
        machine: core_machine::MachineId,
        name: String,
    },
    PeopleLetBackIn {
        person: PersonId,
    },
    GrantPactDisconnect {
        pact: core_decls::grant::PactId,
    },
    GrantPactResign {
        peer_vault: Id,
        terms: core_decls::grant::PactTerms,
    },
    PeopleAdmit {
        person: PersonId,
        kind: PersonKind,
        invitation: Option<core_people::InvitationId>,
    },
    PeopleEnrolKey {
        person: PersonId,
        key: core_secret::PublicKey,
        class: KeyClass,
    },
    PeoplePutOut {
        person: PersonId,
        how: core_people::acts::PutOutHow,
    },
    PeopleRemoveKey {
        person: PersonId,
        key: core_secret::PublicKey,
    },
    MachineNameAgent {
        agent: PersonId,
        machine: core_machine::MachineId,
        moved_from: Option<core_machine::MachineId>,
    },
    PackInstall {
        pin: core_pack_api::Pin,
    },
    PackAcceptNonWideningUpgrades {
        pins: Vec<core_pack_api::Pin>,
    },
    SettingSet {
        key: Name,
        place: core_setting::SettingPlace,
        value: Vec<u8>,
    },
    SettingClear {
        key: Name,
        place: core_setting::SettingPlace,
    },
    SettingPinSet {
        key: Name,
        place: core_setting::SettingPlace,
        value: Vec<u8>,
    },
    SettingPinClear {
        key: Name,
        place: core_setting::SettingPlace,
    },
    /// Any write verb that does not emit a fold-power-checked authority-log act (compiled pack
    /// writes and store-only core writes).
    Frame {
        verb: Name,
        place: Place,
        frame: Vec<u8>,
    },
}

fn encode_setting_place(fp: &mut Fingerprinter, place: core_setting::SettingPlace) {
    match place {
        core_setting::SettingPlace::Vault => {
            fp.part(&[0]);
        }
        core_setting::SettingPlace::Project(id) => {
            fp.part(&[1]);
            fp.part(&id.to_stored());
        }
        core_setting::SettingPlace::Person(id) => {
            fp.part(&[2]);
            fp.part(&id.to_stored());
        }
        core_setting::SettingPlace::Machine(id) => {
            fp.part(&[3]);
            fp.part(&id.to_stored());
        }
        core_setting::SettingPlace::Item(id) => {
            fp.part(&[4]);
            fp.part(&id.to_stored());
        }
        core_setting::SettingPlace::Row(id) => {
            fp.part(&[5]);
            fp.part(&id.to_stored());
        }
        core_setting::SettingPlace::PersonAtRow { row, person } => {
            fp.part(&[6]);
            fp.part(&row.to_stored());
            fp.part(&person.to_stored());
        }
        core_setting::SettingPlace::Circle(id) => {
            fp.part(&[7]);
            fp.part(&id.to_stored());
        }
    }
}

fn encode_scope_history(fp: &mut Fingerprinter, history: core_scope::log::History) {
    match history {
        core_scope::log::History::FromNow => {
            fp.part(&[0]);
        }
        core_scope::log::History::Full => {
            fp.part(&[1]);
        }
    }
}

impl OnceTarget {
    /// Converts a decoded Scope fold target into its canonical [`OnceTarget`].
    pub fn from_scope(target: &core_scope::acts::OwnerOpenTarget) -> Self {
        use core_scope::acts::OwnerOpenTarget;
        match target {
            OwnerOpenTarget::LinkRoomProject { room, project } => Self::ScopeLinkRoomProject {
                room: *room,
                project: *project,
            },
            OwnerOpenTarget::StartThread { room, place } => Self::ScopeStartThread {
                room: *room,
                place: *place,
            },
            OwnerOpenTarget::AddToRoom {
                room,
                who,
                history,
                role,
            } => Self::ScopeAddToRoom {
                room: *room,
                who: *who,
                history: *history,
                role: role.clone(),
            },
            OwnerOpenTarget::SetRoomRole { room, who, role } => Self::ScopeSetRoomRole {
                room: *room,
                who: *who,
                role: role.clone(),
            },
            OwnerOpenTarget::RemoveFromRoom { room, who } => Self::ScopeRemoveFromRoom {
                room: *room,
                who: *who,
            },
            OwnerOpenTarget::AddToThread {
                thread,
                who,
                history,
            } => Self::ScopeAddToThread {
                thread: *thread,
                who: *who,
                history: *history,
            },
            OwnerOpenTarget::RemoveFromThread { thread, who } => Self::ScopeRemoveFromThread {
                thread: *thread,
                who: *who,
            },
        }
    }

    /// Computes the canonical, domain-separated cryptographic digest of this target commitment.
    pub fn digest(&self) -> Id {
        let mut fp = Fingerprinter::new(core_checkin::PURPOSE_ONCE_TARGET);
        match self {
            Self::ScopeAddToRoom {
                room,
                who,
                history,
                role,
            } => {
                fp.part(b"scope.add_to_room.v1");
                fp.part(&room.to_stored());
                fp.part(&who.to_stored());
                encode_scope_history(&mut fp, *history);
                fp.part(role.as_str().as_bytes());
            }
            Self::ScopeSetRoomRole { room, who, role } => {
                fp.part(b"scope.set_room_role.v1");
                fp.part(&room.to_stored());
                fp.part(&who.to_stored());
                fp.part(role.as_str().as_bytes());
            }
            Self::ScopeRemoveFromRoom { room, who } => {
                fp.part(b"scope.remove_from_room.v1");
                fp.part(&room.to_stored());
                fp.part(&who.to_stored());
            }
            Self::ScopeLinkRoomProject { room, project } => {
                fp.part(b"scope.link_room_project.v1");
                fp.part(&room.to_stored());
                fp.part(&project.to_stored());
            }
            Self::ScopeStartThread { room, place } => {
                fp.part(b"scope.start_thread.v1");
                fp.part(&room.to_stored());
                encode_place(&mut fp, place);
            }
            Self::ScopeAddToThread {
                thread,
                who,
                history,
            } => {
                fp.part(b"scope.add_to_thread.v1");
                fp.part(&thread.to_stored());
                fp.part(&who.to_stored());
                encode_scope_history(&mut fp, *history);
            }
            Self::ScopeRemoveFromThread { thread, who } => {
                fp.part(b"scope.remove_from_thread.v1");
                fp.part(&thread.to_stored());
                fp.part(&who.to_stored());
            }
            Self::MachineSetName { machine, name } => {
                fp.part(b"machine.set_name.v1");
                fp.part(&machine.0.to_stored());
                fp.part(name.as_bytes());
            }
            Self::PeopleLetBackIn { person } => {
                fp.part(b"people.let_back_in.v1");
                fp.part(&person.0.to_stored());
            }
            Self::GrantPactDisconnect { pact } => {
                fp.part(b"grant.pact_disconnect.v1");
                fp.part(&pact.0.to_stored());
            }
            Self::GrantPactResign { peer_vault, terms } => {
                fp.part(b"grant.pact_resign.v1");
                fp.part(&peer_vault.to_stored());
                fp.part(&terms.signed_bytes());
            }
            Self::PeopleAdmit {
                person,
                kind,
                invitation,
            } => {
                fp.part(b"people.admit.v1");
                fp.part(&person.0.to_stored());
                fp.part(&[match kind {
                    PersonKind::Human => 1,
                    PersonKind::Agent => 2,
                }]);
                encode_optional_id(&mut fp, invitation.map(|i| i.0));
            }
            Self::PeopleEnrolKey { person, key, class } => {
                fp.part(b"people.enrol_key.v1");
                fp.part(&person.0.to_stored());
                fp.part(&key.to_stored());
                fp.part(&[match class {
                    KeyClass::Device => 0,
                    KeyClass::Passkey => 1,
                    KeyClass::RecoveryRoot => 2,
                }]);
            }
            Self::PeoplePutOut { person, how } => {
                fp.part(b"people.put_out.v1");
                fp.part(&person.0.to_stored());
                fp.part(&[match how {
                    core_people::acts::PutOutHow::Leave => 0,
                    core_people::acts::PutOutHow::Remove => 1,
                }]);
            }
            Self::PeopleRemoveKey { person, key } => {
                fp.part(b"people.remove_key.v1");
                fp.part(&person.0.to_stored());
                fp.part(&key.to_stored());
            }
            Self::MachineNameAgent {
                agent,
                machine,
                moved_from,
            } => {
                fp.part(b"machine.name_agent.v1");
                fp.part(&agent.0.to_stored());
                fp.part(&machine.0.to_stored());
                encode_optional_id(&mut fp, moved_from.map(|m| m.0));
            }
            Self::PackInstall { pin } => {
                fp.part(b"pack.install.v1");
                fp.part(pin.name.as_str().as_bytes());
                fp.u64(u64::from(pin.version.major));
                fp.u64(u64::from(pin.version.minor));
                fp.u64(u64::from(pin.version.patch));
                fp.part(&pin.hash.0);
            }
            Self::PackAcceptNonWideningUpgrades { pins } => {
                fp.part(b"pack.accept_non_widening_upgrades.v1");
                fp.u64(pins.len() as u64);
                for pin in pins {
                    fp.part(pin.name.as_str().as_bytes());
                    fp.u64(u64::from(pin.version.major));
                    fp.u64(u64::from(pin.version.minor));
                    fp.u64(u64::from(pin.version.patch));
                    fp.part(&pin.hash.0);
                }
            }
            Self::SettingSet { key, place, value } => {
                fp.part(b"setting.set.v1");
                fp.part(key.as_str().as_bytes());
                encode_setting_place(&mut fp, *place);
                fp.part(value);
            }
            Self::SettingClear { key, place } => {
                fp.part(b"setting.clear.v1");
                fp.part(key.as_str().as_bytes());
                encode_setting_place(&mut fp, *place);
            }
            Self::SettingPinSet { key, place, value } => {
                fp.part(b"setting.pin_set.v1");
                fp.part(key.as_str().as_bytes());
                encode_setting_place(&mut fp, *place);
                fp.part(value);
            }
            Self::SettingPinClear { key, place } => {
                fp.part(b"setting.pin_clear.v1");
                fp.part(key.as_str().as_bytes());
                encode_setting_place(&mut fp, *place);
            }
            Self::Frame { verb, place, frame } => {
                fp.part(b"frame.v1");
                fp.part(verb.as_str().as_bytes());
                encode_place(&mut fp, place);
                fp.part(frame);
            }
        }
        fp.finish()
    }
}

/// Canonicalizes the named pins of a `pack.accept_non_widening_upgrades` call: keeps the first
/// pin named for each distinct pack (matching `classify_named_upgrade`'s duplicate-skip rule) in
/// canonical pack-name order.
pub fn canonical_batch_upgrade_pins(upgrades: &[core_pack_api::Pin]) -> Vec<core_pack_api::Pin> {
    let mut by_name = std::collections::BTreeMap::new();
    for pin in upgrades {
        by_name
            .entry(pin.name.clone())
            .or_insert_with(|| pin.clone());
    }
    by_name.into_values().collect()
}

/// True when `pins` is non-empty and strictly ordered by distinct pack name (the canonical form
/// produced by [`canonical_batch_upgrade_pins`]).
pub fn is_canonical_batch_upgrade_pins(pins: &[core_pack_api::Pin]) -> bool {
    !pins.is_empty() && pins.windows(2).all(|w| w[0].name < w[1].name)
}

/// Trailing batch once-yes witness attached to `core_pack::ACT_INSTALL` acts emitted by a
/// `pack.accept_non_widening_upgrades` call authorized through a signed `checkin.once_yes`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackBatchOnceWitness {
    /// Exact `ActId.0` of the authorizing `checkin.once_yes` act (never scanned by pin list alone).
    pub once_id: Id,
    /// Canonical non-empty approved pin list committed in `once_id`'s `target_digest`.
    pub pins: Vec<core_pack_api::Pin>,
    /// When `true`, permanently spends `once_id` as soon as this act folds (set on the final
    /// landed act of a batch so partial batches never leave `once_id` open).
    pub close: bool,
}

/// Payload of `core_pack::ACT_BATCH_ONCE_CLOSE`, permanently spending a batch
/// `pack.accept_non_widening_upgrades` once-yes when the approved execution lands zero pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackBatchOnceClose {
    /// Exact `ActId.0` of the authorizing `checkin.once_yes` act.
    pub once_id: Id,
    /// Canonical non-empty approved pin list committed in `once_id`'s `target_digest`.
    pub pins: Vec<core_pack_api::Pin>,
}

/// Three-byte magic prefix introducing the optional trailing role-presets section of a
/// `core_pack::ACT_INSTALL` payload.
///
/// Byte 0 (`b'P'` = `0x50`) is mathematically disjoint from any valid [`PackBatchOnceWitness`],
/// whose first field `once_id: Id` encodes in postcard as a 33-byte slice (leading length varint
/// `0x21`).
pub const PACK_INSTALL_PRESETS_MAGIC: &[u8; 3] = b"PRP";

/// Wire version byte immediately following [`PACK_INSTALL_PRESETS_MAGIC`].
pub const PACK_INSTALL_PRESETS_VERSION: u8 = 1;

/// Full decoded payload of a `core_pack::ACT_INSTALL` signed act: the pinned declaration, an
/// optional trailing [`PackBatchOnceWitness`], and the ordinary role presets carried in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedPackInstallPayload {
    pub act: core_pack::InstallAct,
    pub batch_once_witness: Option<PackBatchOnceWitness>,
    pub role_presets: BTreeMap<Name, BTreeSet<Name>>,
}

/// Extracts the ordinary (non-act-power, unguarded, own-pack) role presets carried by a
/// `core_pack::ACT_INSTALL` act for `decl`.
///
/// Mirrors `core_pack::Tables::role_presets` + `VerbTable::ordinary_role_presets`:
/// - `core` and reserved pack names carry no presets;
/// - every carried power sits under `decl.name` (`power.is_under(&decl.name)`);
/// - privileged act powers (`<first>.power.<rest>`) are excluded;
/// - a power joins only when at least one verb of `decl` declares it and no verb of `decl`
///   declaring it reaches a guarded effect: `decl.effects` alone decides for effects `decl`
///   declares, and pre-commit `tables.effects` speaks only for other packs' effects (never
///   stale entries owned by `decl.name`).
pub fn ordinary_role_presets_of(
    decl: &core_pack_api::Declaration,
    tables: &core_pack::Tables,
) -> BTreeMap<Name, BTreeSet<Name>> {
    if decl.name == core_pack::CORE || core_pack::is_reserved(&decl.name) {
        return BTreeMap::new();
    }
    let effect_is_guarded = |effect: &Name| match decl.effects.iter().find(|e| &e.name == effect) {
        Some(e) => e.guarded,
        None => tables
            .effects
            .declared(effect)
            .filter(|d| d.owner != decl.name)
            .is_some_and(|d| d.what.guarded),
    };
    let joins = |power: &Name| {
        if !power.is_under(&decl.name) || core_decls::grant::is_act_power_name(power) {
            return false;
        }
        let mut under = decl.verbs.iter().filter(|v| &v.power == power).peekable();
        under.peek().is_some() && under.all(|v| !v.effects.iter().any(effect_is_guarded))
    };
    let mut out: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
    for preset in &decl.words.role_presets {
        let powers: BTreeSet<Name> = preset.powers.iter().filter(|p| joins(p)).cloned().collect();
        if !powers.is_empty() {
            out.entry(preset.role.clone()).or_default().extend(powers);
        }
    }
    out
}

/// Encodes a `core_pack::ACT_INSTALL` payload with optional [`PackBatchOnceWitness`] and optional
/// ordinary role presets.
///
/// Wire layout (in exact byte order):
/// 1. `postcard(core_pack::InstallAct { pin })`
/// 2. Optional `postcard(PackBatchOnceWitness { once_id, pins, close })` (batch road only)
/// 3. Optional `b"PRP" || 0x01u8 || postcard(BTreeMap<Name, BTreeSet<Name>>)` (omitted when no
///    non-empty role preset is carried, keeping preset-free acts byte-identical to `InstallAct`
///    plus optional witness).
pub fn encode_pack_install_payload_with_presets(
    pin: core_pack_api::Pin,
    batch_once_witness: Option<&PackBatchOnceWitness>,
    role_presets: &BTreeMap<Name, BTreeSet<Name>>,
) -> Vec<u8> {
    let mut out =
        postcard::to_allocvec(&core_pack::InstallAct { pin }).expect("InstallAct encodes");
    if let Some(witness) = batch_once_witness {
        out.extend_from_slice(
            &postcard::to_allocvec(witness).expect("PackBatchOnceWitness encodes"),
        );
    }
    let normalized: BTreeMap<&Name, &BTreeSet<Name>> = role_presets
        .iter()
        .filter(|(_, powers)| !powers.is_empty())
        .collect();
    if !normalized.is_empty() {
        out.extend_from_slice(PACK_INSTALL_PRESETS_MAGIC);
        out.push(PACK_INSTALL_PRESETS_VERSION);
        out.extend_from_slice(&postcard::to_allocvec(&normalized).expect("role presets encode"));
    }
    out
}

/// Encodes a `core_pack::ACT_INSTALL` payload with no role presets, appending a
/// [`PackBatchOnceWitness`] only when authorized via a batch `pack.accept_non_widening_upgrades`
/// once-yes.
pub fn encode_pack_install_payload(
    pin: core_pack_api::Pin,
    batch_once_witness: Option<&PackBatchOnceWitness>,
) -> Vec<u8> {
    encode_pack_install_payload_with_presets(pin, batch_once_witness, &BTreeMap::new())
}

fn decode_presets_tail(
    tail: &[u8],
    unreadable: impl Fn() -> Refusal,
) -> Result<BTreeMap<Name, BTreeSet<Name>>, Refusal> {
    if tail.is_empty() {
        return Ok(BTreeMap::new());
    }
    if !tail.starts_with(PACK_INSTALL_PRESETS_MAGIC) {
        return Err(unreadable());
    }
    // CONDITION NOT READ: once the presets section header is present, any unknown version,
    // truncation, unreadable postcard, invalid Name, or trailing bytes inside it carries no
    // presets (as an old act) without refusing the install act.
    let rest = &tail[PACK_INSTALL_PRESETS_MAGIC.len()..];
    let Some((&version, body)) = rest.split_first() else {
        return Ok(BTreeMap::new());
    };
    if version != PACK_INSTALL_PRESETS_VERSION {
        return Ok(BTreeMap::new());
    }
    let Ok((mut presets, leftover)) =
        postcard::take_from_bytes::<BTreeMap<Name, BTreeSet<Name>>>(body)
    else {
        return Ok(BTreeMap::new());
    };
    if !leftover.is_empty() {
        return Ok(BTreeMap::new());
    }
    presets.retain(|_, powers| !powers.is_empty());
    Ok(presets)
}

/// Decodes a `core_pack::ACT_INSTALL` payload with optional trailing [`PackBatchOnceWitness`] and
/// optional trailing role presets (`b"PRP" || 0x01 || postcard(BTreeMap<Name, BTreeSet<Name>>)`).
///
/// - Pre-row-2 payloads (`InstallAct` alone or `InstallAct` + `PackBatchOnceWitness`) decode with
///   empty `role_presets`.
/// - Undecodable bytes inside a `b"PRP"` presets section yield empty `role_presets` without
///   refusing the install.
/// - Malformed `InstallAct`, malformed `PackBatchOnceWitness`, or non-`b"PRP"` trailing garbage
///   fails with `core_pack::words::NOT_PROVED`.
pub fn decode_pack_install_payload_full(
    payload: &[u8],
) -> Result<DecodedPackInstallPayload, Refusal> {
    let unreadable = || {
        Refusal::new(
            core_pack::words::NOT_PROVED,
            "the payload of an install act does not read",
        )
    };
    let (act, rest) =
        postcard::take_from_bytes::<core_pack::InstallAct>(payload).map_err(|_| unreadable())?;
    if rest.is_empty() {
        return Ok(DecodedPackInstallPayload {
            act,
            batch_once_witness: None,
            role_presets: BTreeMap::new(),
        });
    }
    if rest.starts_with(PACK_INSTALL_PRESETS_MAGIC) {
        let role_presets = decode_presets_tail(rest, unreadable)?;
        return Ok(DecodedPackInstallPayload {
            act,
            batch_once_witness: None,
            role_presets,
        });
    }
    let (witness, tail) =
        postcard::take_from_bytes::<PackBatchOnceWitness>(rest).map_err(|_| unreadable())?;
    let role_presets = decode_presets_tail(tail, unreadable)?;
    Ok(DecodedPackInstallPayload {
        act,
        batch_once_witness: Some(witness),
        role_presets,
    })
}

/// Decodes a `core_pack::ACT_INSTALL` payload with optional trailing [`PackBatchOnceWitness`].
/// Rejects malformed or trailing garbage bytes with `core_pack::words::NOT_PROVED`.
pub fn decode_pack_install_payload(
    payload: &[u8],
) -> Result<(core_pack::InstallAct, Option<PackBatchOnceWitness>), Refusal> {
    let decoded = decode_pack_install_payload_full(payload)?;
    Ok((decoded.act, decoded.batch_once_witness))
}

/// Encodes a `core_pack::ACT_BATCH_ONCE_CLOSE` payload.
pub fn encode_pack_batch_once_close_payload(close: &PackBatchOnceClose) -> Vec<u8> {
    postcard::to_allocvec(close).expect("PackBatchOnceClose encodes")
}

/// Decodes a `core_pack::ACT_BATCH_ONCE_CLOSE` payload, rejecting malformed or trailing bytes
/// with `core_pack::words::NOT_PROVED`.
pub fn decode_pack_batch_once_close_payload(payload: &[u8]) -> Result<PackBatchOnceClose, Refusal> {
    let unreadable = || {
        Refusal::new(
            core_pack::words::NOT_PROVED,
            "the payload of a batch once-yes close act does not read",
        )
    };
    let (close, tail) =
        postcard::take_from_bytes::<PackBatchOnceClose>(payload).map_err(|_| unreadable())?;
    if !tail.is_empty() {
        return Err(unreadable());
    }
    Ok(close)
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
            deadline_ms: None,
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
            a.call_name(Reply::ApproveOnce, ProofKind::HolderKey),
            b.call_name(Reply::ApproveOnce, ProofKind::HolderKey)
        );
        assert_eq!(b.preview().unwrap().reach, Reach::Vault);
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
                .all(|c| c.choice != Reply::ApproveOnce)
        );
    }

    #[test]
    fn legacy_opening_choice_and_legacy_preview_decode_and_durable_targets_bind() {
        // Legacy 3-variant OpeningChoice wire bytes decode into unified Reply.
        for (byte, expected) in [
            (0u8, Reply::ApproveOnce),
            (1u8, Reply::ApproveAlways),
            (2u8, Reply::Deny),
        ] {
            let old: LegacyOpeningChoice = postcard::from_bytes(&[byte]).unwrap();
            assert_eq!(Reply::from(old), expected);
        }

        // Legacy 12-field OpeningPreview bytes decode cleanly into the new preview.
        let binding = sample_binding();
        let modern = binding.preview().unwrap();
        #[derive(Serialize)]
        struct OldOffered {
            choice: LegacyOpeningChoice,
            proof: ProofKind,
            call_name: String,
            call_id: CallId,
        }
        #[derive(Serialize)]
        struct OldTerms {
            grantee: PersonId,
            key: Name,
            power: Option<Name>,
            reach: Reach,
            sets_setting_true: bool,
            summary: String,
        }
        #[derive(Serialize)]
        struct OldPreview {
            ask: AskId,
            owner: PersonId,
            requester: PersonId,
            key: Name,
            reach: Reach,
            place: Place,
            source: OpeningSource,
            target: Option<FrozenActProjection>,
            requester_reason: String,
            warning: String,
            grant_terms: OldTerms,
            choices: Vec<OldOffered>,
        }
        let old_preview = OldPreview {
            ask: modern.ask,
            owner: modern.owner,
            requester: modern.requester,
            key: modern.key.clone(),
            reach: modern.reach,
            place: modern.place,
            source: modern.source.clone(),
            target: modern.target.clone(),
            requester_reason: modern.requester_reason.clone(),
            warning: modern.warning.clone(),
            grant_terms: OldTerms {
                grantee: modern.grant_terms.grantee,
                key: modern.grant_terms.key.clone(),
                power: modern.grant_terms.power.clone(),
                reach: modern.grant_terms.reach,
                sets_setting_true: false,
                summary: modern.grant_terms.summary.clone(),
            },
            choices: modern
                .choices
                .iter()
                .map(|c| OldOffered {
                    choice: match c.choice {
                        Reply::ApproveOnce => LegacyOpeningChoice::ApproveOnce,
                        Reply::ApproveAlways => LegacyOpeningChoice::ApproveAlways,
                        Reply::Deny => LegacyOpeningChoice::Deny,
                        Reply::StopAsking => unreachable!(),
                    },
                    proof: c.proof,
                    call_name: c.call_name.clone(),
                    call_id: c.call_id,
                })
                .collect(),
        };
        let old_bytes = postcard::to_allocvec(&old_preview).unwrap();
        let decoded = decode_legacy_preview(&old_bytes).expect("legacy preview decodes");
        assert_eq!(decoded, modern);

        // Explicit Project scope and Role durable grant targets change call_name_for and show
        // exact beneficiary and reach before assent.
        let project_place = Place {
            world: tid("home"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(tid("proj-1")),
        };
        let project_target = GrantChangeTarget::person(binding.requester, Reach::At(project_place));
        let role_target = GrantChangeTarget::role(core_decls::grant::roles::MEMBER, Reach::Vault);
        let default_name = binding.call_name(Reply::ApproveAlways, ProofKind::HolderKey);
        let project_name = binding.call_name_for(
            Reply::ApproveAlways,
            ProofKind::HolderKey,
            Some(&project_target),
        );
        let role_name = binding.call_name_for(
            Reply::ApproveAlways,
            ProofKind::HolderKey,
            Some(&role_target),
        );
        assert_ne!(project_name, default_name);
        assert_ne!(role_name, default_name);
        assert_ne!(project_name, role_name);

        let role_preview = binding
            .preview_with(Some(Name::new("fed.offer.make")), true, Some(&role_target))
            .unwrap();
        assert!(role_preview.risky);
        assert_eq!(
            role_preview.grant_terms.beneficiary,
            Some(GrantBeneficiary::Role(core_decls::grant::roles::MEMBER))
        );
        assert_eq!(
            role_preview.grant_terms.power,
            Some(Name::new("fed.offer.make"))
        );
        assert!(
            role_preview
                .choices
                .iter()
                .all(|c| !c.consequence.is_empty() && !c.consequence.contains("need to send"))
        );
    }

    #[test]
    fn batch_pack_once_target_canonicalizes_separates_domains_and_codecs_witness() {
        let p_a1 = core_pack_api::Pin {
            name: Name::new("alpha"),
            version: core_pack_api::Version::new(1, 2, 0),
            hash: core_pack_api::ContentHash([1u8; 32]),
        };
        let p_a_dup = core_pack_api::Pin {
            name: Name::new("alpha"),
            version: core_pack_api::Version::new(1, 9, 0),
            hash: core_pack_api::ContentHash([9u8; 32]),
        };
        let p_b = core_pack_api::Pin {
            name: Name::new("beta"),
            version: core_pack_api::Version::new(1, 2, 0),
            hash: core_pack_api::ContentHash([2u8; 32]),
        };
        let canon = canonical_batch_upgrade_pins(&[p_b.clone(), p_a1.clone(), p_a_dup]);
        assert_eq!(canon, vec![p_a1.clone(), p_b.clone()]);
        assert!(is_canonical_batch_upgrade_pins(&canon));
        assert!(!is_canonical_batch_upgrade_pins(&[]));
        assert!(!is_canonical_batch_upgrade_pins(&[
            p_b.clone(),
            p_a1.clone()
        ]));

        // Single-pin batch digest must be domain-separated from single `PackInstall`.
        let single_install = OnceTarget::PackInstall { pin: p_a1.clone() }.digest();
        let single_batch = OnceTarget::PackAcceptNonWideningUpgrades {
            pins: vec![p_a1.clone()],
        }
        .digest();
        let two_batch = OnceTarget::PackAcceptNonWideningUpgrades {
            pins: canon.clone(),
        }
        .digest();
        assert_ne!(single_install, single_batch);
        assert_ne!(single_batch, two_batch);

        // Plain payload stays byte-identical to `InstallAct` alone; batch payload round-trips; garbage fails.
        let plain = encode_pack_install_payload(p_a1.clone(), None);
        assert_eq!(
            plain,
            postcard::to_allocvec(&core_pack::InstallAct { pin: p_a1.clone() }).unwrap()
        );
        assert_eq!(
            decode_pack_install_payload(&plain).unwrap(),
            (core_pack::InstallAct { pin: p_a1.clone() }, None)
        );

        let witness = PackBatchOnceWitness {
            once_id: tid("once-1"),
            pins: canon.clone(),
            close: true,
        };
        let with_witness = encode_pack_install_payload(p_a1.clone(), Some(&witness));
        assert_eq!(
            decode_pack_install_payload(&with_witness).unwrap(),
            (core_pack::InstallAct { pin: p_a1 }, Some(witness)),
        );
        let mut trailing = with_witness;
        trailing.push(0xAA);
        assert_eq!(
            decode_pack_install_payload(&trailing).unwrap_err().word,
            core_pack::words::NOT_PROVED
        );

        let close_payload = PackBatchOnceClose {
            once_id: tid("once-1"),
            pins: canon,
        };
        let encoded_close = encode_pack_batch_once_close_payload(&close_payload);
        assert_eq!(
            decode_pack_batch_once_close_payload(&encoded_close).unwrap(),
            close_payload
        );
        let mut trailing_close = encoded_close;
        trailing_close.push(0xBB);
        assert_eq!(
            decode_pack_batch_once_close_payload(&trailing_close)
                .unwrap_err()
                .word,
            core_pack::words::NOT_PROVED
        );
    }

    fn install_payload_codec_law() -> proofs_harness::Held {
        use proofs_harness::proptest::collection::{btree_map, btree_set, vec};
        use proofs_harness::proptest::prelude::any;
        use proofs_harness::{claim, hold};

        let pin = |idx: u8| core_pack_api::Pin {
            name: Name::parse(&format!("pack{}", idx % 4)).unwrap(),
            version: core_pack_api::Version::new(1, u32::from(idx), 0),
            hash: core_pack_api::ContentHash([idx; 32]),
        };
        let roles = ["member", "steward", "admin", "delegate"];
        let powers = ["pack0.read", "pack0.write", "pack1.read", "pack1.write"];
        let preset_map = btree_map(0..4usize, btree_set(0..4usize, 0..4), 0..4);
        let cases = (
            any::<u8>(),
            any::<bool>(),
            any::<bool>(),
            preset_map,
            vec(any::<u8>(), 0..24),
        );
        hold(
            "install payload round-trip, disjoint witness/presets framing, and unreadable-presets fallback",
            cases,
            |(pin_byte, with_witness, close, raw_presets, bad_tail)| {
                let p = pin(pin_byte);
                let witness = with_witness.then(|| PackBatchOnceWitness {
                    once_id: Id::of(Purpose::new("test.install.codec"), &[&[pin_byte]]),
                    pins: vec![p.clone()],
                    close,
                });
                let mut presets: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
                for (r_idx, p_idxs) in raw_presets {
                    let set: BTreeSet<Name> = p_idxs
                        .into_iter()
                        .map(|i| Name::parse(powers[i]).unwrap())
                        .collect();
                    presets.insert(Name::parse(roles[r_idx]).unwrap(), set);
                }
                let expected_presets: BTreeMap<Name, BTreeSet<Name>> = presets
                    .iter()
                    .filter(|(_, ps)| !ps.is_empty())
                    .map(|(r, ps)| (r.clone(), ps.clone()))
                    .collect();

                let encoded =
                    encode_pack_install_payload_with_presets(p.clone(), witness.as_ref(), &presets);
                if expected_presets.is_empty() {
                    claim(
                        encoded == encode_pack_install_payload(p.clone(), witness.as_ref()),
                        "empty presets must encode identically to pre-row-2 bytes",
                    )?;
                }
                let decoded = decode_pack_install_payload_full(&encoded)
                    .expect("encoded install payload decodes");
                claim(
                    decoded.act == core_pack::InstallAct { pin: p.clone() },
                    "pin round-trip",
                )?;
                claim(decoded.batch_once_witness == witness, "witness round-trip")?;
                claim(
                    decoded.role_presets == expected_presets,
                    "presets round-trip",
                )?;

                // CONDITION NOT READ: corrupted/unknown-version `b"PRP"` tail never refuses the
                // install and always decodes as empty presets, preserving pin and witness.
                let mut corrupted = encode_pack_install_payload(p.clone(), witness.as_ref());
                corrupted.extend_from_slice(PACK_INSTALL_PRESETS_MAGIC);
                corrupted.push(PACK_INSTALL_PRESETS_VERSION.wrapping_add(1));
                corrupted.extend_from_slice(&bad_tail);
                let fallback = decode_pack_install_payload_full(&corrupted)
                    .expect("unreadable presets section must not refuse install");
                claim(
                    fallback.act == core_pack::InstallAct { pin: p.clone() },
                    "fallback pin",
                )?;
                claim(fallback.batch_once_witness == witness, "fallback witness")?;
                claim(
                    fallback.role_presets.is_empty(),
                    "fallback presets must be empty",
                )?;

                if !expected_presets.is_empty() {
                    // Truncating any byte inside the v1 presets payload yields empty presets, never refusal.
                    let base_len = encode_pack_install_payload(p.clone(), witness.as_ref()).len()
                        + PACK_INSTALL_PRESETS_MAGIC.len();
                    let cut = base_len + (bad_tail.len() % (encoded.len() - base_len));
                    let truncated = decode_pack_install_payload_full(&encoded[..cut])
                        .expect("truncated presets section must not refuse install");
                    claim(
                        truncated.act == core_pack::InstallAct { pin: p.clone() },
                        "truncated pin",
                    )?;
                    claim(truncated.batch_once_witness == witness, "truncated witness")?;
                    claim(
                        truncated.role_presets.is_empty(),
                        "truncated presets must decode as empty",
                    )?;

                    // Pre-row-2 decoder (`7d47ebdafa`: InstallAct + optional PackBatchOnceWitness only)
                    // rejects any act carrying non-empty presets with `NOT_PROVED`.
                    let pre_row2_ok = postcard::take_from_bytes::<core_pack::InstallAct>(&encoded)
                        .ok()
                        .is_some_and(|(_, rest)| {
                            rest.is_empty()
                                || postcard::take_from_bytes::<PackBatchOnceWitness>(rest)
                                    .ok()
                                    .is_some_and(|(_, tail)| tail.is_empty())
                        });
                    claim(
                        !pre_row2_ok,
                        "pre-row-2 decoder must reject non-empty presets trailing bytes",
                    )?;
                }
                Ok(())
            },
        )
    }

    proofs_harness::join!(
        pack_install_payload_codec_holds_across_witnesses_and_corrupt_presets:
            install_payload_codec_law()
    );

    fn ordinary_role_presets_law() -> proofs_harness::Held {
        use core_pack_api::{
            BodyForm, Declaration, EffectDecl, RolePreset, Undo, VerbDecl, Version,
        };
        use proofs_harness::proptest::prelude::any;
        use proofs_harness::{claim, hold};

        let core = Declaration::new(core_pack::CORE, Version::new(1, 0, 0));
        let alpha = Name::new("alpha");
        let other = Name::new("other");
        let alpha_base = Name::new("alpha.base");
        let alpha_fx = Name::new("alpha.fx");
        let alpha_old_fx = Name::new("alpha.old_fx");
        let other_fx = Name::new("other.fx");
        let alpha_write = Name::new("alpha.write");
        let member = core_decls::grant::roles::MEMBER;
        let class = core_decls::checkin::classes::REVERSIBLE_WORK;

        let cases = (
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        );
        hold(
            "ordinary_role_presets_of uses decl alone for its own effects and pre-commit tables only for other packs",
            cases,
            |(
                old_own_guarded,
                new_own_guarded,
                other_guarded,
                verb_uses_own,
                verb_uses_other,
                preset_lists_power,
            )| {
                let mut other_decl = Declaration::new(other.clone(), Version::new(1, 0, 0));
                other_decl.body = BodyForm::None;
                other_decl.effects = vec![EffectDecl {
                    name: other_fx.clone(),
                    guarded: other_guarded,
                }];

                let build_alpha = |minor: u32, own_guarded: bool, include_old_fx: bool| {
                    let mut d = Declaration::new(alpha.clone(), Version::new(1, minor, 0));
                    d.body = BodyForm::Compiled;
                    d.effects = vec![
                        EffectDecl {
                            name: alpha_base.clone(),
                            guarded: false,
                        },
                        EffectDecl {
                            name: alpha_fx.clone(),
                            guarded: own_guarded,
                        },
                    ];
                    if include_old_fx {
                        d.effects.push(EffectDecl {
                            name: alpha_old_fx.clone(),
                            guarded: true,
                        });
                    }
                    let mut effects = vec![alpha_base.clone()];
                    if verb_uses_own {
                        effects.push(alpha_fx.clone());
                    }
                    if verb_uses_other {
                        effects.push(other_fx.clone());
                    }
                    d.verbs = vec![VerbDecl::write(
                        alpha_write.clone(),
                        alpha.clone(),
                        alpha.clone(),
                        class.clone(),
                        Undo::Unstated,
                        &effects,
                    )];
                    if preset_lists_power {
                        d.words.role_presets = vec![RolePreset {
                            role: member.clone(),
                            powers: vec![alpha_write.clone()],
                        }];
                    }
                    d
                };

                let old_decl = build_alpha(0, old_own_guarded, true);
                let new_decl = build_alpha(1, new_own_guarded, false);
                let pre_tables = core_pack::put_together(&core, &[other_decl.clone(), old_decl])
                    .expect("pre-commit tables");
                let post_tables = core_pack::put_together(&core, &[other_decl, new_decl.clone()])
                    .expect("post-commit tables");

                let from_pre = ordinary_role_presets_of(&new_decl, &pre_tables);
                let from_post = ordinary_role_presets_of(&new_decl, &post_tables);
                claim(
                    from_pre == from_post,
                    "pre-commit and post-commit tables must yield identical presets for new_decl",
                )?;
                claim(
                    from_pre == post_tables.role_presets,
                    "ordinary_role_presets_of must equal post-commit Tables::role_presets",
                )?;

                // Even if an unvalidated decl references an effect removed from decl.effects that
                // pre_tables still holds as guarded under decl.name, pre_tables must not leak it.
                let mut referencing_removed = new_decl;
                referencing_removed.verbs[0].effects = vec![alpha_old_fx.clone()];
                let removed_from_pre = ordinary_role_presets_of(&referencing_removed, &pre_tables);
                let expected_removed: BTreeMap<Name, BTreeSet<Name>> = if preset_lists_power {
                    [(member.clone(), [alpha_write.clone()].into_iter().collect())]
                        .into_iter()
                        .collect()
                } else {
                    BTreeMap::new()
                };
                claim(
                    removed_from_pre == expected_removed,
                    "stale own-pack effect in pre-commit tables must be ignored when absent from decl.effects",
                )?;
                Ok(())
            },
        )
    }

    proofs_harness::join!(
        ordinary_role_presets_of_matches_post_commit_tables_across_effect_states:
            ordinary_role_presets_law()
    );
}
