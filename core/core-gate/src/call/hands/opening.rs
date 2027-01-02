//! Unified preview and slot binding for missing-power asks in `checkin.open_asks` (covering
//! explicit `checkin.request_opening`, direct `held::hold_for_power`, and sole-Owner caller
//! programs in ONE list pass).
//!
//! Start with the ask already selected by Check-in; never scan the held table.

use super::open_asks::show_held;
use super::{Flight, Judged, ProvedActor, ReadState};
use crate::call::held::{self, FrozenActor, HeldAct, ResolvedPowerHold, read_held};
use crate::core_body::part_b::checkin::OpenAskSeen;
use crate::kinds::opening::{Binding, join};
use crate::types::{HeldId, Origin};
use core_checkin::{AskRow, AskState, AskTo, OpenAsk, ProofKind as CheckinProof, Reply};
use core_decls::grant::{Holder, owner_open_key, powers};
use core_gate_read::opening::{
    OpeningBinding, OpeningRequest, OpeningTarget, REQUEST_OPENING, normalize_reach,
};
use core_grant::ReachRule;
use core_pack_api::ActInput;
use core_people::PersonId;
use core_rows::store::View;

pub(super) fn self_person(f: &Flight, judged: &Judged) -> bool {
    // The step itself is proved for the carry session's caller alone. A body
    // nested under that forward carries the mark too, but is not the caller.
    let forwarded = matches!(
        &f.origin,
        Origin::Nested { outer, carried: Some(c), .. } if *outer == c.step
    );
    (matches!(judged.actor, ProvedActor::Person(_)) || forwarded)
        && judged.for_whom == judged.actor.holder()
        && judged.power.holders == [judged.for_whom]
}

pub(super) fn direct(f: &Flight, judged: &Judged) -> bool {
    matches!(f.origin, Origin::Host) && self_person(f, judged)
}

/// Exact standing predicate for `pack.list_verbs` marking `checkin.request_opening` (arguments
/// left out): direct live human or agent acting for itself (with bound key when `ProofKind::Key`)
/// at a valid place with a valid role table in force.
pub(super) fn can_request_opening(read: &ReadState, f: &Flight, judged: &Judged) -> bool {
    if !matches!(f.origin, Origin::Host) {
        return false;
    }
    let ProvedActor::Person(proved) = &judged.actor else {
        return false;
    };
    let people = &read.folded.people;
    if !people.is_in(&proved.person)
        || !matches!(
            people.kind(&proved.person),
            Some(core_people::PersonKind::Human | core_people::PersonKind::Agent)
        )
    {
        return false;
    }
    if let core_people::ProofKind::Key { key, .. } = proved.kind
        && people.person_of_key(&key) != Some(proved.person)
    {
        return false;
    }
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders != [holder] {
        return false;
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &f.place) else {
        return false;
    };
    let at = core_setting::ReadAt {
        chain,
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_grant::KEY_ROLE_TABLE,
        &at,
    )
    .is_ok()
}

fn answerer(
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    requires_owner: bool,
    power: &core_base::register::Name,
) -> Option<PersonId> {
    let ProvedActor::Person(p) = &judged.actor else {
        return None;
    };
    let is_owner = core_grant::is_owner(p.person, &read.folded.grant, &read.folded.people);
    if ask.decides_on != read.machine
        || ask.state == AskState::HeldByObjection
        || ask.asker == p.person
        || ask.never_answers.contains(&p.person.0)
        || (!ask.reached().contains(&p.person) && !ask.may_answer_early(p.person, Some(is_owner)))
    {
        return None;
    }
    if requires_owner {
        if !crate::judge::proved_owner(read, &judged.actor) {
            return None;
        }
        return Some(p.person);
    }
    if crate::judge::proved_owner(read, &judged.actor) {
        return Some(p.person);
    }
    let chain = crate::judge::parent_chain_of(read, &ask.act.place).ok()?;
    crate::judge::ordinary_answer_power_live(read, p.person, power, &ask.act.reach, &chain, false)
        .map(|_| p.person)
}

