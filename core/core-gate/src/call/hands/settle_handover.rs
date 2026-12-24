//! Settle a device hand-over directly through `checkin.answer` on a rooted Gate.
//!
//! Non-hand-over asks delegate unchanged to `part_b::checkin::answer_proved`.
//! On a hand-over, the answering Owner device itself verifies the frozen request
//! and performs `people.enrol_key` signed strictly by its own proved device key,
//! committing the signed acts and terminal ask settlement atomically.

use super::{BodyOut, Flight, HandRoute, Hands, Step, part_b, people, plain, route, strength_of};
use crate::Gate;
use crate::judge::{self, Judged, ProvedActor};
use crate::types::{CallId, CoreFacts, CoreVerbFn, Origin, ReadState, Times};
use crate::view::NarrowedView;
use core_base::register::Refusal;
use core_checkin::ask::{AskRow, Handover, KIND_HANDOVER, read_handover, settle_handover};
use core_checkin::{AnswerGiven, AskState, AskTo, Here, Reply};
use core_pack_api::{ActContext, ActInput};
use core_people::acts::{PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{KeyClass, ProofKind as Credential, Rooting, Strength};
use core_secret::PublicKey;
use part_b::checkin::AnswerArgs;

pub(super) static ROUTE: HandRoute = route(
    "checkin.answer",
    Hands::CallerProof,
    Step::Answer,
    false,
    "checkin::answer_proved; opening::answer; settle_handover::answer",
    "nothing: the opening or enrolment and terminal settlement are one commit",
);

#[allow(clippy::too_many_arguments)]
pub(super) fn answer(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    times: Times,
) -> Result<BodyOut, Refusal> {
    let (args, grant_target) = part_b::checkin::decode_answer_args(&f.input)?;
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, args.ask) else {
        return ordinary(gate, read, judged, cx, view, &f.input, facts, times);
    };
    if let Some(result) = crate::call::setting_proposal::try_answer(
        gate,
        read,
        judged,
        f,
        cx,
        view,
        facts,
        &args,
        grant_target.as_ref(),
        &ask,
        times,
    ) {
        return result;
    }
    if ask.is_handover() && read.folded.rooted {
        if grant_target.is_some() {
            return Err(Refusal::new(
                core_checkin::words::FLOOR_NOT_LOOSENED,
                "a device hand-over cannot carry a durable Grant target",
            ));
        }
        return handover_answer(gate, read, judged, f, cx, view, facts, &args, &ask, times);
    }
    settle_ask(
        gate,
        read,
        judged,
        f,
        cx,
        view,
        facts,
        &args,
        grant_target.as_ref(),
        &ask,
        times,
    )
}

/// One settlement entry for ordinary asks and missing-power asks, both settling through
/// Check-in's single `core_checkin::answer_with`.
#[allow(clippy::too_many_arguments)]
fn settle_ask(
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
) -> Result<BodyOut, Refusal> {
    if ask.is_power_ask() {
        return crate::call::opening::answer::answer(
            gate,
            read,
            judged,
            f,
            cx,
            view,
            facts,
            args,
            grant_target,
            ask,
            times,
        );
    }
    ordinary(gate, read, judged, cx, view, &f.input, facts, times)
}

