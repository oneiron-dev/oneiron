//! Unified missing-power decision for `checkin.answer` (both legacy `owner_open` requests and
//! direct `held::hold_for_power` asks).
//!
//! Uses only the Gate's verified direct-answer facts ([`Direct`] / [`PowerDirect`]): loads the
//! ask, verifies binding and live answerer authority/step-up, settles once through Check-in's
//! single [`core_checkin::answer_with`], and on a NEW `ApproveAlways` settlement joins one
//! durable Grant change via [`give::draft_and_verify`] (no new Grant needed on exact replay).

mod give;

use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, decode_answer_args};
use crate::core_body::{part_a, part_b};
use crate::types::{ActDraft, CallId, CoreAnswer, CoreFacts, Origin, ReadState};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::ask::{AnswererNow, AskRow, PowerEvidence, SettledBy};
use core_checkin::{
    ACT_ONCE_YES, AnswerGiven, AskId, AskTo, Here, OnceYes, ProofKind, Reply, answer_with_owner,
};
use core_decls::grant::{PactId, powers};
use core_decls::setting::Loss;
use core_gate_read::judge::{self, ProvedActor};
use core_gate_read::opening::{
    GrantBeneficiary, GrantChangeTarget, OnceTarget, OpeningBinding, OpeningSource, normalize_reach,
};
use core_grant::Reach;
use core_pack_api::{ActContext, ActInput};
use core_people::{KeyClass, KeyState, PersonId, PersonKind, Proved, Rooting, Strength};
use core_rows::scope::Place;
use core_rows::store::{Batch, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// Sudo step-up record returned when a hosted sign-in Owner answered under active sudo mode,
/// matching `core_gate_read::judge::sudo_in_place_of_a_key`.
pub type SudoUse = (PersonId, core_checkin::SudoRow, u64);

/// Gate-verified direct-answer facts for [`decide`]. Never constructed from caller arguments.
#[derive(Clone, Debug)]
pub struct Direct<'a> {
    pub call: CallId,
    pub origin: &'a Origin,
    pub actor: &'a ProvedActor,
    pub binding: &'a OpeningBinding,
    pub local_write: bool,
}

/// Extended Gate-verified direct-answer facts for [`decide_power`], supporting both normalized
/// legacy `owner_open` keys and exact act powers, non-Owner authorized holders on non-risky asks,
/// and optional explicit Role / Project durable Grant targets.
#[derive(Clone, Debug)]
pub struct PowerDirect<'a> {
    pub direct: Direct<'a>,
    /// Exact missing power to grant on `ApproveAlways`. When `None`, derived from
    /// `setting_key_power(&direct.binding.request.key)`.
    pub exact_power: Option<Name>,
    /// Legacy `owner_open` key name when the request uses an `owner_open` key; `None` on the
    /// pure exact-act-power route.
    pub legacy_key: Option<Name>,
    /// True when settling this ask requires a live Owner (risky / `owner_open` / program asks).
    pub requires_owner: bool,
    /// Optional explicit durable Grant target (Role or Project scope); `None` uses the default
    /// requester-at-this-reach target.
    pub grant_target: Option<&'a GrantChangeTarget>,
    /// Verified eligible non-widening upgrade pins when approving `pack.accept_non_widening_upgrades`
    /// with `Reply::ApproveOnce`. Never constructed from raw caller arguments.
    pub verified_batch_upgrades: Option<&'a part_a::pack::VerifiedBatchUpgradePins>,
    /// True for an act the log counts under an Owner's own signature alone (`RiskCause::OwnerCommits`): the yes
    /// commits the frozen call as the approving Owner's act, so no `checkin.once_yes` is signed for the requester.
    pub owner_commits: bool,
}

/// Conditional metadata for a missing-power `checkin.answer` call, exposing `grant.give` effects,
/// losses, class, and power on `ApproveAlways` without altering ordinary `checkin.answer` metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerMeta {
    pub ask: AskId,
    pub reply: Reply,
    pub program: bool,
    pub grants: bool,
    pub class: Name,
    pub effects: BTreeSet<Name>,
    pub losses: Vec<Loss>,
    pub extra_powers: Vec<Name>,
}