fn matching_held(read: &ReadState, ask: &AskRow, open: &OpenAsk) -> Option<HeldAct> {
    let id = HeldId(open.held_act);
    let (held, _) = read_held(&read.snapshot, &id)?;
    (held.id == id
        && held.ask == open.id
        && held.effect == open.effect
        && held.place == ask.act.place
        && ask.id == open.id
        && matches!(&held.actor, FrozenActor::Person(p) if p.person == ask.asker))
    .then_some(held)
}

pub(crate) fn request_of(held: &HeldAct) -> Option<OpeningRequest> {
    if held.verb == REQUEST_OPENING {
        let (frame, rest) = postcard::take_from_bytes::<ActInput>(&held.input).ok()?;
        if !rest.is_empty() {
            return None;
        }
        let (request, rest) = postcard::take_from_bytes::<OpeningRequest>(&frame.args).ok()?;
        return rest.is_empty().then_some(request);
    }
    if let Some(meta) = held.origin.power_hold_meta() {
        let key = meta
            .legacy_key
            .clone()
            .unwrap_or_else(|| meta.power.clone());
        let target = meta.attached.then(|| OpeningTarget {
            verb: held.verb.clone(),
            frame: held.input.clone(),
        });
        return Some(OpeningRequest {
            key,
            requester_reason: String::new(),
            target,
        });
    }
    Some(OpeningRequest {
        key: owner_open_key(held.verb.as_str())?,
        requester_reason: String::new(),
        target: Some(OpeningTarget {
            verb: held.verb.clone(),
            frame: held.input.clone(),
        }),
    })
}

pub(crate) fn local_slot(
    view: &dyn core_rows::store::View,
    ask: &AskRow,
    held: &HeldAct,
) -> Option<(OpeningRequest, Binding, crate::kinds::opening::Joined)> {
    let request = request_of(held)?;
    let reach = normalize_reach(ask.act.reach);
    let slot = Binding {
        requester: ask.asker,
        key: request.key.clone(),
        reach,
        ask: ask.id,
        held: held.id,
        request: held.request,
        attached: request.target.is_some(),
    };
    // Reservations key the exact reach passed to reserve. At the log place
    // that can be the ask's At(place) or its equivalent Vault spelling.
    match join(view, &slot) {
        Ok(joined) => Some((request, slot, joined)),
        Err(crate::kinds::opening::Error::Mismatch) if ask.act.reach != reach => {
            let alt = Binding {
                reach: ask.act.reach,
                ..slot
            };
            let joined = join(view, &alt).ok()?;
            Some((request, alt, joined))
        }
        Err(_) => None,
    }
}

pub(crate) fn binding_with_slot(
    read: &ReadState,
    owner: PersonId,
    ask: &AskRow,
    held: &HeldAct,
) -> Option<(OpeningBinding, Binding)> {
    binding_with_slot_for(read, owner, ask, held, false)
}

pub(crate) fn binding_with_slot_for(
    read: &ReadState,
    owner: PersonId,
    ask: &AskRow,
    held: &HeldAct,
    allow_settled: bool,
) -> Option<(OpeningBinding, Binding)> {
    let (mut request, slot, current) = local_slot(&read.snapshot, ask, held)?;
    if !allow_settled && current.approval.is_some() {
        return None;
    }
    // Only the current reservation speaks for the requester, never stale frame text.
    request.requester_reason = current.reason.unwrap_or_default();
    let named = held
        .origin
        .named_rows()
        .iter()
        .filter_map(|(key, version)| version.map(|version| (key.clone(), version)))
        .collect();
    let binding = OpeningBinding {
        vault: read.folded.vault.vault(),
        machine: read.machine,
        ask: ask.id,
        owner,
        owner_kind: read.folded.people.kind(&owner)?,
        requester: ask.asker,
        fork: ask.fork,
        place: held.place,
        reach: normalize_reach(ask.act.reach),
        source: held.origin.opening_source(),
        proposal: held.call,
        request,
        effect: Some(held.effect),
        named,
    };
    Some((binding, slot))
}

