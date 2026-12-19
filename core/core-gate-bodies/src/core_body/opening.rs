//! Opening-specific Owner decision for `checkin.answer` (Ruling 0015 §§2, 4).
//!
//! Uses only the Gate's verified direct-answer facts ([`Direct`]): loads the real tagged ask,
//! recomputes the choice binding, enforces live Owner standing and risky-change step-up on every
//! reply (including `Deny`), settles once through `core_checkin::ask::opening::settle`, and on a
//! new `ApproveAlways` settlement drafts a fresh, separate ordinary `grant.give` for the single
//! requester naming only `setting_key_power(K)`.

mod give;

use crate::core_body::part_b;
use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
use crate::types::{CallId, CoreAnswer, CoreFacts, Origin, ReadState};
use core_base::register::{Name, Refusal};
use core_checkin::ask::opening::{Evidence, is_opening, settle};
use core_checkin::ask::{AskRow, SettledBy, Settlement};
use core_checkin::{AnswerGiven, AskId, AskTo, Here, ProofKind, Reply};
use core_decls::grant::{OwnerAccess, powers};
use core_decls::setting::Loss;
use core_gate_read::judge::{self, ProvedActor};
use core_gate_read::opening::{OpeningBinding, OpeningChoice, OpeningSource, normalize_reach};
use core_grant::Reach;
use core_pack_api::ActContext;
use core_people::{KeyClass, KeyState, PersonId, PersonKind, Proved, Rooting, Strength};
use core_rows::store::{Batch, View};
use std::collections::{BTreeMap, BTreeSet};

const PROGRAM_TAG: Name = Name::new("checkin.opening_program");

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

/// Conditional metadata for an opening `checkin.answer` call, exposing `grant.give` effects,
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

/// Returns opening answer metadata when `args.ask` names a real tagged opening ask, or `None` for
/// ordinary, hand-over, or absent asks.
pub fn answer_meta(view: &dyn View, args: &AnswerArgs) -> Result<Option<AnswerMeta>, Refusal> {
    let Ok((ask, _)) = core_checkin::read_ask(view, args.ask) else {
        return Ok(None);
    };
    if !is_opening(&ask) || ask.is_handover() {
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
    let (class, losses, extra_powers) = if grants {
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
/// Only `Reply::ApproveAlways` on a tagged opening ask reaches Grant effects (`grant.grants` and
/// `checkin.effect.world_widening`), keeping an agent Owner's widening subject to affected parties
/// under `core_checkin::decide_with_guards`.
pub fn answer_reaches(view: &dyn View, input: &[u8]) -> Result<BTreeSet<Name>, Refusal> {
    if input.is_empty() {
        return Ok(BTreeSet::new());
    }
    let args: AnswerArgs = part_b::args(&ANSWER, input)?;
    Ok(answer_meta(view, &args)?.map_or_else(BTreeSet::new, |meta| meta.effects))
}

/// Executes the opening-specific Owner decision for `checkin.answer` using only Gate-verified
/// direct facts.
pub fn decide(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    direct: &Direct<'_>,
) -> Result<(CoreAnswer, Option<SudoUse>), Refusal> {
    let choice = reply_choice(args.reply)?;
    let ask = load_opening_ask(view, args.ask)?;
    let reach = check_context_and_binding(read, cx, facts, args, direct, &ask)?;
    let verified = verify_owner_and_step_up(read, cx, facts, args, direct, choice)?;
    verify_live_owner_reach(read, direct.actor, reach, &ask.act.place)?;
    let program = is_program_ask(&ask);
    check_program_rules(&ask, args, program, &verified.live_owners)?;
    let frozen_write = check_once_rules(args.reply, direct)?;
    let grant_decision = args.reply == Reply::ApproveAlways;
    let checked_give = if grant_decision {
        Some(give::preflight(
            read,
            facts,
            &ask,
            verified.owner,
            &direct.binding.request.key,
            reach,
            direct.actor,
        )?)
    } else {
        None
    };

    let evidence = Evidence {
        verified: Some(verified.owner),
        live_owners: verified.live_owners,
        frozen_write,
        grant_decision,
    };
    let given = AnswerGiven {
        ask: args.ask,
        by: verified.owner,
        reply: args.reply,
        proof: args.proof,
        strength: verified.strength,
        effect: args.effect,
    };
    let here = Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    };
    let (settle_batch, settled_new) = settle(view, &given, &evidence, &here)?;
    if !settled_new {
        return Ok((
            CoreAnswer {
                output: part_b::output(&ask.settlement),
                batch: Batch::new(),
                acts: Vec::new(),
            },
            None,
        ));
    }

    let settlement = Settlement {
        reply: args.reply,
        by: vec![verified.owner],
        proof: Some(args.proof),
        how: SettledBy::Answer,
        effect: ask.act.effect,
        at: cx.at,
    };
    let sudo_use = judge::sudo_in_place_of_a_key(read, direct.actor);
    let (batch, acts) = match checked_give {
        Some(checked) => {
            let give_answer = give::draft_and_verify(read, cx, view, facts, &checked)?;
            (settle_batch.and(give_answer.batch), give_answer.acts)
        }
        None => (settle_batch, Vec::new()),
    };
    Ok((
        CoreAnswer {
            output: part_b::output(&Some(settlement)),
            batch,
            acts,
        },
        sudo_use,
    ))
}

struct VerifiedOwner {
    owner: PersonId,
    strength: Strength,
    live_owners: BTreeMap<PersonId, PersonKind>,
}

fn is_program_ask(ask: &AskRow) -> bool {
    ask.act.reaches.contains(&PROGRAM_TAG) || matches!(ask.to, AskTo::OwnProof(_))
}

fn reply_choice(reply: Reply) -> Result<OpeningChoice, Refusal> {
    match reply {
        Reply::ApproveOnce => Ok(OpeningChoice::ApproveOnce),
        Reply::ApproveAlways => Ok(OpeningChoice::ApproveAlways),
        Reply::Deny => Ok(OpeningChoice::Deny),
        Reply::StopAsking => Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "StopAsking is refused on an opening ask",
        )),
    }
}