/// Returns missing-power answer metadata when `args.ask` names a real missing-power ask, or `None`
/// for ordinary, hand-over, or absent asks.
/// An explicit durable Grant to a role also requires `grant.assign_role`.
pub fn answer_meta_with_target(
    view: &dyn View,
    args: &AnswerArgs,
    grant_target: Option<&GrantChangeTarget>,
) -> Result<Option<AnswerMeta>, Refusal> {
    let Ok((ask, _)) = core_checkin::read_ask(view, args.ask) else {
        return Ok(None);
    };
    if !ask.is_power_ask() || ask.is_handover() {
        return Ok(None);
    }
    let program = is_program_ask(&ask);
    let grants = args.reply == Reply::ApproveAlways && !program;
    let effects = if grants {
        [
            part_b::effects::GRANTS,
            core_checkin::effects::WORLD_WIDENING,
        ]
        .into_iter()
        .collect()
    } else {
        BTreeSet::new()
    };
    let (class, losses, mut extra_powers) = if grants {
        (
            core_checkin::classes::WIDEN_OTHERS_GRANT,
            vec![Loss::SecretLeaving],
            vec![powers::GIVE],
        )
    } else {
        (
            core_checkin::classes::REVERSIBLE_WORK,
            Vec::new(),
            Vec::new(),
        )
    };
    if grants && grant_target.is_some_and(|t| matches!(t.beneficiary, GrantBeneficiary::Role(_))) {
        extra_powers.push(powers::ASSIGN_ROLE);
    }
    Ok(Some(AnswerMeta {
        ask: args.ask,
        reply: args.reply,
        program,
        grants,
        class,
        effects,
        losses,
        extra_powers,
    }))
}

/// Conditional effects reached by a `checkin.answer` call, queried through `core_body::reaches`.
///
/// Only `Reply::ApproveAlways` on a missing-power ask reaches Grant effects (`grant.grants` and
/// `checkin.effect.world_widening`), keeping an agent Owner's widening subject to affected parties
/// under `core_checkin::decide_with_guards`.
pub fn answer_reaches(view: &dyn View, input: &[u8]) -> Result<BTreeSet<Name>, Refusal> {
    if input.is_empty() {
        return Ok(BTreeSet::new());
    }
    let (args, grant_target) = decode_answer_args(input)?;
    Ok(answer_meta_with_target(view, &args, grant_target.as_ref())?
        .map_or_else(BTreeSet::new, |meta| meta.effects))
}

/// Compatibility entry for Owner-only `owner_open` decisions; forwards directly into
/// [`decide_power`].
pub fn decide(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    direct: &Direct<'_>,
) -> Result<(CoreAnswer, Option<SudoUse>), Refusal> {
    let power_direct = PowerDirect {
        direct: direct.clone(),
        exact_power: None,
        legacy_key: Some(direct.binding.request.key.clone()),
        requires_owner: true,
        grant_target: None,
        verified_batch_upgrades: None,
        owner_commits: false,
    };
    decide_power(read, cx, view, facts, args, &power_direct)
}