/// Shared fail-closed predicate checking whether a missing-power `ApproveOnce` on `(verb, body,
/// place, reach, frame_bytes)` is provably countable across every machine's fold (never executing
/// and then dying as `CountsForNothing` or bypassing Owner-only / attenuation / risky-setting
/// rules).
///
/// How `pack.accept_non_widening_upgrades` verifies eligible non-widening upgrade pins for
/// `ApproveOnce` countability:
/// - [`Self::Offer`]: plans live eligible pins against `gate`'s compiled declarations, bodies,
///   catalogue, proved base, and install/table checks (preview/answer).
/// - [`Self::Precomputed`]: uses an already-planned or replay-loaded verified pin set (answer).
/// - [`Self::Resume`]: verifies the saved local approval record frozen at `ApproveOnce` time
///   (resume/commit, so post-approval state changes still execute and atomically spend `once_id`).
pub(crate) enum BatchOnceCheck<'a> {
    Offer(&'a crate::Gate),
    Precomputed(Option<&'a crate::core_body::part_a::pack::VerifiedBatchUpgradePins>),
    Resume { held: &'a HeldAct, ask: &'a AskRow },
}

/// Used by BOTH [`local_write`] (preview/answer gating) and `held::power::verify_direct_once_basis`
/// (resume/commit gating).
#[allow(clippy::too_many_arguments)]
pub(crate) fn core_write_once_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    body: &crate::verbs::VerbBody,
    place: core_rows::scope::Place,
    reach: core_decls::grant::Reach,
    frame_bytes: &[u8],
    requester: PersonId,
    direct_owner_eligible: bool,
    source: &core_gate_read::opening::OpeningSource,
    is_act_power: bool,
    batch_once: BatchOnceCheck<'_>,
) -> bool {
    match body {
        crate::verbs::VerbBody::NotHere => return false,
        crate::verbs::VerbBody::Pack(_)
        | crate::verbs::VerbBody::Sandboxed { .. }
        | crate::verbs::VerbBody::Wasm { .. }
        | crate::verbs::VerbBody::Organ { .. } => return true,
        crate::verbs::VerbBody::Core(_) => {}
    }
    if matches!(
        source,
        core_gate_read::opening::OpeningSource::Program { .. }
    ) {
        return *verb != core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES;
    }
    let Ok((frame, rest)) = postcard::take_from_bytes::<ActInput>(frame_bytes) else {
        return false;
    };
    if !rest.is_empty() || frame.encode() != frame_bytes {
        return false;
    }
    let args = frame.args.as_slice();
    let norm_reach = normalize_reach(reach);
    store_only_core_write_countable(read, verb, args, requester)
        || owner_open_core_write_countable(
            read,
            verb,
            place,
            norm_reach,
            frame_bytes,
            requester,
            direct_owner_eligible,
            is_act_power,
            batch_once,
        )
        || direct_signed_core_write_countable(read, verb, place, norm_reach, args, requester)
}

fn decode_exact_args<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (v, rem) = postcard::take_from_bytes::<T>(bytes).ok()?;
    rem.is_empty().then_some(v)
}