#[allow(clippy::too_many_arguments)]
fn ordinary(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    cx: &ActContext,
    view: &NarrowedView,
    input: &[u8],
    facts: &CoreFacts<'_>,
    times: Times,
) -> Result<BodyOut, Refusal> {
    let (args, grant_target) = part_b::checkin::decode_answer_args(input)?;
    if grant_target.is_some() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "an explicit durable Grant target requires the Gate's verified missing-power settlement",
        ));
    }
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, args.ask) else {
        let ans =
            part_b::checkin::answer_proved(strength_of(&judged.actor), cx, view, input, facts)?;
        return Ok(plain(ans.output, ans.batch, view));
    };
    let Some((held, _)) =
        crate::call::read_held(&read.snapshot, &crate::types::HeldId(ask.act.held_act))
            .filter(|(h, _)| h.ask == ask.id && h.effect == ask.act.effect)
    else {
        let ans =
            part_b::checkin::answer_proved(strength_of(&judged.actor), cx, view, input, facts)?;
        return Ok(plain(ans.output, ans.batch, view));
    };
    let Some(verb_row) = read.verbs.get(&held.verb) else {
        let ans =
            part_b::checkin::answer_proved(strength_of(&judged.actor), cx, view, input, facts)?;
        return Ok(plain(ans.output, ans.batch, view));
    };
    let by = part_b::person_of(cx)?;
    let f = &read.folded;
    let is_owner = core_grant::is_owner(by, &f.grant, &f.people);
    let chain = crate::judge::parent_chain_of(read, &ask.act.place)
        .unwrap_or_else(|_| core_scope::ParentChain::alone(ask.act.place));
    let role_table =
        crate::judge::role_table_in_force(read, &chain).unwrap_or_else(|_| f.role_value().clone());
    let power = &verb_row.entry.decl.power;
    let reads_only = !verb_row.entry.decl.is_write();
    let held_act_power = held.origin.act_power();
    let act_desc = held_act_power.and_then(|p| judge::act_power_descriptor_for_power(read, p));
    let non_proposal = |allowed: &core_grant::Allowed| {
        reads_only
            || !allowed.under.iter().any(|u| {
                u.basis.grant().is_some_and(|id| {
                    f.grant
                        .grant(&id)
                        .is_some_and(|(g, _)| g.kind.is_proposal())
                })
            })
    };
    let non_act_pause = held_act_power
        .is_none()
        .then(|| judge::pause_after(read, &chain).unwrap_or(core_decls::setting::Value::Absent));
    let (holds_power, role) = if is_owner {
        (true, None)
    } else if held_act_power.is_some() {
        match &act_desc {
            Some(desc) => {
                judge::eval_act_power_candidate(read, desc, by, &ask.act.reach, &chain, reads_only)
            }
            None => (false, None),
        }
    } else {
        let after = non_act_pause
            .as_ref()
            .unwrap_or(&core_decls::setting::Value::Absent);
        let verdict = core_grant::judge(
            &core_decls::grant::Holder::person(by),
            power,
            &ask.act.reach,
            &f.grant,
            &role_table,
            &f.people,
            &chain,
            times.authority,
        );
        match &verdict {
            core_grant::Verdict::Yes(allowed)
                if non_proposal(allowed) && judge::allowed_not_paused(read, allowed, after) =>
            {
                let role = allowed.under.iter().find_map(|u| {
                    let id = u.basis.grant()?;
                    f.grant
                        .grant(&id)
                        .filter(|(_, state)| *state == core_grant::GrantState::Standing)
                        .and_then(|(g, _)| g.role.clone())
                });
                (true, role)
            }
            _ => (false, None),
        }
    };
    let me = core_checkin::Actor {
        person: by,
        kind: f.people.kind(&by).unwrap_or(core_people::PersonKind::Human),
        role,
        is_owner,
    };
    let candidate = core_checkin::Candidate {
        holds_power,
        actor: me,
    };
    let rows = core_checkin::read_mode_rows(&read.snapshot);
    let defaults = core_checkin::shipped_role_defaults();
    let mut live_holders: std::collections::BTreeSet<core_people::PersonId> =
        core_grant::owners(&f.grant, &f.people)
            .into_iter()
            .collect();
    if held_act_power.is_some() {
        if let Some(desc) = &act_desc {
            live_holders.extend(judge::holders_of_act_power(
                read,
                desc,
                &ask.act.reach,
                &chain,
                reads_only,
            ));
        }
    } else {
        for holder in core_checkin::holders_of_power(
            &f.grant,
            power,
            &ask.act.reach,
            &role_table,
            &f.people,
            &chain,
            times.authority,
        ) {
            let verdict = core_grant::judge(
                &core_decls::grant::Holder::person(holder),
                power,
                &ask.act.reach,
                &f.grant,
                &role_table,
                &f.people,
                &chain,
                times.authority,
            );
            let after = non_act_pause
                .as_ref()
                .unwrap_or(&core_decls::setting::Value::Absent);
            if matches!(
                &verdict,
                core_grant::Verdict::Yes(allowed)
                    if non_proposal(allowed) && judge::allowed_not_paused(read, allowed, after)
            ) {
                live_holders.insert(holder);
            }
        }
    }
    let now = core_checkin::AnswererNow {
        may_answer: core_checkin::may_answer(&candidate, &ask.act, &rows, &defaults, &chain),
        live_holders,
    };
    let given = AnswerGiven {
        ask: args.ask,
        by,
        reply: args.reply,
        proof: args.proof,
        strength: strength_of(&judged.actor),
        effect: args.effect,
    };
    let here = Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    };
    let verified_batch_upgrades = if args.reply == core_checkin::Reply::ApproveOnce
        && held.verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES
        && ask.settlement.is_none()
    {
        let Some(verified) =
            crate::call::pack_batch_once::plan_eligible(gate, read, held.place, &held.input)?
        else {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "ApproveOnce is not offered when no named pack upgrade is eligible",
            ));
        };
        Some(verified)
    } else {
        None
    };
    let outcome = core_checkin::answer_for(view, &given, &now, is_owner, &here)?;
    let settled_once = outcome
        .settlement
        .as_ref()
        .is_some_and(|s| s.reply == core_checkin::Reply::ApproveOnce);
    let acts = if args.reply == core_checkin::Reply::ApproveOnce
        && settled_once
        && read.folded.rooted
        && !outcome.batch.is_empty()
        && !reads_only
        && by != ask.asker
        && f.people.is_in(&ask.asker)
    {
        let target_digest = core_gate_bodies::core_body::opening::once_target_digest_with(
            read,
            &read.snapshot,
            &held.verb,
            held.place,
            &held.input,
            verified_batch_upgrades.as_ref(),
        )?;
        let once = core_checkin::OnceYes {
            ask: args.ask,
            held_act: held.id.0,
            effect: held.effect,
            requester: ask.asker,
            verb: held.verb.clone(),
            power: power.clone(),
            opening_key: None,
            reach: core_gate_read::opening::normalize_reach(ask.act.reach),
            target_digest,
            program: false,
        };
        let draft = crate::types::ActDraft {
            kind: core_checkin::ACT_ONCE_YES,
            payload: postcard::to_allocvec(&once).expect("OnceYes encodes"),
        };
        crate::call::sign::sign_drafts(gate, read, &judged.actor, &[draft], times)?
    } else {
        Vec::new()
    };
    let bound = if args.reply == core_checkin::Reply::ApproveOnce
        && settled_once
        && !outcome.batch.is_empty()
        && let Some(verified) = verified_batch_upgrades
    {
        crate::call::pack_batch_once::put_record(
            &read.snapshot,
            &crate::call::pack_batch_once::PackBatchOnceRecord {
                ask: args.ask,
                held: held.id,
                effect: held.effect,
                place: held.place,
                pins: verified.into_pins(),
            },
        )
    } else {
        core_rows::store::Batch::new()
    };
    let mut out = plain(part_b::output(&outcome.settlement), outcome.batch, view);
    out.bound = bound;
    out.acts = acts;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn handover_answer(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    ask: &AskRow,
    times: Times,
) -> Result<BodyOut, Refusal> {
    if ask.decides_on != read.machine {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "this ask is decided on the machine that holds the held act; pass the answer on to it",
        ));
    }
    if ask.settlement.is_some() || matches!(ask.state, AskState::Spent | AskState::Bound) {
        return Err(Refusal::new(
            core_checkin::words::ALREADY_SETTLED,
            "the first valid answer landed; another changes nothing",
        ));
    }
    let here = Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: judged.times.recording,
    };
    let given = AnswerGiven {
        ask: args.ask,
        by: part_b::person_of(cx)?,
        reply: args.reply,
        proof: args.proof,
        strength: strength_of(&judged.actor),
        effect: args.effect,
    };
    let outcome = settle_handover(&read.snapshot, &given, f.call.0, &here)?;
    let (request, _) = read_handover(&read.snapshot, args.ask)?;
    let answering_key = eligible_device(read, judged, f, &request)?;
    let target_body = verify_target(gate, read, judged, f, ask, &request)?;
    let (_, pinned) = verify_frozen_enrolment(read, &request, answering_key)?;
    if args.reply == Reply::Deny {
        return Ok(plain(
            part_b::output(&outcome.settlement),
            outcome.batch,
            view,
        ));
    }
    check_pin_line(read, pinned.as_ref())?;
    let target_facts = CoreFacts {
        signer: Some(answering_key),
        grant_basis: facts.grant_basis.clone(),
        ..*facts
    };
    let target_cx = ActContext {
        place: request.place,
        ..cx.clone()
    };
    let enrol = target_body(&target_cx, view, &request.frame, &target_facts)?;
    if enrol.acts.is_empty() || !enrol.batch.wants.is_empty() {
        return Err(Refusal::new(
            core_people::words::BAD_PAYLOAD,
            "the hand-over target produced an unexpected enrolment answer",
        ));
    }
    let acts = crate::call::sign::sign_drafts_exact(gate, read, answering_key, &enrol.acts, times)?;
    let mut out = plain(part_b::output(&outcome.settlement), outcome.batch, view);
    out.acts = acts;
    Ok(out)
}