/// Executes the unified missing-power decision for `checkin.answer` through Check-in's single
/// [`core_checkin::answer_with`].
pub fn decide_power(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    power_direct: &PowerDirect<'_>,
) -> Result<(CoreAnswer, Option<SudoUse>), Refusal> {
    let direct = &power_direct.direct;
    check_reply_allowed(args.reply)?;
    let ask = load_power_ask(view, args.ask)?;
    let reach = check_context_and_binding(read, cx, facts, args, direct, &ask)?;
    let power_name = resolve_power_name(power_direct)?;
    let verified = verify_answerer_and_step_up(
        read,
        cx,
        facts,
        args,
        power_direct,
        &power_name,
        reach,
        &ask.act.place,
    )?;
    verify_live_answer_reach(read, direct.actor, reach, &ask.act.place)?;
    let program = is_program_ask(&ask);
    check_program_rules(&ask, args, program, &verified.live_authorizers)?;
    let frozen_write = check_once_rules(args.reply, direct)?;
    let grant_decision = args.reply == Reply::ApproveAlways;
    if grant_decision
        && (power_direct.owner_commits
            || direct
                .binding
                .request
                .target
                .as_ref()
                .is_some_and(|t| !core_gate_read::missing_power::may_approve_always(&t.verb)))
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "this act is approved once for its exact arguments: no standing Grant is given for it",
        ));
    }

    // Detect an exact replay BEFORE running durable-grant or once-yes preflight so replaying a
    // settled reply needs no new Grant check or signed act draft (CK-10).
    let is_exact_replay = ask.settlement.as_ref().is_some_and(|first| {
        first.how == SettledBy::Answer
            && first.by.contains(&verified.answerer)
            && first.reply == args.reply
            && first.effect == args.effect
            && first.proof == Some(args.proof)
    });

    let once_draft = if args.reply == Reply::ApproveOnce
        && facts.folded.rooted
        && !is_exact_replay
        && !power_direct.owner_commits
    {
        let target = direct.binding.request.target.as_ref().ok_or_else(|| {
            Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "ApproveOnce is offered only for an attached write",
            )
        })?;
        let target_digest = once_target_digest_with(
            read,
            view,
            &target.verb,
            direct.binding.place,
            &target.frame,
            power_direct.verified_batch_upgrades,
        )?;
        let once = OnceYes {
            ask: args.ask,
            held_act: ask.act.held_act,
            effect: ask.act.effect,
            requester: ask.asker,
            verb: target.verb.clone(),
            power: power_name.clone(),
            opening_key: power_direct.legacy_key.clone(),
            reach,
            target_digest,
            program,
        };
        Some(ActDraft {
            kind: ACT_ONCE_YES,
            payload: postcard::to_allocvec(&once).expect("OnceYes encodes"),
        })
    } else {
        None
    };

    let effective_target = power_direct
        .grant_target
        .cloned()
        .unwrap_or_else(|| GrantChangeTarget::person(ask.asker, reach));

    let checked_give = if grant_decision && !is_exact_replay {
        Some(give::preflight(
            read,
            facts,
            &ask,
            verified.answerer,
            power_name,
            effective_target,
            power_direct.requires_owner,
            direct.actor,
        )?)
    } else {
        None
    };

    let live_holders = verified.live_authorizers.keys().copied().collect();
    let evidence = PowerEvidence {
        verified: Some(verified.answerer),
        live_authorizers: verified.live_authorizers,
        frozen_write,
        grant_decision,
        requires_owner: power_direct.requires_owner,
    };
    let given = AnswerGiven {
        ask: args.ask,
        by: verified.answerer,
        reply: args.reply,
        proof: args.proof,
        strength: verified.strength,
        effect: args.effect,
    };
    let now_values = AnswererNow {
        may_answer: true,
        live_holders,
    };
    let here = Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    };
    let is_owner = core_grant::is_owner(verified.answerer, &read.folded.grant, &read.folded.people);
    let outcome = answer_with_owner(view, &given, &now_values, Some(&evidence), is_owner, &here)?;
    if outcome.batch.is_empty() {
        return Ok((
            CoreAnswer {
                output: part_b::output(&outcome.settlement),
                batch: Batch::new(),
                acts: Vec::new(),
            },
            None,
        ));
    }

    let sudo_use = if power_direct.requires_owner {
        judge::sudo_in_place_of_a_key(read, direct.actor)
    } else {
        None
    };
    let settled_once = outcome
        .settlement
        .as_ref()
        .is_some_and(|s| s.reply == Reply::ApproveOnce);
    let (batch, acts) = match checked_give {
        Some(checked) => {
            let give_answer = give::draft_and_verify(read, cx, view, facts, &checked)?;
            (outcome.batch.and(give_answer.batch), give_answer.acts)
        }
        None => (
            outcome.batch,
            once_draft.filter(|_| settled_once).into_iter().collect(),
        ),
    };
    Ok((
        CoreAnswer {
            output: part_b::output(&outcome.settlement),
            batch,
            acts,
        },
        sudo_use,
    ))
}

struct VerifiedAnswerer {
    answerer: PersonId,
    strength: Strength,
    live_authorizers: BTreeMap<PersonId, PersonKind>,
}

fn is_program_ask(ask: &AskRow) -> bool {
    ask.is_program_power_ask() || matches!(ask.to, AskTo::OwnProof(_))
}