fn load_opening_ask(view: &dyn View, id: AskId) -> Result<AskRow, Refusal> {
    let (ask, _) = core_checkin::read_ask(view, id)?;
    if !is_opening(&ask) || ask.is_handover() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "this ask is not a tagged opening ask",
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
            "an opening answer requires the Owner acting directly for themself",
        ));
    }
    if facts.machine != read.machine
        || facts.copy != read.copy
        || facts.folded.rooted != read.folded.rooted
        || facts.folded.vault.vault() != read.folded.vault.vault()
    {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "the opening answer facts do not match the live read state",
        ));
    }
    if ask.decides_on != read.machine || direct.binding.machine != read.machine {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "this opening ask is decided on another machine",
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
            "the opening binding does not match the stored tagged ask",
        ));
    }
    let has_tag = ask.act.reaches.contains(&PROGRAM_TAG);
    let own_proof = matches!(ask.to, AskTo::OwnProof(_));
    let source_program = matches!(binding.source, OpeningSource::Program { .. });
    if has_tag != own_proof || own_proof != source_program {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the opening binding source disagrees with the ask's program provenance",
        ));
    }
    Ok(reach)
}

fn verify_owner_and_step_up(
    read: &ReadState,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    direct: &Direct<'_>,
    choice: OpeningChoice,
) -> Result<VerifiedOwner, Refusal> {
    direct
        .binding
        .check(direct.call, direct.origin, direct.actor, choice, args.proof)?;
    let by = part_b::person_of(cx)?;
    let ProvedActor::Person(proved) = direct.actor else {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "an opening answer requires a proved Owner person",
        ));
    };
    if by != proved.person || direct.binding.owner != proved.person {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "the context actor does not match the proved Owner",
        ));
    }
    let live_kind = read.folded.people.kind(&by).ok_or_else(|| {
        Refusal::new(
            core_checkin::words::NOT_AN_OWNER,
            "the answering Owner is not in the vault",
        )
    })?;
    if live_kind != direct.binding.owner_kind {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the opening binding Owner kind does not match People's live record",
        ));
    }
    if !judge::proved_owner(read, direct.actor) {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "an opening answer requires a live Owner proved at owner grade",
        ));
    }
    verify_live_credential(read, proved)?;
    if facts.owner_access() != OwnerAccess::Direct {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "only a live Owner acting directly may answer an opening ask",
        ));
    }
    judge::more_than_a_sign_in(read, direct.actor)?;
    if let Some((_, row, idle)) = judge::sudo_in_place_of_a_key(read, direct.actor)
        && core_checkin::sudo_in_force(Some(row), facts.times.authority, idle).is_none()
    {
        return Err(Refusal::new(
            core_checkin::words::SUDO_LAPSED,
            "the sudo step-up lapsed before this opening answer",
        ));
    }
    let live_owners = live_owners_map(read);
    if !live_owners.contains_key(&by) {
        return Err(Refusal::new(
            core_checkin::words::NOT_AN_OWNER,
            "only a live Owner may answer an opening ask",
        ));
    }
    Ok(VerifiedOwner {
        owner: by,
        strength: proved.strength,
        live_owners,
    })
}

fn verify_live_credential(read: &ReadState, proved: &Proved) -> Result<(), Refusal> {
    let people = &read.folded.people;
    match proved.kind {
        core_people::ProofKind::Key { key, class } => verify_live_key(people, proved, key, class),
        core_people::ProofKind::SignIn => {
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
                || !proved.owner_grade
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
        && rec.owner_grade;
    if !live_record {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "the answering key is not a live owner-grade key of this Owner",
        ));
    }
    match class {
        KeyClass::Device | KeyClass::Passkey => {
            let live = core_people::proof::resolve_key(people, &key)?;
            if live.person != proved.person || !live.owner_grade || live.strength < proved.strength
            {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "the answering key does not hold the proved owner-grade strength",
                ));
            }
        }
        KeyClass::RecoveryRoot => {
            let kit_live = people.recovery_root_holder(&key) == Some(proved.person)
                && people.person_of_key(&key) == Some(proved.person)
                && people.kit_anchor_of(&proved.person).is_some()
                && !rec.limited
                && proved.strength >= Strength::Key
                && proved.owner_grade;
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

fn verify_live_owner_reach(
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
    judge::judge_power_under(read, &answer_verb.decl, &ANSWER, reach, actor, None, place)?;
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
    live_owners: &BTreeMap<PersonId, PersonKind>,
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
        || live_owners.len() != 1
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
            "ApproveOnce is offered only for a single-machine local attached write",
        ));
    }
    Ok(frozen_write)
}