fn store_only_core_write_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    args: &[u8],
    requester: PersonId,
) -> bool {
    use crate::core_body::{part_a, part_b};
    use core_decls::setting::SetBy;

    if matches!(
        verb.as_str(),
        "memory.put_record"
            | "memory.put_entity"
            | "memory.put_edge"
            | "memory.set_edge_weight"
            | "memory.edit_document"
            | "memory.state_claim"
            | "memory.supersede_claim"
            | "memory.withdraw_claim"
            | "memory.archive"
            | "memory.restore"
            | "memory.delete"
            | "memory.delete_own"
            | "memory.delete_picked"
            | "memory.redact"
            | "scope.make_room"
            | "scope.leave_room"
            | "scope.leave_thread"
            | "pack.lift_hold"
            | "pack.switch_off"
            | "pack.switch_on"
            | "pack.record_verdict"
            | "project.propose"
            | "project.dismiss"
            | "project.start"
            | "project.draft_revision"
            | "project.revise"
            | "project.rename"
            | "project.set_symbol"
            | "project.set_face"
            | "project.archive"
            | "project.restore"
            | "schedule.arm"
            | "schedule.disarm"
            | "schedule.run_now"
            | "people.decline"
            | "people.withdraw_invitation"
            | "machine.show_link"
            | "secret.use"
            | "secret.use_paid"
            | "secret.lend"
            | "secret.reveal"
            | "secret.take_back"
            | "secret.erase"
            | "line.open"
            | "line.give_back"
            | "line.write_off"
            | "line.move_issuer"
            | "replica.say_follows"
    ) {
        return true;
    }
    if *verb == part_b::people::RENAME {
        return decode_exact_args::<part_b::people::RenameArgs>(args)
            .is_some_and(|a| a.person == requester);
    }
    if *verb == part_b::people::EDIT_ALIASES {
        return decode_exact_args::<part_b::people::EditAliasesArgs>(args)
            .is_some_and(|a| a.person == requester);
    }
    if *verb == part_b::people::SET_OWN_FACE {
        return decode_exact_args::<part_b::people::SetFaceArgs>(args)
            .is_some_and(|a| a.person.is_none_or(|p| p == requester));
    }
    if *verb == part_a::setting::SET_AT_ROW {
        return decode_exact_args::<part_a::setting::RowSlotValue>(args).is_some_and(|a| {
            crate::judge::mark_of_key(read, &a.at.key).ok() == Some(SetBy::Normal)
        });
    }
    if *verb == part_a::setting::CLEAR_AT_ROW {
        return decode_exact_args::<part_a::setting::RowSlot>(args)
            .is_some_and(|a| crate::judge::mark_of_key(read, &a.key).ok() == Some(SetBy::Normal));
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn owner_open_core_write_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    place: core_rows::scope::Place,
    norm_reach: core_decls::grant::Reach,
    frame_bytes: &[u8],
    requester: PersonId,
    direct_owner_eligible: bool,
    is_act_power: bool,
    batch_once: BatchOnceCheck<'_>,
) -> bool {
    use crate::core_body::{part_a, part_b};

    if *verb == part_b::grant::RESUME || *verb == part_a::scope::GIVE_CONTACT_SCOPE {
        return is_act_power
            || read
                .folded
                .act_power_descriptor(&read.tables, verb)
                .is_some_and(|desc| {
                    crate::call::owner_access::is_already_open(
                        read,
                        requester,
                        direct_owner_eligible,
                        desc.branch_power(),
                        &place,
                        &norm_reach,
                    )
                });
    }
    if !matches!(
        verb.as_str(),
        "scope.add_to_room"
            | "scope.set_room_role"
            | "scope.remove_from_room"
            | "scope.link_room_project"
            | "scope.start_thread"
            | "scope.add_to_thread"
            | "scope.remove_from_thread"
            | "machine.set_name"
            | "people.let_back_in"
            | "grant.pact_disconnect"
            | "grant.pact_resign"
            | "pack.accept_upgrade"
            | "pack.accept_non_widening_upgrades"
    ) {
        return false;
    }
    let digest_ok = if *verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES {
        let planned_owned;
        let verified = match batch_once {
            BatchOnceCheck::Offer(gate) => {
                planned_owned =
                    crate::call::pack_batch_once::plan_eligible(gate, read, place, frame_bytes)
                        .ok()
                        .flatten();
                planned_owned.as_ref()
            }
            BatchOnceCheck::Precomputed(v) => v,
            BatchOnceCheck::Resume { held, ask } => {
                planned_owned =
                    crate::call::pack_batch_once::read_verified_for_held(&read.snapshot, held, ask);
                planned_owned.as_ref()
            }
        };
        verified.is_some()
            && core_gate_bodies::core_body::opening::once_target_digest_with(
                read,
                &read.snapshot,
                verb,
                place,
                frame_bytes,
                verified,
            )
            .is_ok()
    } else {
        core_gate_bodies::core_body::opening::once_target_digest(
            read,
            &read.snapshot,
            verb,
            place,
            frame_bytes,
        )
        .is_ok()
    };
    if !digest_ok {
        return false;
    }
    if is_act_power {
        return true;
    }
    // `people.let_back_in` also drafts a `grant.act.give` requiring standing Grant powers.
    if *verb == part_b::people::LET_BACK_IN {
        return false;
    }
    read.folded
        .act_power_descriptor(&read.tables, verb)
        .is_some_and(|desc| {
            crate::call::owner_access::is_already_open(
                read,
                requester,
                direct_owner_eligible,
                desc.branch_power(),
                &place,
                &norm_reach,
            )
        })
}

fn direct_signed_core_write_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    place: core_rows::scope::Place,
    norm_reach: core_decls::grant::Reach,
    args: &[u8],
    requester: PersonId,
) -> bool {
    use crate::core_body::{part_a, part_b};

    if people_signed_core_write_countable(read, verb, args, requester) {
        return true;
    }
    if *verb == part_b::machine::NAME_AGENT {
        return decode_exact_args::<core_machine::acts::AgentNamed>(args).is_some();
    }
    if *verb == core_pack::verbs::INSTALL || *verb == core_pack::verbs::UPGRADE {
        return crate::core_body::held_operands::declaration_brought(verb, args).is_some();
    }
    if *verb == part_a::setting::SET || *verb == part_a::setting::CLEAR {
        return normal_setting_once_countable(read, verb, place, norm_reach, args);
    }
    false
}