fn check_reply_allowed(reply: Reply) -> Result<(), Refusal> {
    if reply == Reply::StopAsking {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "StopAsking is refused on a missing-power ask",
        ));
    }
    Ok(())
}

fn resolve_power_name(power_direct: &PowerDirect<'_>) -> Result<Name, Refusal> {
    if let Some(power) = &power_direct.exact_power {
        return Ok(power.clone());
    }
    core_grant::judge::setting_key_power(&power_direct.direct.binding.request.key).ok_or_else(
        || {
            Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "this Setting key has no valid setting.key.<K> Grant power",
            )
        },
    )
}

fn load_power_ask(view: &dyn View, id: AskId) -> Result<AskRow, Refusal> {
    let (ask, _) = core_checkin::read_ask(view, id)?;
    if !ask.is_power_ask() || ask.is_handover() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "this ask is not a missing-power ask",
        ));
    }
    Ok(ask)
}

fn check_context_and_binding(
    read: &ReadState,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    direct: &Direct<'_>,
    ask: &AskRow,
) -> Result<Reach, Refusal> {
    if facts.called_by.is_some() || cx.actor != cx.for_whom {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "a missing-power answer requires the holder acting directly for themself",
        ));
    }
    if facts.machine != read.machine
        || facts.copy != read.copy
        || facts.folded.rooted != read.folded.rooted
        || facts.folded.vault.vault() != read.folded.vault.vault()
    {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "the answer facts do not match the live read state",
        ));
    }
    if ask.decides_on != read.machine || direct.binding.machine != read.machine {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "this ask is decided on another machine",
        ));
    }
    check_binding_matches_ask(read, cx, args, direct.binding, ask)
}

fn check_binding_matches_ask(
    read: &ReadState,
    cx: &ActContext,
    args: &AnswerArgs,
    binding: &OpeningBinding,
    ask: &AskRow,
) -> Result<Reach, Refusal> {
    let reach = normalize_reach(ask.act.reach);
    let coordinates_match = binding.vault == read.folded.vault.vault()
        && binding.ask == args.ask
        && binding.requester == ask.asker
        && binding.fork == ask.fork
        && binding.place == ask.act.place
        && cx.place == ask.act.place
        && normalize_reach(binding.reach) == reach
        && binding.effect == Some(ask.act.effect)
        && args.effect == ask.act.effect;
    if !coordinates_match {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the answer binding does not match the stored ask",
        ));
    }
    let has_prog = ask.is_program_power_ask();
    let own_proof = matches!(ask.to, AskTo::OwnProof(_));
    let source_program = matches!(binding.source, OpeningSource::Program { .. });
    if has_prog != own_proof || own_proof != source_program {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the binding source disagrees with the ask's program provenance",
        ));
    }
    Ok(reach)
}