fn eligible_device(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    request: &Handover,
) -> Result<PublicKey, Refusal> {
    if !matches!(f.origin, Origin::Host)
        || f.input_by_a_pack()
        || judged.for_whom != judged.actor.holder()
    {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "only the target Owner directly from a host call may settle a device hand-over",
        ));
    }
    let ProvedActor::Person(proved) = &judged.actor else {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a device hand-over requires the target Owner personally with a device key",
        ));
    };
    let Credential::Key {
        key,
        class: KeyClass::Device,
    } = proved.kind
    else {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a device hand-over requires an Owner's device key, not a kit, passkey, or sign-in",
        ));
    };
    if proved.person != request.owner
        || proved.strength != Strength::Key
        || !judge::proved_owner(read, &judged.actor)
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a device hand-over requires the target Owner's owner-grade device key",
        ));
    }
    verify_live_device_key(read, request.owner, key)?;
    if matches!(request.requester, Credential::Key { key: sender, .. } if sender == key) {
        return Err(Refusal::new(
            core_checkin::words::OWN_ASK,
            "the filing device cannot confirm its own hand-over",
        ));
    }
    Ok(key)
}

fn verify_live_device_key(
    read: &ReadState,
    owner: core_people::PersonId,
    key: PublicKey,
) -> Result<(), Refusal> {
    let live = core_people::proof::resolve_key(&read.folded.people, &key)?;
    let rec = read.folded.people.key_record(&key);
    let stands = live.person == owner
        && live.strength == Strength::Key
        && live.owner_grade
        && matches!(
            live.kind,
            Credential::Key {
                key: resolved,
                class: KeyClass::Device,
            } if resolved == key
        )
        && rec.is_some_and(|r| {
            r.person == owner
                && r.class == KeyClass::Device
                && r.state == core_people::acts::KeyState::With
                && !r.limited
                && r.owner_grade
        });
    if !stands
        || matches!(read.folded.rooting(), Rooting::Hosted { host } if host == key)
        || read.folded.machine.machine_of_key(&key).is_some()
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the answering key is not a live owner-grade device key of this Owner",
        ));
    }
    Ok(())
}

