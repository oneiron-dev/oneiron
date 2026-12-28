//! Claim-setting proposal binding, atomic Check-in hold record, current-holder acceptance, and
//! holder-authority commit.
//!
//! Each held claim-setting proposal freezes the exact slot, before-state (value row version, value,
//! folded slot heads for `Sync::Vault`, mark, and bound source row version for row-scoped keys),
//! value or clear, proposer, proposer call chain, place, and grant basis in `gate.local` alongside
//! `HeldAct` and the independent Check-in ask. Accepting as a current holder revalidates every
//! binding and commits the edit through the Gate under the current holder's own authority, once.

use super::hands::{self, plain};
use super::held::HeldAct;
use super::nested::GateCalls;
use super::{
    AskedToRead, BodyOut, Flight, FromOuter, Stage, go_on, refuse, run_cut, sign, unstored,
};
use crate::Gate;
use crate::commit;
use crate::core_body::part_a::setting as setting_verbs;
use crate::core_body::part_b::checkin::AnswerArgs;
use crate::judge::setting_proposal::{
    ClaimSettingKind, SettingEditTarget, SettingProposalBasis, answerer_role,
    is_current_direct_holder, recognize_call, row_visible_to_holder_at,
};
use crate::judge::{self, Judged, ProvedActor};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CallId, CallReq, CoreFacts, HeldId, Origin, ReadState, Times};
use crate::verbs::VerbRow;
use crate::view::NarrowedView;
use core_base::fingerprint::{Fingerprinter, Id};
use core_base::register::{Name, Refusal};
use core_checkin::{
    Actor, AnswerGiven, AnswererNow, AskId, AskRow, Candidate, GuardedEffect, Here, Reply,
    SettledBy,
};
use core_decls::grant::Holder;
use core_decls::setting::{SetBy, SettingPlace, Sync, Value};
use core_grant::HolderPerson;
use core_pack_api::{ActContext, ActInput, InnerCall};
use core_people::{KeyState, PersonId, PersonKind, Presented, ProofKind, Proved};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, Marker, RowKey, View};
use core_scope::ParentChain;
use core_setting::{RowValue, SlotId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const SETTING_PROPOSAL_PREFIX: &[u8] = b"setting_proposal:";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BoundRow {
    pub(super) kind: Name,
    pub(super) row_key: RowKey,
    pub(super) row_version: Id,
    pub(super) row_place: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum ProposedChange {
    Set(Value),
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ApprovedBy {
    pub(super) person: PersonId,
    pub(super) proved: Proved,
    pub(super) at: Moment,
}

/// Gate-local record in `gate.local` binding a held claim-setting proposal to its exact target,
/// before-state, proposer, place, grant basis, and approving holder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SettingProposalRecord {
    pub(super) held: HeldId,
    pub(super) ask: AskId,
    pub(super) effect: Id,
    pub(super) call: CallId,
    pub(super) verb: Name,
    pub(super) key: Name,
    pub(super) key_owner: Name,
    pub(super) kind: ClaimSettingKind,
    pub(super) place: Place,
    pub(super) slot: SettingPlace,
    pub(super) row: Option<BoundRow>,
    pub(super) change: ProposedChange,
    pub(super) before_value_row_version: Option<Id>,
    pub(super) before_value_row: Option<RowValue>,
    pub(super) before_heads: Vec<Id>,
    pub(super) before_mark: SetBy,
    pub(super) proposer: PersonId,
    pub(super) proposer_chain: Vec<Holder>,
    pub(super) basis: SettingProposalBasis,
    pub(super) approved: Option<ApprovedBy>,
}

impl SettingProposalRecord {
    /// Deterministic digest over every immutable binding field (slot, before-state, value or clear,
    /// proposer, proposer chain, place, grant basis). Excludes `ask`, `effect`, and `approved`.
    pub(super) fn binding_digest(&self) -> Id {
        let mut fp = Fingerprinter::new(judge::PURPOSE_EFFECT);
        fp.part(b"setting_proposal.binding.v1");
        fp.part(&self.held.0.to_stored());
        fp.part(&self.call.0.to_stored());
        fp.part(self.verb.as_str().as_bytes());
        fp.part(self.key.as_str().as_bytes());
        fp.part(self.key_owner.as_str().as_bytes());
        fp.part(&postcard::to_allocvec(&self.kind).expect("kind encodes"));
        fp.part(&postcard::to_allocvec(&self.place).expect("place encodes"));
        fp.part(&postcard::to_allocvec(&self.slot).expect("slot encodes"));
        fp.part(&postcard::to_allocvec(&self.row).expect("bound row encodes"));
        fp.part(&postcard::to_allocvec(&self.change).expect("change encodes"));
        fp.part(
            &postcard::to_allocvec(&self.before_value_row_version).expect("before version encodes"),
        );
        fp.part(&postcard::to_allocvec(&self.before_value_row).expect("before row encodes"));
        fp.part(&postcard::to_allocvec(&self.before_heads).expect("before heads encode"));
        fp.part(&postcard::to_allocvec(&self.before_mark).expect("before mark encodes"));
        fp.part(&self.proposer.0.to_stored());
        fp.part(&postcard::to_allocvec(&self.proposer_chain).expect("proposer chain encodes"));
        fp.part(&postcard::to_allocvec(&self.basis).expect("grant basis encodes"));
        fp.finish()
    }
}

/// Cryptographically binds `base_effect` and the proposal's `binding_digest` into the Check-in
/// ask's `effect` using the existing `judge::PURPOSE_EFFECT` (preserving `core_declaration`).
pub(super) fn setting_proposal_effect(base_effect: Id, binding_digest: Id) -> Id {
    Id::of(
        judge::PURPOSE_EFFECT,
        &[
            b"setting_proposal.v1",
            &base_effect.to_stored(),
            &binding_digest.to_stored(),
        ],
    )
}

fn record_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(SETTING_PROPOSAL_PREFIX.len() + stored.len());
    key.extend_from_slice(SETTING_PROPOSAL_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

pub(super) fn read_record(view: &dyn View, id: &HeldId) -> Option<(SettingProposalRecord, Id)> {
    let row = view.get(&record_key(id))?;
    Some((row.read()?, row.version()))
}

pub(super) fn read_record_for_ask(
    view: &dyn View,
    ask: &AskRow,
) -> Option<(SettingProposalRecord, Id)> {
    let held_id = HeldId(ask.act.held_act);
    let (rec, ver) = read_record(view, &held_id)?;
    (rec.ask == ask.id && rec.effect == ask.act.effect).then_some((rec, ver))
}

pub(super) fn put_record(view: &dyn View, record: &SettingProposalRecord) -> Batch {
    let key = record_key(&record.held);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        record.place,
        record,
    ))
}

fn put_record_expected(record: &SettingProposalRecord, expected_version: Id) -> Batch {
    let key = record_key(&record.held);
    Batch::new()
        .expect(key.clone(), Expected::Version(expected_version))
        .put(Draft::of(
            key,
            crate::kinds::KIND_LOCAL,
            record.place,
            record,
        ))
}

#[inline(never)]
pub(super) fn clear_record(view: &dyn View, id: &HeldId) -> Batch {
    let key = record_key(id);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

pub(super) fn expected_effect(view: &dyn View, held: &HeldAct, base_effect: Id) -> Option<Id> {
    let (rec, _) = read_record(view, &held.id)?;
    (rec.ask == held.ask).then(|| setting_proposal_effect(base_effect, rec.binding_digest()))
}

/// Validates a claim-setting proposal on the proposer's narrowed view (ensuring unseen sources,
/// out-of-place slots, and invalid values are refused without opening an ask) and returns the
/// bound [`SettingProposalRecord`] and its cryptographic Check-in `effect`.
/// Computes only the bound Check-in `effect` id without returning `SettingProposalRecord` onto
/// `act_facts`'s stack frame.
#[inline(never)]
pub(super) fn bound_effect(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Id, Refusal> {
    prepare_binding(gate, read, f, judged).map(|(_, effect)| effect)
}

/// Non-inlined direct-commit power check for `judge_flight` on a resumed claim-setting proposal.
#[inline(never)]
pub(super) fn judge_direct_commit_power(
    read: &ReadState,
    verb: &core_pack_api::VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
) -> Result<judge::Power, Refusal> {
    let direct = judge::judge_power(read, verb, actor, for_whom, place)?;
    if direct.is_proposal_grant() {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "a proposal Grant cannot commit a claim-setting proposal",
        ));
    }
    Ok(direct)
}

#[inline(never)]
pub(super) fn prepare_binding(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<(SettingProposalRecord, Id), Refusal> {
    let standing = judged.power.setting_proposal().ok_or_else(|| {
        Refusal::new(
            crate::words::POWER_ENDED,
            "missing claim-setting proposal standing",
        )
    })?;
    let signer = sign::signer_for(gate, &read.folded, &judged.actor).map(|(_, public)| public);
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let core = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        grant_basis: judged.power.grant_basis.clone(),
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
    };
    let active_cut = run_cut::cut_for(read, f)?;
    let view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    let preflight = setting_verbs::preflight_proposal(
        &judged.verb.name,
        &judged.context(),
        &view,
        &f.input,
        &core,
    )?;
    if preflight.key != *standing.key() || preflight.value.as_ref() != standing.target().value() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the claim-setting proposal arguments disagreed with the judged target",
        ));
    }

    let value_rk = core_setting::value_row_key(&preflight.key, &preflight.slot);
    let before_row = read.snapshot.get(&value_rk);
    let before_value_row_version = before_row.as_ref().map(|r| r.version());
    let before_value_row = before_row
        .and_then(|r| r.read::<core_setting::ValueRow>())
        .map(|vr| vr.value);

    let sync_vault = standing.kind() == ClaimSettingKind::CoreVault
        && read.folded.rooted
        && read
            .tables
            .keys
            .get(&preflight.key)
            .is_some_and(|d| d.sync == Sync::Vault);
    let mut before_heads = if sync_vault {
        read.folded.setting.heads(&SlotId {
            key: preflight.key.clone(),
            place: preflight.slot,
        })
    } else {
        Vec::new()
    };
    before_heads.sort();
    let before_mark = judge::mark_of_key(read, &preflight.key)?;

    let bound_row = preflight.row.map(|r| BoundRow {
        kind: r.kind,
        row_key: r.row_key,
        row_version: r.row_version,
        row_place: r.row_place,
    });
    let change = match preflight.value {
        Some(v) => ProposedChange::Set(v),
        None => ProposedChange::Clear,
    };
    let held = judge::held_of(f.call);
    let base_effect = judge::effect_of(f.call, &judged.verb.name, &f.input, &judged.input.place);
    let mut record = SettingProposalRecord {
        held,
        ask: AskId(Id::of(judge::PURPOSE_EFFECT, &[b"pending"])),
        effect: base_effect,
        call: f.call,
        verb: judged.verb.name.clone(),
        key: preflight.key,
        key_owner: standing.key_owner().clone(),
        kind: standing.kind(),
        place: judged.input.place,
        slot: preflight.slot,
        row: bound_row,
        change,
        before_value_row_version,
        before_value_row,
        before_heads,
        before_mark,
        proposer: standing.proposer(),
        proposer_chain: judged.power.holders.clone(),
        basis: standing.basis().clone(),
        approved: None,
    };
    let bound_effect = setting_proposal_effect(base_effect, record.binding_digest());
    record.effect = bound_effect;
    Ok((record, bound_effect))
}