#[allow(clippy::too_many_arguments)]
fn verify_answerer_and_step_up(
    read: &ReadState,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    power_direct: &PowerDirect<'_>,
    power_name: &Name,
    reach: Reach,
    place: &core_rows::scope::Place,
) -> Result<VerifiedAnswerer, Refusal> {
    let direct = &power_direct.direct;
    direct.binding.check_for(
        direct.call,
        direct.origin,
        direct.actor,
        args.reply,
        args.proof,
        power_direct.grant_target,
    )?;
    let by = part_b::person_of(cx)?;
    let ProvedActor::Person(proved) = direct.actor else {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "a missing-power answer requires a proved person",
        ));
    };
    if by != proved.person || direct.binding.owner != proved.person {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "the context actor does not match the proved answerer",
        ));
    }
    let live_kind = read.folded.people.kind(&by).ok_or_else(|| {
        Refusal::new(
            core_checkin::words::NOT_AN_OWNER,
            "the answerer is not in the vault",
        )
    })?;
    if live_kind != direct.binding.owner_kind {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the binding kind does not match People's live record",
        ));
    }

    if power_direct.requires_owner {
        if !judge::proved_owner(read, direct.actor) {
            return Err(Refusal::new(
                core_people::words::NOT_OWNER_GRADE,
                "a risky power answer requires a live Owner proved at owner grade",
            ));
        }
        verify_live_credential(read, proved, true)?;
        if !facts.grant_basis().is_direct_owner() {
            return Err(Refusal::new(
                core_checkin::words::OWNER_ONLY,
                "only a live Owner acting directly may answer a risky power ask",
            ));
        }
        judge::more_than_a_sign_in(read, direct.actor)?;
        if let Some((_, row, idle)) = judge::sudo_in_place_of_a_key(read, direct.actor)
            && core_checkin::sudo_in_force(Some(row), facts.times.authority, idle).is_none()
        {
            return Err(Refusal::new(
                core_checkin::words::SUDO_LAPSED,
                "the sudo step-up lapsed before this answer",
            ));
        }
        let live_owners = live_owners_map(read);
        if !live_owners.contains_key(&by) {
            return Err(Refusal::new(
                core_checkin::words::NOT_AN_OWNER,
                "only a live Owner may answer a risky power ask",
            ));
        }
        return Ok(VerifiedAnswerer {
            answerer: by,
            strength: proved.strength,
            live_authorizers: live_owners,
        });
    }

    // Non-risky missing power: a reached authorized holder (or live Owner) may answer.
    // Judged through the ONE G2 judgement (`ordinary_answer_power`): log Grants and role table
    // Setting alone, never local pack presets.
    verify_live_credential(read, proved, false)?;
    let chain = judge::parent_chain_of(read, place)?;
    let allowed = judge::ordinary_answer_power_live(read, by, power_name, &reach, &chain, false)
        .ok_or_else(|| {
            Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("no standing Grant gives {power_name} here"),
            )
        })?;
    judge::not_paused(read, &allowed, &chain)?;
    let mut live_authorizers = live_owners_map(read);
    live_authorizers.insert(by, live_kind);
    Ok(VerifiedAnswerer {
        answerer: by,
        strength: proved.strength,
        live_authorizers,
    })
}

fn verify_live_credential(
    read: &ReadState,
    proved: &Proved,
    require_owner_grade: bool,
) -> Result<(), Refusal> {
    let people = &read.folded.people;
    match proved.kind {
        core_people::ProofKind::Key { key, class } => {
            verify_live_key(people, proved, key, class, require_owner_grade)
        }
        core_people::ProofKind::SignIn => {
            if !require_owner_grade {
                if !people.is_in(&proved.person) {
                    return Err(Refusal::new(
                        core_checkin::words::NOT_ON_RUNG,
                        "the answerer is not in the vault",
                    ));
                }
                return Ok(());
            }
            let hosted = matches!(read.folded.rooting(), Rooting::Hosted { .. });
            let first = people.first_person() == Some(proved.person);
            if !hosted || !first || people.owner_key_required() || !proved.owner_grade {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "sign-in is not an owner-grade proof in this vault state",
                ));
            }
            Ok(())
        }
        core_people::ProofKind::OneMachine => {
            let first = people.first_person() == Some(proved.person);
            if read.folded.rooted
                || read.folded.rooting() != Rooting::None
                || !first
                || (require_owner_grade && !proved.owner_grade)
            {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "one-machine proof is only valid for the first Owner on a vault with no root",
                ));
            }
            Ok(())
        }
    }
}

fn verify_live_key(
    people: &core_people::PeoplePart,
    proved: &Proved,
    key: core_secret::PublicKey,
    class: KeyClass,
    require_owner_grade: bool,
) -> Result<(), Refusal> {
    let Some(rec) = people.key_record(&key) else {
        return Err(Refusal::new(
            core_people::words::KEY_NOT_BOUND,
            "the answering key is not live in People",
        ));
    };
    let live_record = rec.person == proved.person
        && rec.class == class
        && rec.state == KeyState::With
        && (!require_owner_grade || rec.owner_grade);
    if !live_record {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "the answering key is not a live key of this answerer",
        ));
    }
    match class {
        KeyClass::Device | KeyClass::Passkey => {
            let live = core_people::proof::resolve_key(people, &key)?;
            if live.person != proved.person
                || (require_owner_grade && !live.owner_grade)
                || live.strength < proved.strength
            {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "the answering key does not hold the proved strength",
                ));
            }
        }
        KeyClass::RecoveryRoot => {
            let kit_live = people.recovery_root_holder(&key) == Some(proved.person)
                && people.person_of_key(&key) == Some(proved.person)
                && people.kit_anchor_of(&proved.person).is_some()
                && !rec.limited
                && proved.strength >= Strength::Key
                && (!require_owner_grade || proved.owner_grade);
            if !kit_live {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "a recovery root requires full live kit proof",
                ));
            }
        }
    }
    Ok(())
}