fn verify_target(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    ask: &AskRow,
    request: &Handover,
) -> Result<CoreVerbFn, Refusal> {
    let mismatch = |why: &str| Refusal::new(core_checkin::words::OTHER_EFFECT, why);
    let filing_call = CallId(request.call);
    if request.ask != ask.id
        || request.owner != ask.asker
        || ask.to != AskTo::OwnProof(request.owner)
        || request.verb != people::ENROL_KEY
        || request.place != ask.act.place
        || request.effect != ask.act.effect
        || core_checkin::ask_id(&ask.act) != ask.id
        || judge::held_of(filing_call).0 != ask.act.held_act
        || judge::effect_of(filing_call, &request.verb, &request.frame, &request.place)
            != ask.act.effect
    {
        return Err(mismatch(
            "the stored hand-over request does not match the ask",
        ));
    }
    let (target_row, target_body) = registered_enrol_verb(read, ask)?;
    let target_decl = &target_row.entry.decl;
    judge::copy_may_act(read, target_decl)?;
    crate::call::callers_admit(target_decl, &target_row.owner, &f.origin)?;
    let target_input = core_pack_api::read_input(target_decl, &request.place, &request.frame)?;
    if target_input.place != request.place {
        return Err(mismatch(
            "the hand-over frame place does not match the stored place",
        ));
    }
    let target_power =
        judge::judge_power(read, target_decl, &judged.actor, None, &target_input.place)?;
    judge::settings_in_force(
        read,
        &target_row.owner,
        &target_power.chain,
        Some(request.owner.0),
    )?;
    judge::audience_and_route(
        read,
        target_decl,
        &target_input,
        &target_power.role_table,
        None,
        &gate.public_places,
    )?;
    judge::money(
        read,
        target_decl,
        &target_input,
        &judged.actor,
        &target_power,
    )?;
    Ok(target_body)
}