/// Code Mode (`CoreCalls::call_as_caller`) bridge for the four core Setting value-edit verbs on
/// recognized claim-setting keys.
///
/// Only admits calls that actually take the proposal path (or replay an existing call of that
/// inner id); never lets Code Mode execute a direct Setting write or touch unrelated keys.
#[inline(never)]
pub(super) fn try_call_as_caller(
    calls: &GateCalls<'_>,
    verb: &Name,
    input: &[u8],
) -> Option<InnerCall> {
    let holders = calls.caller_program_holders()?;
    let (placed_input, at) = match calls.placed_for_proposal(verb, input) {
        Ok(pair) => pair,
        Err(_) => return None,
    };

    // Peek with a shared borrow to check whether this targets a recognized claim-setting key
    // and whether it takes the proposal path (or replays an already-kept inner call).
    let action = {
        let Ok(gate) = calls.borrow_gate() else {
            return Some(InnerCall::Refused(Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )));
        };
        let read = gate.read_state(calls.proposal_times());
        let verb_row = read.verbs.get(verb)?;
        let act_input = postcard::from_bytes::<ActInput>(&placed_input).ok()?;
        recognize_call(&read, &verb_row.entry.decl, &act_input.args)?;

        let next_call = calls.peek_next_inner_call(verb, &placed_input);
        let next_held = judge::held_of(next_call);
        let is_replay = calls.is_dropped_held(&next_held)
            || commit::find_call(&read.snapshot, &next_call).is_some();
        if is_replay {
            Ok(true)
        } else if holders.len() == 1
            && holders[0]
                .as_person()
                .is_some_and(|p| core_grant::is_owner(p, &read.folded.grant, &read.folded.people))
        {
            Ok(false)
        } else {
            let place = at.unwrap_or_else(|| calls.proposal_place());
            let req = CallReq {
                call: next_call,
                verb: verb.clone(),
                input: placed_input.clone(),
                presented: Presented::OneMachine,
                for_whom: calls.proposal_for_whom(),
                place,
            };
            let input_read = match judge::read_input(&verb_row.entry.decl, &req) {
                Ok(ir) => ir,
                Err(r) => return Some(InnerCall::Refused(r)),
            };
            let carried = ProvedActor::Carried {
                outer: calls.proposal_outer(),
                first: holders[0],
                chain: holders.to_vec(),
                owner_grade: false,
                sign_in_alone: calls.proposal_sign_in_alone(),
            };
            match judge::judge_power_of_call(
                &read,
                &verb_row.entry.decl,
                &carried,
                calls.proposal_for_whom(),
                &input_read,
            ) {
                Ok(power) if power.is_setting_proposal() => Ok(true),
                Ok(_) => Ok(false),
                Err(r) => Err(r),
            }
        }
    };

    match action {
        Ok(true) => Some(calls.inner_act_as_program(verb, placed_input, holders.to_vec(), at)),
        Ok(false) => None,
        Err(r) => Some(InnerCall::Refused(r)),
    }
}