fn people_signed_core_write_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    args: &[u8],
    requester: PersonId,
) -> bool {
    use crate::core_body::part_b;
    use core_people::acts::{KeyClass, PutOutHow};

    if *verb == part_b::people::ACCEPT {
        return decode_exact_args::<part_b::people::InvitationArgs>(args).is_some_and(|a| {
            core_people::invitation::read_invitation(&read.snapshot, &a.invitation).is_some_and(
                |(inv, _)| {
                    inv.state == core_people::InvitationState::Waiting && inv.proof.is_none()
                },
            )
        });
    }
    if *verb == part_b::people::ENROL_KEY {
        let Some((person, class)) = decode_exact_args::<part_b::people::EnrolPinnedKeyArgs>(args)
            .map(|p| (p.person, p.class))
            .or_else(|| {
                decode_exact_args::<part_b::people::EnrolKeyArgs>(args).map(|a| (a.person, a.class))
            })
        else {
            return false;
        };
        if class == KeyClass::RecoveryRoot {
            return false;
        }
        return person == requester
            || (!core_grant::judge::is_owner(person, &read.folded.grant, &read.folded.people)
                && read.folded.people.roster_keys_of(&person).is_empty());
    }
    if *verb == part_b::people::PUT_OUT {
        let Some(a) = decode_exact_args::<part_b::people::PutOutArgs>(args) else {
            return false;
        };
        return match a.how {
            PutOutHow::Leave => a.person == requester,
            PutOutHow::Remove => {
                !core_grant::judge::is_owner(a.person, &read.folded.grant, &read.folded.people)
                    && !core_grant::would_leave_no_owner(
                        a.person,
                        &read.folded.grant,
                        &read.folded.people,
                    )
            }
        };
    }
    if *verb == part_b::people::REMOVE_KEY {
        let Some(a) = decode_exact_args::<part_b::people::RemoveKeyArgs>(args) else {
            return false;
        };
        return a.person == requester
            || (!core_grant::judge::is_owner(a.person, &read.folded.grant, &read.folded.people)
                && !read
                    .folded
                    .people
                    .key_record(&a.key)
                    .is_some_and(|r| r.owner_grade && r.was_bound));
    }
    false
}