fn verify_live_answer_reach(
    read: &ReadState,
    actor: &ProvedActor,
    reach: Reach,
    place: &core_rows::scope::Place,
) -> Result<(), Refusal> {
    let answer_verb = part_b::checkin::verbs()
        .into_iter()
        .find(|v| v.decl.name == ANSWER)
        .ok_or_else(|| {
            Refusal::new(
                core_checkin::words::OTHER_ACT,
                "checkin.answer verb missing",
            )
        })?;
    let answer_power =
        judge::judge_power_under(read, &answer_verb.decl, &ANSWER, reach, actor, None, place)?;
    if answer_power.is_proposal_grant() {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "a proposal-only checkin.answer grant cannot settle a missing-power ask",
        ));
    }
    Ok(())
}

fn live_owners_map(read: &ReadState) -> BTreeMap<PersonId, PersonKind> {
    core_grant::owners(&read.folded.grant, &read.folded.people)
        .into_iter()
        .filter_map(|p| read.folded.people.kind(&p).map(|k| (p, k)))
        .collect()
}

fn check_program_rules(
    ask: &AskRow,
    args: &AnswerArgs,
    program: bool,
    live_authorizers: &BTreeMap<PersonId, PersonKind>,
) -> Result<(), Refusal> {
    if !program {
        return Ok(());
    }
    if args.reply == Reply::ApproveAlways {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "ApproveAlways is not offered for a sole-Owner program ask",
        ));
    }
    if args.proof != ProofKind::HolderKey
        || live_authorizers.len() != 1
        || ask.to != AskTo::OwnProof(ask.asker)
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a sole-Owner program ask requires genuine HolderKey proof from the sole live Owner",
        ));
    }
    Ok(())
}

fn check_once_rules(reply: Reply, direct: &Direct<'_>) -> Result<bool, Refusal> {
    let frozen_write = direct.binding.request.target.is_some() && direct.local_write;
    if reply == Reply::ApproveOnce && !frozen_write {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "ApproveOnce is offered only for an attached write",
        ));
    }
    Ok(frozen_write)
}

/// Computes the canonical [`OnceTarget`] digest for a frozen held write frame so a signed
/// `checkin.once_yes` binds the exact target operation and operands verified by the fold on
/// every machine.
///
/// Fails closed for `pack.accept_non_widening_upgrades`: callers MUST use
/// [`once_target_digest_with`] with a [`part_a::pack::VerifiedBatchUpgradePins`] computed against
/// real compiled declarations, bodies, installed catalogue, proved catalogue base, and install
/// checks.
pub fn once_target_digest(
    read: &ReadState,
    view: &dyn View,
    verb: &Name,
    place: Place,
    frame_bytes: &[u8],
) -> Result<Id, Refusal> {
    once_target_digest_with(read, view, verb, place, frame_bytes, None)
}