/// Non-inlined preflight for `body_would_answer` on `checkin.answer`: keeps `SettingProposalRecord`
/// off `body_would_answer`'s stack frame for ordinary calls while refusing invalid claim-setting
/// proposal answers immediately before Check-in can open a meta-ask.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn preflight_answer(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    grant_target: Option<&core_gate_read::opening::GrantChangeTarget>,
    ask: &AskRow,
) -> Result<(), Refusal> {
    let Some((record, record_version)) = read_record_for_ask(&read.snapshot, ask) else {
        return Ok(());
    };
    if grant_target.is_some() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a claim-setting proposal ask cannot carry a durable Grant target",
        ));
    }
    answer(
        gate,
        read,
        judged,
        f,
        cx,
        view,
        facts,
        args,
        ask,
        record,
        record_version,
        read.times,
    )
    .map(|_| ())
}

/// Non-inlined binding helper for `open_hold` so `SettingProposalRecord` stays off `open_hold`'s
/// stack frame for ordinary holds.
#[inline(never)]
pub(super) fn attach_record(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    expected_effect: Id,
    ask: AskId,
) -> Result<Batch, Refusal> {
    let (mut record, bound_effect) = prepare_binding(gate, read, f, judged)?;
    if bound_effect != expected_effect {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the claim-setting proposal binding changed before hold commit",
        ));
    }
    record.ask = ask;
    Ok(put_record(&read.snapshot, &record))
}

/// Non-inlined dispatch helper for `settle_handover::answer` so `SettingProposalRecord` stays off
/// `settle_handover::answer`'s stack frame for ordinary Check-in answers.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn try_answer(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    grant_target: Option<&core_gate_read::opening::GrantChangeTarget>,
    ask: &AskRow,
    times: Times,
) -> Option<Result<BodyOut, Refusal>> {
    let (record, record_version) = read_record_for_ask(&read.snapshot, ask)?;
    if grant_target.is_some() {
        return Some(Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a claim-setting proposal ask cannot carry a durable Grant target",
        )));
    }
    Some(answer(
        gate,
        read,
        judged,
        f,
        cx,
        view,
        facts,
        args,
        ask,
        record,
        record_version,
        times,
    ))
}

/// Real-door Check-in answer handler for claim-setting proposal asks (`checkin.answer`).
///
/// Denials settle ordinarily; approvals verify the answerer is a live, direct current holder (and
/// never the proposer or anyone on the proposer chain) and atomically record [`ApprovedBy`] on the
/// `gate.local` proposal record alongside Check-in's settlement.
#[allow(clippy::too_many_arguments)]
pub(super) fn answer(
    _gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    _f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    ask: &AskRow,
    record: SettingProposalRecord,
    record_version: Id,
    times: Times,
) -> Result<BodyOut, Refusal> {
    if record.ask != ask.id || record.effect != ask.act.effect || record.held.0 != ask.act.held_act
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the claim-setting proposal record does not match this Check-in ask",
        ));
    }

    match args.reply {
        Reply::StopAsking => {
            return Err(Refusal::new(
                core_checkin::words::STOP_ASKING_BY_ANSWER,
                "a claim-setting proposal cannot create a standing stop-asking rule",
            ));
        }
        Reply::ApproveAlways => {
            return Err(Refusal::new(
                core_checkin::words::PROOF_NOT_ACCEPTED,
                "a claim-setting proposal is approved once for the exact edit",
            ));
        }
        Reply::ApproveOnce | Reply::Deny => {}
    }

    let ProvedActor::Person(proved) = &judged.actor else {
        return Err(Refusal::new(
            core_checkin::words::NOT_ON_RUNG,
            "a claim-setting proposal must be answered directly by a current holder",
        ));
    };
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders.as_slice() != [holder] {
        return Err(Refusal::new(
            core_checkin::words::NOT_ON_RUNG,
            "a claim-setting proposal must be answered directly by a current holder acting for themselves",
        ));
    }
    if proved.person == record.proposer || record.proposer_chain.contains(&holder) {
        return Err(Refusal::new(
            core_checkin::words::OWN_ASK,
            "the proposer or a member of the proposal chain may not answer their own Setting proposal",
        ));
    }

    let is_owner = core_grant::is_owner(proved.person, &read.folded.grant, &read.folded.people);
    let chain = judge::parent_chain_of(read, &ask.act.place)
        .unwrap_or_else(|_| ParentChain::alone(ask.act.place));
    let can_see_row = is_owner
        || record.row.as_ref().is_none_or(|bound| {
            row_visible_to_holder_at(read, &holder, &record.place, &bound.row_key)
        });
    let holds_power = if args.reply.is_go() {
        let Some(target_verb) = read.verbs.get(&record.verb) else {
            return Err(Refusal::new(
                crate::words::NO_SUCH_VERB,
                format!("the proposed verb {} is no longer in force", record.verb),
            ));
        };
        is_current_direct_holder(
            read,
            &judged.actor,
            &target_verb.entry.decl,
            &record.place,
            &record.key,
            record.kind,
            &record.slot,
        )?;
        if !can_see_row {
            return Err(Refusal::new(
                core_setting::words::NO_ROW_THERE,
                "the approving holder cannot read the bound source row",
            ));
        }
        true
    } else if is_owner {
        true
    } else {
        can_see_row
            && read.verbs.get(&record.verb).is_some_and(|target_verb| {
                is_current_direct_holder(
                    read,
                    &judged.actor,
                    &target_verb.entry.decl,
                    &record.place,
                    &record.key,
                    record.kind,
                    &record.slot,
                )
                .is_ok()
            })
    };

    let actor = Actor {
        person: proved.person,
        kind: read
            .folded
            .people
            .kind(&proved.person)
            .unwrap_or(PersonKind::Human),
        role: answerer_role(read, proved.person, &record.place),
        is_owner,
    };
    let candidate = Candidate { actor, holds_power };
    let mut act_for_check = ask.act.clone();
    if !is_owner && holds_power && judge::mark_of_key(read, &record.key).ok() == Some(SetBy::Risky)
    {
        act_for_check
            .reaches
            .remove(&GuardedEffect::SecurityControlOff.name());
    }
    let rows = core_checkin::read_mode_rows(&read.snapshot);
    let defaults = core_checkin::shipped_role_defaults();
    let mut live_holders: BTreeSet<PersonId> =
        core_grant::owners(&read.folded.grant, &read.folded.people)
            .into_iter()
            .collect();
    if holds_power {
        live_holders.insert(proved.person);
    }
    let now = AnswererNow {
        may_answer: core_checkin::may_answer(&candidate, &act_for_check, &rows, &defaults, &chain),
        live_holders,
    };
    let given = AnswerGiven {
        ask: args.ask,
        by: proved.person,
        reply: args.reply,
        proof: args.proof,
        strength: hands::strength_of(&judged.actor),
        effect: args.effect,
    };
    let here = Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    };
    let outcome = core_checkin::answer_for(view, &given, &now, is_owner, &here)?;
    let output = postcard::to_allocvec(&outcome.settlement).map_err(|e| {
        Refusal::new(
            core_checkin::words::UNREADABLE,
            format!("could not encode Check-in settlement: {e}"),
        )
    })?;
    let bound = if args.reply == Reply::ApproveOnce
        && !outcome.batch.is_empty()
        && outcome
            .settlement
            .as_ref()
            .is_some_and(|s| s.reply == Reply::ApproveOnce)
    {
        let mut updated = record;
        updated.approved = Some(ApprovedBy {
            person: proved.person,
            proved: *proved,
            at: times.authority,
        });
        put_record_expected(&updated, record_version)
    } else {
        Batch::new()
    };
    let mut out = plain(output, outcome.batch, view);
    out.bound = bound;
    Ok(out)
}