fn normal_setting_once_countable(
    read: &ReadState,
    verb: &core_base::register::Name,
    place: core_rows::scope::Place,
    norm_reach: core_decls::grant::Reach,
    args: &[u8],
) -> bool {
    use crate::core_body::part_a;
    use core_decls::setting::{SetBy, Sync, WriteMode};

    let parsed = if *verb == part_a::setting::SET {
        core_setting::decode_write_args::<part_a::setting::SlotValue>(args)
            .ok()
            .filter(|(_, proof, _)| proof.is_none())
            .map(|(a, _, mode)| (a.key, a.place, mode))
    } else {
        core_setting::decode_write_args::<part_a::setting::Slot>(args)
            .ok()
            .filter(|(_, proof, _)| proof.is_none())
            .map(|(a, _, mode)| (a.key, a.place, mode))
    };
    let Some((key, slot_place, mode)) = parsed else {
        return false;
    };
    if slot_place.row().is_some() {
        return false;
    }
    let Some(decl) = read.tables.keys.get(&key) else {
        return false;
    };
    if read.tables.keys.supplied(&key).is_some()
        || crate::judge::mark_of_key(read, &key).ok() != Some(SetBy::Normal)
    {
        return false;
    }
    if mode == WriteMode::Pin || (read.folded.rooted && decl.sync == Sync::Vault) {
        let target_reach = if mode == WriteMode::Pin {
            core_decls::grant::Reach::Vault
        } else {
            match slot_place {
                core_setting::SettingPlace::Project(project) => {
                    core_decls::grant::Reach::At(core_rows::scope::Place {
                        project: core_rows::scope::Axis::One(project),
                        ..core_vault::log::log_place()
                    })
                }
                _ => core_decls::grant::Reach::Vault,
            }
        };
        let Ok(chain) = crate::judge::parent_chain_of(read, &place) else {
            return false;
        };
        if !norm_reach.reaches(&target_reach, &chain) {
            return false;
        }
    }
    true
}

/// True when `binding` carries an attached write whose body is present here, whose verb pairs
/// with the requested power or `owner_open` key, and whose `ApproveOnce` is provably countable
/// across every machine's fold ([`core_write_once_countable`]).
pub(crate) fn local_write(
    read: &ReadState,
    binding: &OpeningBinding,
    held: Option<&HeldAct>,
    ask: Option<&AskRow>,
    batch_once: BatchOnceCheck<'_>,
) -> bool {
    let Some(target) = &binding.request.target else {
        return false;
    };
    let Some(row) = read.verbs.get(&target.verb) else {
        return false;
    };
    let resolved = held
        .zip(ask)
        .and_then(|(h, a)| held::resolve_power_hold(h, a));
    let (power_matches, is_act_power) = match &resolved {
        Some(meta) => {
            let desc = read
                .folded
                .act_power_descriptor(&read.tables, &row.entry.decl.name);
            let is_act = meta.legacy_key.is_some()
                || desc
                    .as_ref()
                    .is_some_and(|d| *d.branch_power() == meta.power);
            let matches_verb = row.entry.decl.power == meta.power
                || desc.as_ref().is_some_and(|d| {
                    *d.branch_power() == meta.power
                        || meta
                            .legacy_key
                            .as_ref()
                            .is_some_and(|k| d.legacy_key() == Some(k))
                });
            (matches_verb, is_act)
        }
        None => {
            let matches_desc = read
                .folded
                .act_power_descriptor(&read.tables, &row.entry.decl.name)
                .is_some_and(|d| {
                    *d.branch_power() == binding.request.key
                        || d.legacy_key() == Some(&binding.request.key)
                });
            (matches_desc, matches_desc)
        }
    };
    let direct_owner_eligible = held.is_some_and(|h| {
        matches!(
            h.actor.thaw(),
            ProvedActor::Person(p) if crate::judge::live_owner_grade(read, &p)
        )
    });
    let runs_here =
        row.entry.decl.is_write() && !matches!(row.body, crate::verbs::VerbBody::NotHere);
    // The approving Owner commits this one: its fold judges the Owner's own act, and no once-yes stands for it.
    if resolved
        .as_ref()
        .is_some_and(ResolvedPowerHold::owner_commits)
    {
        return runs_here
            && power_matches
            && crate::core_body::held_operands::held_operands(read, &target.verb, &target.frame)
                .is_some();
    }
    runs_here
        && power_matches
        && core_write_once_countable(
            read,
            &target.verb,
            &row.body,
            binding.place,
            binding.reach,
            &target.frame,
            binding.requester,
            direct_owner_eligible,
            &binding.source,
            is_act_power,
            batch_once,
        )
}