fn registered_enrol_verb<'a>(
    read: &'a ReadState,
    ask: &AskRow,
) -> Result<(&'a crate::verbs::VerbRow, CoreVerbFn), Refusal> {
    let Some(target_row) = read.verbs.get(&people::ENROL_KEY) else {
        return Err(Refusal::new(
            crate::words::NO_SUCH_VERB,
            "enrolment is unavailable",
        ));
    };
    let crate::verbs::VerbBody::Core(target_body) = target_row.body else {
        return Err(Refusal::new(
            crate::words::NO_SUCH_VERB,
            "enrolment is not a core verb",
        ));
    };
    let target_decl = &target_row.entry.decl;
    let table_matches = read
        .tables
        .verbs
        .get(&people::ENROL_KEY)
        .is_some_and(|entry| entry.decl == *target_decl);
    let effects_ok = target_decl.effects.contains(&part_b::effects::KEYS)
        && target_decl
            .effects
            .contains(&core_checkin::effects::KEYS_OR_RECOVERY_CHANGE)
        && ask.act.reaches.contains(&part_b::effects::KEYS)
        && ask
            .act
            .reaches
            .contains(&core_checkin::effects::KEYS_OR_RECOVERY_CHANGE)
        && ask.act.reaches.contains(&KIND_HANDOVER);
    if target_row.owner != core_pack::CORE
        || !table_matches
        || target_decl.name != people::ENROL_KEY
        || !effects_ok
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the hand-over target declaration does not match enrolment",
        ));
    }
    Ok((target_row, target_body))
}