/// Resumes an approved claim-setting proposal by revalidating every binding (ask settlement,
/// no self-promotion, live approving holder & key, live direct holder authority, signer
/// availability for `Sync::Vault`, registered key & shape, unchanged before-state & source row)
/// and committing the edit through the Gate as the current holder, once.
#[allow(clippy::too_many_arguments)]
/// Non-inlined dispatch helper for `resume_held_asked` so `SettingProposalRecord` stays off
/// `resume_held_asked`'s stack frame for ordinary held acts.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn try_resume(
    gate: &mut Gate,
    read: &ReadState,
    row: &HeldAct,
    version: Id,
    verb: &VerbRow,
    clear: &[Marker],
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> Option<CallAnswer> {
    let (record, record_version) = read_record(&read.snapshot, &row.id)?;
    Some(resume_setting_proposal(
        gate,
        read,
        row.clone(),
        version,
        record,
        record_version,
        verb.clone(),
        clear.to_vec(),
        times,
        asked,
    ))
}

#[inline(never)]
fn resume_setting_proposal(
    gate: &mut Gate,
    read: &ReadState,
    row: HeldAct,
    version: Id,
    record: SettingProposalRecord,
    record_version: Id,
    verb: VerbRow,
    clear: Vec<Marker>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return unstored(r);
    }

    let refusal_flight = Flight {
        call: row.call,
        row: verb.clone(),
        origin: row.origin.thaw(),
        actor: row.actor.thaw(),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: Some((row.clone(), version)),
        hold: None,
        clear: clear.clone(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::default(),
        heard: None,
        hooks_floor: None,
    };

    let holder_actor = match revalidate_at_resume(gate, read, &row, &record, &verb) {
        Ok(actor) => actor,
        Err(r) => return refuse(gate, &refusal_flight, None, r, Stage::Write, times),
    };

    let flight = Flight {
        call: row.call,
        row: verb,
        origin: Origin::Host,
        actor: holder_actor,
        request: row.request,
        input: row.input.clone(),
        place: record.place,
        for_whom: None,
        resumed: Some((row, version)),
        hold: None,
        clear,
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter {
            setting_proposal_commit: Some(Box::new((record, record_version))),
            ..FromOuter::default()
        },
        heard: None,
        hooks_floor: None,
    };
    go_on(gate, flight, times, asked)
}

fn revalidate_at_resume(
    gate: &Gate,
    read: &ReadState,
    row: &HeldAct,
    record: &SettingProposalRecord,
    verb: &VerbRow,
) -> Result<ProvedActor, Refusal> {
    let (ask, _) = core_checkin::read_ask(&read.snapshot, row.ask)?;
    if record.held != row.id
        || record.ask != row.ask
        || record.call != row.call
        || record.verb != row.verb
        || record.place != row.place
        || record.effect != row.effect
        || ask.act.held_act != row.id.0
        || ask.act.effect != row.effect
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the claim-setting proposal record does not match the held act or ask",
        ));
    }
    let base_effect = judge::effect_of(row.call, &row.verb, &row.input, &row.place);
    if setting_proposal_effect(base_effect, record.binding_digest()) != row.effect {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the claim-setting proposal binding digest no longer matches the approved effect",
        ));
    }
    let Some(settlement) = &ask.settlement else {
        return Err(Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the claim-setting proposal ask has no settlement",
        ));
    };
    if settlement.reply != Reply::ApproveOnce || settlement.how != SettledBy::Answer {
        return Err(Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the claim-setting proposal ask was not approved once by a direct holder answer",
        ));
    }
    let Some(approved) = &record.approved else {
        return Err(Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the claim-setting proposal has no recorded current-holder approval",
        ));
    };
    if settlement.by.as_slice() != [approved.person] {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the Check-in settlement approver disagrees with the recorded holder approval",
        ));
    }
    if approved.person == record.proposer
        || record
            .proposer_chain
            .contains(&Holder::person(approved.person))
        || ask.never_answers.contains(&approved.person.0)
    {
        return Err(Refusal::new(
            core_checkin::words::OWN_ASK,
            "the proposer or a member of the proposal chain may not commit their own Setting proposal",
        ));
    }

    // Revalidate the approving holder's identity and key standing NOW.
    let people = &read.folded.people;
    if !people.is_in(&approved.person)
        || !matches!(
            people.kind(&approved.person),
            Some(PersonKind::Human | PersonKind::Agent)
        )
    {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "the approving holder is no longer in the vault",
        ));
    }
    if let ProofKind::Key { key, class } = approved.proved.kind {
        let Some(key_rec) = people.key_record(&key) else {
            return Err(Refusal::new(
                crate::words::POWER_ENDED,
                "the approving holder's key is no longer bound in People",
            ));
        };
        if people.person_of_key(&key) != Some(approved.person)
            || key_rec.state != KeyState::With
            || key_rec.class != class
            || (approved.proved.owner_grade && !key_rec.owner_grade)
        {
            return Err(Refusal::new(
                crate::words::POWER_ENDED,
                "the approving holder's key is no longer live at the required grade",
            ));
        }
    }

    // Revalidate the key registration, shape, and decoded input.
    let act_input: ActInput = postcard::from_bytes(&row.input).map_err(|_| {
        Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held claim-setting proposal input cannot be decoded",
        )
    })?;
    let Some((kind, owner, target)) = recognize_call(read, &verb.entry.decl, &act_input.args)
    else {
        return Err(Refusal::new(
            crate::words::STALE,
            "the proposed Setting key is no longer a recognized registered claim-setting key",
        ));
    };
    let expected_change = match target.value() {
        Some(v) => ProposedChange::Set(v.clone()),
        None => ProposedChange::Clear,
    };
    if kind != record.kind
        || owner != record.key_owner
        || *target.key() != record.key
        || expected_change != record.change
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held claim-setting proposal target disagrees with its bound record",
        ));
    }
    match (&target, &record.row) {
        (
            SettingEditTarget::SetAtRow {
                kind: rk,
                row: rkey,
                person: None,
                ..
            }
            | SettingEditTarget::ClearAtRow {
                kind: rk,
                row: rkey,
                person: None,
                ..
            },
            Some(bound),
        ) if *rk == bound.kind && *rkey == bound.row_key => {}
        (SettingEditTarget::Set { place, .. } | SettingEditTarget::Clear { place, .. }, None)
            if *place == record.slot => {}
        _ => {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the held claim-setting proposal slot disagrees with its bound record",
            ));
        }
    }

    // Revalidate the exact before-state (staleness check).
    if judge::mark_of_key(read, &record.key)? != record.before_mark {
        return Err(Refusal::new(
            crate::words::STALE,
            "the Setting key mark changed since the proposal was made",
        ));
    }
    let value_rk = core_setting::value_row_key(&record.key, &record.slot);
    let current_row = read.snapshot.get(&value_rk);
    let current_ver = current_row.as_ref().map(|r| r.version());
    let current_val = current_row
        .and_then(|r| r.read::<core_setting::ValueRow>())
        .map(|vr| vr.value);
    if current_ver != record.before_value_row_version || current_val != record.before_value_row {
        return Err(Refusal::new(
            crate::words::STALE,
            "the Setting slot changed since the proposal was made",
        ));
    }
    let sync_vault = record.kind == ClaimSettingKind::CoreVault
        && read.folded.rooted
        && read
            .tables
            .keys
            .get(&record.key)
            .is_some_and(|d| d.sync == Sync::Vault);
    if sync_vault {
        let mut current_heads = read.folded.setting.heads(&SlotId {
            key: record.key.clone(),
            place: record.slot,
        });
        current_heads.sort();
        if current_heads != record.before_heads {
            return Err(Refusal::new(
                crate::words::STALE,
                "the signed Vault Setting slot heads changed since the proposal was made",
            ));
        }
    }
    if let Some(bound) = &record.row {
        let Some(src_row) = read.snapshot.get(&bound.row_key) else {
            return Err(Refusal::new(
                crate::words::STALE,
                "the proposed source row no longer exists",
            ));
        };
        if src_row.kind != bound.kind
            || src_row.place != bound.row_place
            || src_row.version() != bound.row_version
        {
            return Err(Refusal::new(
                crate::words::STALE,
                "the proposed source row changed since the proposal was made",
            ));
        }
        let (_, resolved_slot) = core_setting::slot_at_row(
            &read.tables.keys,
            &record.key,
            &bound.kind,
            &bound.row_key,
            Some(&src_row),
            None,
            None,
        )?;
        if resolved_slot != record.slot {
            return Err(Refusal::new(
                crate::words::STALE,
                "the proposed source row no longer resolves to the bound Setting slot",
            ));
        }
    }

    // Revalidate current direct holder authority NOW (against live mark & live Grants).
    let holder_actor = ProvedActor::Person(approved.proved);
    is_current_direct_holder(
        read,
        &holder_actor,
        &verb.entry.decl,
        &record.place,
        &record.key,
        record.kind,
        &record.slot,
    )?;
    if let Some(bound) = &record.row
        && !core_grant::is_owner(approved.person, &read.folded.grant, &read.folded.people)
        && !row_visible_to_holder_at(
            read,
            &Holder::person(approved.person),
            &record.place,
            &bound.row_key,
        )
    {
        return Err(Refusal::new(
            core_setting::words::NO_ROW_THERE,
            "the approving holder can no longer read the bound source row",
        ));
    }

    // For a signed Vault Setting edit in a rooted vault, verify the approving holder's signing
    // key is actually available on this machine (clean signer-loss refusal instead of hanging).
    if sync_vault && sign::signer_for(gate, &read.folded, &holder_actor).is_none() {
        return Err(Refusal::new(
            crate::words::NO_KEY_HERE,
            "the approving holder's signing key is not kept on this machine to sign the Vault Setting change",
        ));
    }

    Ok(holder_actor)
}