fn holder_can_give(read: &ReadState, person: PersonId, ask: &AskRow) -> bool {
    if core_grant::judge::is_owner(person, &read.folded.grant, &read.folded.people) {
        return true;
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &ask.act.place) else {
        return false;
    };
    crate::judge::ordinary_answer_power_live(
        read,
        person,
        &powers::GIVE,
        &ask.act.reach,
        &chain,
        false,
    )
    .is_some()
}

pub(super) fn seen(
    gate: &crate::Gate,
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    open: OpenAsk,
    direct: bool,
) -> Option<OpenAskSeen> {
    if !direct {
        return None;
    }
    if ask.is_program_power_ask() {
        return seen_program(gate, read, judged, ask, open);
    }
    let held = matching_held(read, ask, &open)?;
    let meta = held::resolve_power_hold(&held, ask)?;
    let who = answerer(read, judged, ask, meta.requires_owner(), &meta.power)?;
    let (binding, _) = binding_with_slot(read, who, ask, &held)?;
    let exact_power = meta.legacy_key.is_none().then(|| meta.power.clone());
    let mut preview = binding
        .preview_with(exact_power, ask.is_risky(), None)
        .ok()?;
    let once = local_write(
        read,
        &binding,
        Some(&held),
        Some(ask),
        BatchOnceCheck::Offer(gate),
    );
    let stale = !meta
        .bound_selection
        .iter()
        .all(|(key, version)| read.snapshot.get(key).map(|row| row.version()) == Some(*version));
    let once = once && !stale;
    let may_always = !stale
        && !meta.owner_commits()
        && (!meta.attached || core_gate_read::missing_power::may_approve_always(&held.verb));
    if !may_always {
        preview.warning = if stale {
            core_gate_read::opening::ENGINE_WARNING_STALE
        } else if meta.owner_commits() {
            core_gate_read::opening::ENGINE_WARNING_OWNER_COMMITS
        } else {
            core_gate_read::opening::ENGINE_WARNING_ONCE_ONLY
        }
        .to_string();
    }
    if meta.owner_commits() {
        for answer in &mut preview.choices {
            if answer.choice == Reply::ApproveOnce {
                answer.consequence = core_gate_read::opening::CONSEQUENCE_OWNER_COMMITS.into();
            }
        }
    }
    let always = may_always
        && preview.grant_terms.power.is_some()
        && read.folded.people.standing(&ask.asker) != Some(core_people::Standing::Out)
        && holder_can_give(read, who, ask);
    preview.choices.retain(|answer| {
        open.answer_kinds.contains(&answer.proof)
            && match answer.choice {
                Reply::ApproveOnce => once,
                Reply::ApproveAlways => always,
                Reply::Deny => true,
                Reply::StopAsking => false,
            }
    });
    let mut seen = OpenAskSeen::from(open);
    show_held(read, &mut seen, &held);
    seen.risky = ask.is_risky();
    seen.opening = Some(preview);
    Some(seen)
}