/// Same as [`once_target_digest`] with an explicit [`part_a::pack::VerifiedBatchUpgradePins`]
/// for `pack.accept_non_widening_upgrades`.
pub fn once_target_digest_with(
    read: &ReadState,
    view: &dyn View,
    verb: &Name,
    place: Place,
    frame_bytes: &[u8],
    verified_batch_upgrades: Option<&part_a::pack::VerifiedBatchUpgradePins>,
) -> Result<Id, Refusal> {
    let invalid = || {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            "the attached target frame is not a canonical ActInput encoding",
        )
    };
    let (frame, rest) =
        postcard::take_from_bytes::<ActInput>(frame_bytes).map_err(|_| invalid())?;
    if !rest.is_empty() || frame.encode() != frame_bytes {
        return Err(invalid());
    }
    let args = frame.args.as_slice();
    let target = if *verb == part_a::scope::ADD_TO_ROOM {
        let a: part_a::scope::RoomAdd = decode_exact(args)?;
        let room = read
            .folded
            .scope
            .rooms
            .get(&a.room)
            .cloned()
            .or_else(|| {
                view.get(&RowKey::by_id(core_scope::TABLE_ROOM, a.room))
                    .and_then(|row| core_scope::room::RoomRoster::from_bytes(&row.body).ok())
            })
            .ok_or_else(|| {
                Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    "the target room for this once-yes does not exist on this machine",
                )
            })?;
        let role = a.role.unwrap_or_else(|| room.roles().on_add().clone());
        OnceTarget::ScopeAddToRoom {
            room: a.room,
            who: a.who,
            history: a.history,
            role,
        }
    } else if *verb == part_a::scope::SET_ROOM_ROLE {
        let a: part_a::scope::RoomRole = decode_exact(args)?;
        OnceTarget::ScopeSetRoomRole {
            room: a.room,
            who: a.who,
            role: a.role,
        }
    } else if *verb == part_a::scope::REMOVE_FROM_ROOM {
        let a: part_a::scope::RoomMember = decode_exact(args)?;
        OnceTarget::ScopeRemoveFromRoom {
            room: a.room,
            who: a.who,
        }
    } else if *verb == part_a::scope::LINK_ROOM_PROJECT {
        let a: part_a::scope::LinkRoomProject = decode_exact(args)?;
        OnceTarget::ScopeLinkRoomProject {
            room: a.room,
            project: a.project,
        }
    } else if *verb == part_a::scope::START_THREAD {
        let room: Id = decode_exact(args)?;
        OnceTarget::ScopeStartThread { room, place }
    } else if *verb == part_a::scope::ADD_TO_THREAD {
        let a: part_a::scope::ThreadAdd = decode_exact(args)?;
        OnceTarget::ScopeAddToThread {
            thread: a.thread,
            who: a.who,
            history: a.history,
        }
    } else if *verb == part_a::scope::REMOVE_FROM_THREAD {
        let a: part_a::scope::ThreadMember = decode_exact(args)?;
        OnceTarget::ScopeRemoveFromThread {
            thread: a.thread,
            who: a.who,
        }
    } else if *verb == part_b::machine::SET_NAME {
        let a: part_b::machine::NameArgs = decode_exact(args)?;
        let display = core_machine::DisplayName::try_from(a.name)
            .map_err(|why| Refusal::new(core_gate_read::words::INPUT_UNREADABLE, why))?;
        OnceTarget::MachineSetName {
            machine: a.machine,
            name: display.as_str().to_owned(),
        }
    } else if *verb == part_b::people::LET_BACK_IN {
        let a: part_b::people::LetBackInArgs = decode_exact(args)?;
        OnceTarget::PeopleLetBackIn { person: a.person }
    } else if *verb == part_b::grant_pact_disconnect::PACT_DISCONNECT {
        let pact: PactId = decode_exact(args)?;
        OnceTarget::GrantPactDisconnect { pact }
    } else if *verb == part_b::grant_pact_resign::PACT_RESIGN {
        let a: core_grant::pact::PactSignedTerms = decode_exact(args)?;
        OnceTarget::GrantPactResign {
            peer_vault: a.peer_vault,
            terms: a.terms,
        }
    } else if *verb == part_b::people::ACCEPT {
        let a: part_b::people::InvitationArgs = decode_exact(args)?;
        let (inv, _) =
            core_people::invitation::read_invitation(view, &a.invitation).ok_or_else(|| {
                Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    "the target invitation for this once-yes does not exist on this machine",
                )
            })?;
        OnceTarget::PeopleAdmit {
            person: inv.person,
            kind: inv.kind,
            invitation: Some(inv.id),
        }
    } else if *verb == part_b::people::ENROL_KEY {
        let (person, key, class) = match decode_exact::<part_b::people::EnrolPinnedKeyArgs>(args) {
            Ok(p) => (p.person, p.key, p.class),
            Err(_) => {
                let a: part_b::people::EnrolKeyArgs = decode_exact(args)?;
                (a.person, a.key, a.class)
            }
        };
        OnceTarget::PeopleEnrolKey { person, key, class }
    } else if *verb == part_b::people::PUT_OUT {
        let a: part_b::people::PutOutArgs = decode_exact(args)?;
        OnceTarget::PeoplePutOut {
            person: a.person,
            how: a.how,
        }
    } else if *verb == part_b::people::REMOVE_KEY {
        let a: part_b::people::RemoveKeyArgs = decode_exact(args)?;
        OnceTarget::PeopleRemoveKey {
            person: a.person,
            key: a.key,
        }
    } else if *verb == part_b::machine::NAME_AGENT {
        let a: core_machine::acts::AgentNamed = decode_exact(args)?;
        OnceTarget::MachineNameAgent {
            agent: a.agent,
            machine: a.machine,
            moved_from: a.moved_from,
        }
    } else if *verb == core_pack::verbs::INSTALL || *verb == core_pack::verbs::UPGRADE {
        let decl = super::held_operands::declaration_brought(verb, args).ok_or_else(|| {
            Refusal::new(
                core_gate_read::words::INPUT_UNREADABLE,
                "the attached install names no declaration a once-yes can bind, or also changes Settings",
            )
        })?;
        OnceTarget::PackInstall { pin: decl.pin() }
    } else if *verb == core_pack::verbs::ACCEPT_UPGRADE {
        let decl = core_pack_api::Declaration::decode(args)?;
        OnceTarget::PackInstall { pin: decl.pin() }
    } else if *verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES {
        let a: part_a::pack::AcceptNonWideningUpgradesArgs = decode_exact(args)?;
        let Some(verified) = verified_batch_upgrades else {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "pack.accept_non_widening_upgrades once-yes requires verified eligible non-widening pins",
            ));
        };
        let requested = core_gate_read::opening::canonical_batch_upgrade_pins(&a.upgrades);
        if !verified.pins().iter().all(|pin| requested.contains(pin)) {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "verified non-widening upgrade pins do not match the frozen request",
            ));
        }
        OnceTarget::PackAcceptNonWideningUpgrades {
            pins: verified.pins().to_vec(),
        }
    } else if *verb == part_a::setting::SET {
        let (a, proof, mode) = core_setting::decode_write_args::<part_a::setting::SlotValue>(args)
            .map_err(|_| {
                Refusal::new(
                    core_gate_read::words::INPUT_UNREADABLE,
                    "the attached target arguments do not decode",
                )
            })?;
        if proof.is_some() {
            return Err(Refusal::new(
                core_gate_read::words::INPUT_UNREADABLE,
                "governed setting writes do not use direct-power once-yes",
            ));
        }
        match mode {
            core_decls::setting::WriteMode::Value => OnceTarget::SettingSet {
                key: a.key,
                place: a.place,
                value: core_setting::encode_value(&a.value),
            },
            core_decls::setting::WriteMode::Pin => OnceTarget::SettingPinSet {
                key: a.key,
                place: a.place,
                value: core_setting::encode_value(&a.value),
            },
        }
    } else if *verb == part_a::setting::CLEAR {
        let (a, proof, mode) = core_setting::decode_write_args::<part_a::setting::Slot>(args)
            .map_err(|_| {
                Refusal::new(
                    core_gate_read::words::INPUT_UNREADABLE,
                    "the attached target arguments do not decode",
                )
            })?;
        if proof.is_some() {
            return Err(Refusal::new(
                core_gate_read::words::INPUT_UNREADABLE,
                "governed setting writes do not use direct-power once-yes",
            ));
        }
        match mode {
            core_decls::setting::WriteMode::Value => OnceTarget::SettingClear {
                key: a.key,
                place: a.place,
            },
            core_decls::setting::WriteMode::Pin => OnceTarget::SettingPinClear {
                key: a.key,
                place: a.place,
            },
        }
    } else {
        OnceTarget::Frame {
            verb: verb.clone(),
            place,
            frame: frame_bytes.to_vec(),
        }
    };
    Ok(target.digest())
}

fn decode_exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    let invalid = || {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            "the attached target arguments do not decode",
        )
    };
    let (value, rest) = postcard::take_from_bytes::<T>(bytes).map_err(|_| invalid())?;
    if !rest.is_empty() {
        return Err(invalid());
    }
    Ok(value)
}