fn verify_frozen_enrolment(
    read: &ReadState,
    request: &Handover,
    answering_key: PublicKey,
) -> Result<(people::EnrolKeyArgs, Option<core_vault::part::SignerPinned>), Refusal> {
    let (args, pinned) = decode_enrolment(&request.frame)?;
    if args.person != request.owner {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the stored enrolment names another person than the hand-over Owner",
        ));
    }
    if args.key == answering_key {
        return Err(Refusal::new(
            core_checkin::words::OWN_ASK,
            "the target new key cannot confirm its own hand-over",
        ));
    }
    if args.class == KeyClass::RecoveryRoot {
        return Err(Refusal::new(
            core_people::words::BAD_PAYLOAD,
            "a recovery root is not an enrolment",
        ));
    }
    if matches!(read.folded.rooting(), Rooting::Hosted { host } if host == args.key) {
        return Err(Refusal::new(
            core_people::words::HOST_ALONE,
            "the host is not a device of the Owner",
        ));
    }
    let Some(possession) = &args.possession else {
        return Err(Refusal::new(
            core_people::words::NO_POSSESSION,
            "the new key must prove possession",
        ));
    };
    let message = possession_message(read.folded.vault.vault(), args.person, args.key, args.class);
    if !core_secret::verify(&args.key, PURPOSE_KEY_POSSESSION, &message, possession) {
        return Err(Refusal::new(
            core_people::words::NO_POSSESSION,
            "the new key must prove possession",
        ));
    }
    if let Some(pin) = &pinned {
        verify_pinned_proof(read, args.key, pin)?;
    }
    Ok((args, pinned))
}

fn decode_enrolment(
    frame_bytes: &[u8],
) -> Result<(people::EnrolKeyArgs, Option<core_vault::part::SignerPinned>), Refusal> {
    let invalid = |why: &str| Refusal::new(part_b::words::INPUT_UNREADABLE, why);
    let (frame, rest) = postcard::take_from_bytes::<ActInput>(frame_bytes)
        .map_err(|_| invalid("the hand-over frame is not a valid input frame"))?;
    let expected_frame = ActInput {
        args: frame.args.clone(),
        ..ActInput::default()
    };
    if !rest.is_empty() || frame != expected_frame {
        return Err(invalid(
            "the hand-over frame carries unexpected envelope fields",
        ));
    }
    if let Ok((p, rem)) = postcard::take_from_bytes::<people::EnrolPinnedKeyArgs>(&frame.args)
        && rem.is_empty()
    {
        let args = people::EnrolKeyArgs {
            person: p.person,
            key: p.key,
            class: p.class,
            possession: p.possession,
        };
        return Ok((args, Some(p.pinned)));
    }
    let (args, rem) = postcard::take_from_bytes::<people::EnrolKeyArgs>(&frame.args)
        .map_err(|_| invalid("the hand-over frame does not decode as key enrolment arguments"))?;
    if !rem.is_empty() {
        return Err(invalid("the hand-over frame carries trailing bytes"));
    }
    Ok((args, None))
}

fn check_pin_line(
    read: &ReadState,
    pinned: Option<&core_vault::part::SignerPinned>,
) -> Result<(), Refusal> {
    let line = core_secret::policy::line_asked(&read.crypto_policy().value)
        .unwrap_or(core_secret::SIGNATURE_FORMAT);
    if pinned.is_none() && line >= core_secret::SIGNATURE_FORMAT_DUAL {
        return Err(Refusal::new(
            core_vault::words::PIN_FIRST,
            "this Owner key requires its own pins",
        ));
    }
    Ok(())
}

fn verify_pinned_proof(
    read: &ReadState,
    key: PublicKey,
    pinned: &core_vault::part::SignerPinned,
) -> Result<(), Refusal> {
    let vault = read.folded.vault.vault().expect("rooted route");
    let keys = pinned.pins.with(key);
    let message = core_vault::signer_pinned_message(vault, &keys);
    if !keys.well_formed()
        || !core_secret::verify_verdict(
            &keys,
            core_vault::PURPOSE_SIGNER_PINNED,
            &message,
            &pinned.proof,
        )
        .meets(core_secret::rule_of(core_secret::SignatureUse::Root))
    {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the new key did not prove these pins",
        ));
    }
    Ok(())
}