fn seen_program(
    gate: &crate::Gate,
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    open: OpenAsk,
) -> Option<OpenAskSeen> {
    let ProvedActor::Person(proved) = &judged.actor else {
        return None;
    };
    let owner = proved.person;
    let holder = Holder::person(owner);
    if judged.for_whom != holder
        || judged.power.holders.as_slice() != [holder]
        || !crate::judge::proved_owner(read, &judged.actor)
    {
        return None;
    }
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    if owners.as_slice() != [owner] {
        return None;
    }
    if ask.is_handover()
        || ask.to != AskTo::OwnProof(owner)
        || ask.asker != owner
        || ask.decides_on != read.machine
        || ask.state == AskState::HeldByObjection
        || !ask.reached().contains(&owner)
    {
        return None;
    }
    let held_id = HeldId(open.held_act);
    let (held, _) = read_held(&read.snapshot, &held_id)?;
    let meta = held.origin.program_opening_meta()?;
    let matches = held.id == held_id
        && held.ask == open.id
        && held.effect == open.effect
        && held.place == ask.act.place
        && ask.id == open.id
        && held
            .origin
            .opening_meta()
            .is_some_and(|m| m.program_outer == Some(meta.outer) && !m.reheld_ordinary)
        && matches!(
            &held.actor,
            FrozenActor::Carried { outer, chain }
                if *outer == meta.outer && chain.as_slice() == [holder]
        )
        && !held.actor.thaw().carries_owner_grade();
    if !matches {
        return None;
    }
    let (binding, _) = binding_with_slot(read, owner, ask, &held)?;
    let mut preview = binding.preview_with(None, true, None).ok()?;
    let once = local_write(
        read,
        &binding,
        Some(&held),
        Some(ask),
        BatchOnceCheck::Offer(gate),
    );
    preview.choices.retain(|answer| {
        open.answer_kinds.contains(&answer.proof)
            && answer.proof == CheckinProof::HolderKey
            && match answer.choice {
                Reply::ApproveOnce => once,
                Reply::ApproveAlways | Reply::StopAsking => false,
                Reply::Deny => true,
            }
    });
    let mut item = OpenAskSeen::from(open);
    show_held(read, &mut item, &held);
    item.risky = true;
    item.opening = Some(preview);
    Some(item)
}

#[test]
fn list_verbs_on_a_large_catalogue_takes_under_ten_ms() {
    use crate::core_body::part_a::pack::{LIST_VERBS, Nothing, VerbListed};
    use core_base::register::Name;
    use core_grant::Reach;
    use core_pack_api::VerbDecl;
    use proofs_host::{Build, Vault, calling_pack, decode, done, log_place};
    use std::time::{Duration, Instant};

    let (pack, body) = calling_pack::calling_any([]);
    let build = Build::default().with_pack(pack, body).linked_before(|d| {
        let form = d.verbs[0].input.clone();
        d.verbs.extend((0..650).map(|i| {
            let name = Name::parse(&format!("{}.item{i}", d.name)).unwrap();
            VerbDecl::read(name, form.clone(), form.clone())
        }));
    });
    let pack = build.compiled[0].clone();
    let mut vault = Vault::open(build);
    vault.install(&pack);
    let reader = vault.let_in("reader", None);
    for verb in pack.verbs.iter().skip(1).take(500) {
        vault.give(
            Holder::person(reader.person),
            None,
            std::slice::from_ref(&verb.power),
            Reach::Vault,
        );
    }
    assert!(vault.standing_grants().len() >= 500);
    // Time complete calls, including encoding the list but not the client's decoding.
    let mut list = || {
        let start = Instant::now();
        let answer = vault.owner_answer(LIST_VERBS, &Nothing, log_place());
        let elapsed = start.elapsed();
        let rows: Vec<VerbListed> = decode(&done(answer, &LIST_VERBS).0);
        assert!(
            rows.iter()
                .filter(|v| v.owner == pack.name && v.granted)
                .count()
                >= 650
        );
        elapsed
    };
    list();
    let best = (0..5).map(|_| list()).min().unwrap();
    assert!(
        best < Duration::from_millis(10),
        "pack.list_verbs: {best:?}"
    );
}