/// Commit-time optimistic pins for a resumed claim-setting proposal: pins the Setting value row
/// before-state, pins the bound source row version (if any), and atomically deletes the
/// `gate.local` proposal record at its exact approved version.
#[inline(never)]
pub(super) fn commit_pins(
    read: &ReadState,
    record: &SettingProposalRecord,
    record_version: Id,
) -> Result<Batch, Refusal> {
    let value_rk = core_setting::value_row_key(&record.key, &record.slot);
    let current_ver = read.snapshot.get(&value_rk).map(|r| r.version());
    if current_ver != record.before_value_row_version {
        return Err(Refusal::new(
            crate::words::STALE,
            "the Setting slot changed before commit",
        ));
    }
    let expected_val = match record.before_value_row_version {
        Some(v) => Expected::Version(v),
        None => Expected::Absent,
    };
    let mut batch = Batch::new().expect(value_rk, expected_val);
    if let Some(bound) = &record.row {
        let Some(src_row) = read.snapshot.get(&bound.row_key) else {
            return Err(Refusal::new(
                crate::words::STALE,
                "the proposed source row disappeared before commit",
            ));
        };
        if src_row.version() != bound.row_version {
            return Err(Refusal::new(
                crate::words::STALE,
                "the proposed source row changed before commit",
            ));
        }
        batch = batch.expect(bound.row_key.clone(), Expected::Version(bound.row_version));
    }
    let prop_key = record_key(&record.held);
    batch = batch
        .expect(prop_key.clone(), Expected::Version(record_version))
        .delete(prop_key);
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::setting::{
        CLEAR, Change, MOVE_MARK, MarkMove, READ, RowSlot, RowSlotValue, SET, Slot, ValueInForce,
    };
    use crate::core_body::part_b::checkin::{ANSWER, OPEN_ASKS, OpenAskSeen};
    use crate::core_body::part_b::grant::GIVE;
    use crate::core_body::part_b::people::{
        self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited,
    };
    use crate::host::Ports;
    use crate::judge::setting_proposal::{
        MEMORY_CLAIM_ADMISSION, MEMORY_SOURCE_LEVELS, decode_edit_target,
    };
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::TickBudget;
    use crate::types::ReceiptEnd;
    use core_checkin::{ProofKind as CheckinProof, Reply};
    use core_decls::grant::{EndChoice, Give, GrantKind, Reach, powers};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue};
    use core_people::KeyClass;
    use core_people::acts::{PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::proof::PURPOSE_CALLER_PROOF;
    use core_secret::{KeyHandle, Keystore};
    use core_setting::{ChangeRow, SlotRead, TABLE_CHANGE};
    use serde::{Serialize, de::DeserializeOwned};
    use std::sync::Arc;

    struct Harness {
        gate: Gate,
        device: Keystore,
        seq: u64,
        time: u64,
    }

    impl Harness {
        fn open_with_core_claim_keys() -> Self {
            let t0 = Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            };
            let gate = Gate::open(OpenArgs {
                store: StoreAt::InMemory,
                keystore: Keystore::in_memory(),
                compiled: Vec::new(),
                bodies: Vec::new(),
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".to_string(),
                times: t0,
            })
            .expect("rooted gate opens");
            let mut h = Self {
                gate,
                device: Keystore::in_memory(),
                seq: 0,
                time: 1_100,
            };
            // Drain the initial `pack.rebuild_verb_table` marker from `first_commit` before
            // installing the test-only claim-setting keys into `gate.tables`.
            let _ = h.tick_all();
            h.install_core_claim_keys();
            h
        }

        fn install_core_claim_keys(&mut self) {
            let mut core = crate::tables::core_decl().expect("core decl");
            core.keys.push(
                KeyDecl::new(
                    MEMORY_SOURCE_LEVELS,
                    Value::Name(Name::new("standard")),
                    Value::Name(Name::new("untrusted")),
                    CompareRule::NotComparable,
                )
                .at(&[PlaceKind::Vault])
                .sync(Sync::Vault),
            );
            core.keys.push(
                KeyDecl::new(
                    MEMORY_CLAIM_ADMISSION,
                    Value::Name(Name::new("propose")),
                    Value::Name(Name::new("propose")),
                    CompareRule::NotComparable,
                )
                .at(&[PlaceKind::Vault])
                .sync(Sync::Vault),
            );
            self.gate.tables =
                Arc::new(crate::tables::put_together(&core, &[]).expect("tables with claim keys"));
            let batch = core_setting::keys_new_in_build(
                &self.gate.store.snapshot(),
                &self.gate.tables.keys,
            )
            .expect("accepted defaults for test claim keys");
            if !batch.is_empty() {
                let (call, times) = self.next_call("install.claim.keys");
                let plan = crate::open::plan_of(
                    call,
                    Name::new("gate.open"),
                    Holder::machine(self.gate.machine),
                    Origin::Host,
                    ReceiptEnd::Applied,
                    batch,
                );
                commit::commit_at(&mut self.gate, plan, times).expect("commit accepted defaults");
            }
        }

        fn next_call(&mut self, tag: &str) -> (CallId, Times) {
            self.seq += 1;
            self.time += 10;
            let call = CallId::of(&[tag.as_bytes(), &self.seq.to_le_bytes()]);
            let times = Times {
                recording: Moment(self.time),
                authority: Moment(self.time),
            };
            (call, times)
        }

        fn frame<T: Serialize>(args: &T) -> Vec<u8> {
            ActInput {
                args: postcard::to_allocvec(args).expect("args encode"),
                ..Default::default()
            }
            .encode()
        }

        fn owner_call<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
            let (call, times) = self.next_call(verb.as_str());
            let presented = self
                .gate
                .present_signing_key(call, times)
                .expect("owner key present");
            self.gate.call(
                CallReq {
                    call,
                    verb,
                    input: Self::frame(args),
                    presented,
                    for_whom: None,
                    place,
                },
                times,
            )
        }

        fn owner_done<T: Serialize, O: DeserializeOwned>(
            &mut self,
            verb: Name,
            args: &T,
            place: Place,
        ) -> O {
            match self.owner_call(verb.clone(), args, place) {
                CallAnswer::Done { output, receipt } => {
                    assert_eq!(receipt.verb, verb);
                    postcard::from_bytes(&output).expect("output decodes")
                }
                other => panic!("expected Done for {verb}, got {other:?}"),
            }
        }

        fn call_as<T: Serialize>(
            &mut self,
            key: &KeyHandle,
            verb: Name,
            args: &T,
            place: Place,
        ) -> CallAnswer {
            let (call, times) = self.next_call(verb.as_str());
            self.call_as_id(call, times, key, verb, args, place)
        }

        fn call_as_id<T: Serialize>(
            &mut self,
            call: CallId,
            times: Times,
            key: &KeyHandle,
            verb: Name,
            args: &T,
            place: Place,
        ) -> CallAnswer {
            let challenge = self.gate.challenge_for(call, times);
            let public = self.device.public(key).expect("device public key");
            let signature = self
                .device
                .sign(key, PURPOSE_CALLER_PROOF, &challenge.message())
                .expect("device signs caller proof");
            self.gate.call(
                CallReq {
                    call,
                    verb,
                    input: Self::frame(args),
                    presented: Presented::Key {
                        key: public,
                        signature,
                    },
                    for_whom: None,
                    place,
                },
                times,
            )
        }

        fn let_in(&mut self, label: &str) -> (PersonId, KeyHandle) {
            self.let_in_kind(label, PersonKind::Human)
        }

        fn let_in_agent(&mut self, label: &str) -> (PersonId, KeyHandle) {
            self.let_in_kind(label, PersonKind::Agent)
        }

        fn let_in_kind(&mut self, label: &str, kind: PersonKind) -> (PersonId, KeyHandle) {
            let place = core_vault::log::log_place();
            let invited: Invited = self.owner_done(
                people_verbs::INVITE,
                &InviteArgs {
                    kind,
                    label: label.into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                },
                place,
            );
            let _: Vec<u8> = match self.owner_call(
                people_verbs::ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                place,
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("accept failed: {other:?}"),
            };
            let vault = self.gate.folded.vault.vault();
            let key = self.device.generate();
            let public = self.device.public(&key).expect("public");
            let possession = self
                .device
                .sign(
                    &key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(vault, invited.person, public, KeyClass::Device),
                )
                .expect("possession signs");
            let enrol = self.owner_call(
                people_verbs::ENROL_KEY,
                &EnrolKeyArgs {
                    person: invited.person,
                    key: public,
                    class: KeyClass::Device,
                    possession: Some(possession),
                },
                place,
            );
            self.confirm_if_held(enrol);
            (invited.person, key)
        }

        fn give(&mut self, person: PersonId, powers: &[Name], reach: Reach, kind: GrantKind) -> Id {
            let place = core_vault::log::log_place();
            let before: Vec<Id> = self.gate.folded.grant.all().map(|(g, _)| g.id.0).collect();
            let give = Give::new(
                Holder::person(person),
                None,
                powers.iter().cloned().collect(),
                reach,
                kind,
            );
            let ans = self.owner_call(GIVE, &give, place);
            self.confirm_if_held(ans);
            self.gate
                .folded
                .grant
                .all()
                .map(|(g, _)| g.id.0)
                .find(|id| !before.contains(id))
                .expect("new grant id present")
        }

        fn open_asks(&mut self) -> Vec<OpenAskSeen> {
            self.owner_done(OPEN_ASKS, &(), core_vault::log::log_place())
        }

        fn find_ask(&mut self, held: HeldId) -> OpenAskSeen {
            let asks = self.open_asks();
            asks.into_iter()
                .find(|a| a.ask == AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()]))
                .unwrap_or_else(|| panic!("no open ask for {held:?}"))
        }

        fn owner_answer_ask(&mut self, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
            self.owner_call(
                ANSWER,
                &AnswerArgs {
                    ask: ask.ask,
                    reply,
                    proof: CheckinProof::ConfirmByHand,
                    effect: ask.effect,
                },
                core_vault::log::log_place(),
            )
        }

        fn tick_all(&mut self) -> Vec<crate::types::Receipt> {
            let mut receipts = Vec::new();
            for _ in 0..8 {
                self.time += 10;
                let report = self.gate.tick(
                    Times {
                        recording: Moment(self.time),
                        authority: Moment(self.time),
                    },
                    TickBudget::default(),
                );
                receipts.extend(report.receipts);
            }
            receipts
        }

        fn confirm_if_held(&mut self, ans: CallAnswer) {
            match ans {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { held, .. } => {
                    let ask = self.find_ask(held);
                    assert!(matches!(
                        self.owner_answer_ask(&ask, Reply::ApproveOnce),
                        CallAnswer::Done { .. }
                    ));
                    let receipts = self.tick_all();
                    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::Applied));
                }
                other => panic!("unexpected answer: {other:?}"),
            }
        }

        fn read_vault_setting(&mut self, key: Name) -> Value {
            let v: ValueInForce = self.owner_done(READ, &key, core_vault::log::log_place());
            v.value
        }

        fn refolded_vault_setting(&self, key: Name) -> Option<SlotRead> {
            let read = self.gate.read_state(Times {
                recording: Moment(self.time),
                authority: Moment(self.time),
            });
            let step = crate::fold::refold(&read, 0).expect("refold from 0 succeeds");
            let slot = SlotId {
                key,
                place: SettingPlace::Vault,
            };
            step.next
                .setting
                .read(&slot, &self.gate.tables.keys, &SlotRead::NoRow)
                .map(|(r, _)| r)
        }

        fn setting_changes(&self, key: &Name) -> Vec<ChangeRow> {
            self.gate
                .store
                .snapshot()
                .scan(&TABLE_CHANGE, &[])
                .into_iter()
                .filter_map(|(_, row)| row.read_in_form::<ChangeRow>().ok())
                .filter(|c| &c.key == key)
                .collect()
        }
    }

    #[test]
    fn wire_decode_matches_setting_body_types_exactly() {
        let sv = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("trusted")),
        };
        let bytes = postcard::to_allocvec(&sv).unwrap();
        assert_eq!(
            decode_edit_target(&SET, &bytes),
            Some(SettingEditTarget::Set {
                key: sv.key,
                place: sv.place,
                value: sv.value,
            })
        );

        let slot = Slot {
            key: MEMORY_CLAIM_ADMISSION,
            place: SettingPlace::Vault,
        };
        let bytes = postcard::to_allocvec(&slot).unwrap();
        assert_eq!(
            decode_edit_target(&CLEAR, &bytes),
            Some(SettingEditTarget::Clear {
                key: slot.key,
                place: slot.place,
            })
        );

        let rk = RowKey::new(Name::new("sources.source"), b"row-1".to_vec());
        let rsv = RowSlotValue {
            at: RowSlot {
                key: Name::new("sources.source.level"),
                kind: Name::new("sources.source"),
                row: rk.clone(),
                person: None,
            },
            value: Value::Name(Name::new("trusted")),
        };
        let bytes = postcard::to_allocvec(&rsv).unwrap();
        assert_eq!(
            decode_edit_target(&setting_verbs::SET_AT_ROW, &bytes),
            Some(SettingEditTarget::SetAtRow {
                key: rsv.at.key.clone(),
                kind: rsv.at.kind.clone(),
                row: rsv.at.row.clone(),
                person: None,
                value: rsv.value.clone(),
            })
        );

        let rs = RowSlot {
            key: Name::new("sources.source.level"),
            kind: Name::new("sources.source"),
            row: rk,
            person: None,
        };
        let bytes = postcard::to_allocvec(&rs).unwrap();
        assert_eq!(
            decode_edit_target(&setting_verbs::CLEAR_AT_ROW, &bytes),
            Some(SettingEditTarget::ClearAtRow {
                key: rs.key,
                kind: rs.kind,
                row: rs.row,
                person: None,
            })
        );
    }

    #[test]
    fn core_vault_claim_keys_propose_set_and_clear_and_refold_under_normal_and_risky_marks() {
        let mut h = Harness::open_with_core_claim_keys();
        let place = core_vault::log::log_place();

        // Non-holder with only READ at Vault (no setting.set).
        let (proposer, proposer_key) = h.let_in("proposer");
        h.give(
            proposer,
            &[powers::READ, ANSWER],
            Reach::Vault,
            GrantKind::Ordinary,
        );

        // 1. Normal mark (default per Amended Reading Line): propose setting memory.source_levels -> trusted.
        let set_args = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("trusted")),
        };
        let ans = h.call_as(&proposer_key, SET, &set_args, place);
        let CallAnswer::Held { held, receipt } = ans else {
            panic!("expected Held for non-holder proposing memory.source_levels, got {ans:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert_eq!(
            h.read_vault_setting(MEMORY_SOURCE_LEVELS),
            Value::Name(Name::new("standard"))
        );

        // Matching ask is visible to Owner; StopAsking is refused; proposer cannot self-approve.
        let ask = h.find_ask(held);
        assert_eq!(ask.verb, Some(SET));
        let stop = h.owner_answer_ask(&ask, Reply::StopAsking);
        assert!(matches!(
            stop,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_checkin::words::STOP_ASKING_BY_ANSWER
        ));
        let self_ans = h.call_as(
            &proposer_key,
            ANSWER,
            &AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof: CheckinProof::ConfirmByHand,
                effect: ask.effect,
            },
            place,
        );
        assert!(matches!(
            self_ans,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_checkin::words::OWN_ASK
        ));

        // A world-scoped delegate (holds `setting.set` at `place` only, NOT `Reach::Vault`) cannot
        // approve a `Sync::Vault` Normal-mark proposal, because `fold_setting` requires `Reach::Vault`.
        let (world_only, world_only_key) = h.let_in("world-only-delegate");
        h.give(
            world_only,
            &[SET, powers::READ, ANSWER],
            Reach::At(place),
            GrantKind::Ordinary,
        );
        let world_ans = h.call_as(
            &world_only_key,
            ANSWER,
            &AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof: CheckinProof::ConfirmByHand,
                effect: ask.effect,
            },
            place,
        );
        assert!(matches!(
            world_ans,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_grant::words::MISSING_POWER
        ));

        // Owner accepts -> signed Vault act lands, refold restores `trusted`, setting.change recorded.
        let before_acts = core_vault::log::acts(&h.gate.store.snapshot())
            .into_iter()
            .filter(|a| a.body.kind == core_setting::ACT_SET)
            .count();
        assert!(matches!(
            h.owner_answer_ask(&ask, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == SET && r.end == ReceiptEnd::Applied),
            "expected Applied receipt: {receipts:?}"
        );
        assert_eq!(
            h.read_vault_setting(MEMORY_SOURCE_LEVELS),
            Value::Name(Name::new("trusted"))
        );
        assert_eq!(
            h.refolded_vault_setting(MEMORY_SOURCE_LEVELS),
            Some(SlotRead::Value(Value::Name(Name::new("trusted"))))
        );
        let after_acts = core_vault::log::acts(&h.gate.store.snapshot())
            .into_iter()
            .filter(|a| a.body.kind == core_setting::ACT_SET)
            .count();
        assert_eq!(after_acts, before_acts + 1, "signed Vault ACT_SET appended");
        assert!(!h.setting_changes(&MEMORY_SOURCE_LEVELS).is_empty());

        // 2. Propose setting.clear on memory.source_levels -> Owner accepts -> clears back to default.
        let clear_args = Slot {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
        };
        let CallAnswer::Held { held, receipt } =
            h.call_as(&proposer_key, CLEAR, &clear_args, place)
        else {
            panic!("expected Held for non-holder proposing setting.clear");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        let ask = h.find_ask(held);
        assert_eq!(ask.verb, Some(CLEAR));
        assert!(matches!(
            h.owner_answer_ask(&ask, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == CLEAR && r.end == ReceiptEnd::Applied)
        );
        assert_eq!(
            h.read_vault_setting(MEMORY_SOURCE_LEVELS),
            Value::Name(Name::new("standard"))
        );
        assert_eq!(
            h.refolded_vault_setting(MEMORY_SOURCE_LEVELS),
            Some(SlotRead::NoRow)
        );

        // 3. Move memory.claim_admission to Risky; test broad-set-only proposal + Owner direct path.
        let move_ans = h.owner_call(
            MOVE_MARK,
            &MarkMove {
                key: MEMORY_CLAIM_ADMISSION,
                to: SetBy::Risky,
            },
            place,
        );
        h.confirm_if_held(move_ans);

        let (broad, broad_key) = h.let_in("broad-set-only");
        h.give(
            broad,
            &[SET, powers::READ],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let adm_args = SlotValue {
            key: MEMORY_CLAIM_ADMISSION,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("admit")),
        };
        let CallAnswer::Held { held, receipt } = h.call_as(&broad_key, SET, &adm_args, place)
        else {
            panic!(
                "broad setting.set on Risky memory.claim_admission must hold, not refuse or apply"
            );
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        let ask = h.find_ask(held);

        // Another broad-set-only member CANNOT approve the Risky proposal.
        let (other_broad, other_broad_key) = h.let_in("other-broad");
        h.give(
            other_broad,
            &[SET, powers::READ, ANSWER],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let bad_approve = h.call_as(
            &other_broad_key,
            ANSWER,
            &AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof: CheckinProof::ConfirmByHand,
                effect: ask.effect,
            },
            place,
        );
        assert!(matches!(
            bad_approve,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_setting::words::RISKY_NEEDS_OWNER
        ));

        // Owner accepts -> signed Vault act lands and refolds.
        assert!(matches!(
            h.owner_answer_ask(&ask, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == SET && r.end == ReceiptEnd::Applied)
        );
        assert_eq!(
            h.read_vault_setting(MEMORY_CLAIM_ADMISSION),
            Value::Name(Name::new("admit"))
        );
        assert_eq!(
            h.refolded_vault_setting(MEMORY_CLAIM_ADMISSION),
            Some(SlotRead::Value(Value::Name(Name::new("admit"))))
        );

        // 4. Owner direct path remains immediate in both directions (Risky key, signed Vault change).
        let direct_back: Change = h.owner_done(
            SET,
            &SlotValue {
                key: MEMORY_CLAIM_ADMISSION,
                place: SettingPlace::Vault,
                value: Value::Name(Name::new("propose")),
            },
            place,
        );
        assert!(direct_back.signed, "Vault setting edit is signed");
        assert_eq!(
            h.read_vault_setting(MEMORY_CLAIM_ADMISSION),
            Value::Name(Name::new("propose"))
        );
    }

    #[test]
    fn core_vault_proposal_handles_stale_heads_decline_replay_and_signer_loss() {
        let mut h = Harness::open_with_core_claim_keys();
        let place = core_vault::log::log_place();

        let (proposer, proposer_key) = h.let_in_agent("proposer");
        h.give(
            proposer,
            &[SET, powers::READ],
            Reach::Vault,
            GrantKind::Proposal {
                end: EndChoice::Never,
            },
        );

        // A. Stale Vault heads: propose, then Owner edits directly, then Owner accepts -> refused gate.stale.
        let p1 = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("trusted")),
        };
        let ans_stale = h.call_as(&proposer_key, SET, &p1, place);
        let CallAnswer::Held {
            held: held_stale, ..
        } = ans_stale
        else {
            panic!("expected Held for GrantKind::Proposal caller, got {ans_stale:?}");
        };
        let ask_stale = h.find_ask(held_stale);

        // Owner directly sets a newer value before accepting the older proposal.
        let _: Change = h.owner_done(
            SET,
            &SlotValue {
                key: MEMORY_SOURCE_LEVELS,
                place: SettingPlace::Vault,
                value: Value::Name(Name::new("untrusted")),
            },
            place,
        );
        assert!(matches!(
            h.owner_answer_ask(&ask_stale, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(
            receipts
                .iter()
                .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(crate::words::STALE)),
            "expected STALE refusal receipt: {receipts:?}"
        );
        assert_eq!(
            h.read_vault_setting(MEMORY_SOURCE_LEVELS),
            Value::Name(Name::new("untrusted")),
            "newer value must be preserved"
        );

        // B. Declined ask -> dropped on tick, value unchanged.
        let p2 = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("trusted")),
        };
        let CallAnswer::Held {
            held: held_deny, ..
        } = h.call_as(&proposer_key, SET, &p2, place)
        else {
            panic!("expected Held");
        };
        let ask_deny = h.find_ask(held_deny);
        assert!(matches!(
            h.owner_answer_ask(&ask_deny, Reply::Deny),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(
            receipts.iter().any(|r| {
                r.end == ReceiptEnd::Dropped && r.word == Some(Name::new("gate.ask_denied"))
            }),
            "denied ask drops with gate.ask_denied receipt: {receipts:?}"
        );
        assert_eq!(
            h.read_vault_setting(MEMORY_SOURCE_LEVELS),
            Value::Name(Name::new("untrusted"))
        );

        // C. Replayed ask / repeated CallId never applies twice.
        let (replay_call, replay_times) = h.next_call("replay.setting.set");
        let p3 = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("trusted")),
        };
        let CallAnswer::Held {
            held: held_replay, ..
        } = h.call_as_id(replay_call, replay_times, &proposer_key, SET, &p3, place)
        else {
            panic!("expected Held");
        };
        let ask_replay = h.find_ask(held_replay);
        assert!(matches!(
            h.owner_answer_ask(&ask_replay, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        let receipts = h.tick_all();
        assert!(receipts.iter().any(|r| r.end == ReceiptEnd::Applied));
        let count_after_first = core_vault::log::acts(&h.gate.store.snapshot())
            .into_iter()
            .filter(|a| a.body.kind == core_setting::ACT_SET)
            .count();

        // Second answer replay + second resume + repeated CallId do NOT apply again.
        let _ = h.owner_answer_ask(&ask_replay, Reply::ApproveOnce);
        let _ = h.tick_all();
        let repeated = h.call_as_id(replay_call, replay_times, &proposer_key, SET, &p3, place);
        assert!(matches!(
            repeated,
            CallAnswer::Done { .. } | CallAnswer::Refused { .. }
        ));
        let count_after_replay = core_vault::log::acts(&h.gate.store.snapshot())
            .into_iter()
            .filter(|a| a.body.kind == core_setting::ACT_SET)
            .count();
        assert_eq!(
            count_after_replay, count_after_first,
            "replaying ask or CallId must never append a second signed Vault act"
        );

        // D. Signer loss before tick -> clean NO_KEY_HERE refusal, value unchanged.
        let p4 = SlotValue {
            key: MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Name(Name::new("untrusted")),
        };
        let CallAnswer::Held {
            held: held_signer_loss,
            ..
        } = h.call_as(&proposer_key, SET, &p4, place)
        else {
            panic!("expected Held");
        };
        let ask_signer_loss = h.find_ask(held_signer_loss);
        assert!(matches!(
            h.owner_answer_ask(&ask_signer_loss, Reply::ApproveOnce),
            CallAnswer::Done { .. }
        ));
        h.gate.signing_key = None;
        let receipts = h.tick_all();
        assert!(
            receipts
                .iter()
                .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(crate::words::NO_KEY_HERE)),
            "expected NO_KEY_HERE refusal on signer loss: {receipts:?}"
        );
        assert_eq!(
            h.gate
                .folded
                .setting
                .read(
                    &SlotId {
                        key: MEMORY_SOURCE_LEVELS,
                        place: SettingPlace::Vault,
                    },
                    &h.gate.tables.keys,
                    &SlotRead::NoRow,
                )
                .map(|(r, _)| r),
            Some(SlotRead::Value(Value::Name(Name::new("trusted")))),
            "value must remain unchanged after signer loss"
        );
    }
}
