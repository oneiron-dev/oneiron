//! The Gate signs and folds Grant drafts in a rooted vault. Without a root,
//! `core_grant::rows::apply_on_one_machine_with_authority` applies the same
//! rules locally and returns rows for the commit.

use super::{args, draft, effects, output, person_of, read, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{classes, effects as guarded};
use core_base::fingerprint::Id;
use core_grant::fold::{OwnDataGive, PassMake};
use core_decls::grant::{EndChoice, Holder};
use core_people::PersonId;
use core_decls::grant::powers;
use core_grant::{PassId, act_kinds};
use core_grant::{Change, ChangeSet, GiveV2, Preview};
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_decls::setting::{Loss, Value};
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[path = "grant_openings.rs"]
mod grant_openings;
pub use grant_openings::GrantOpening;
pub use core_grant::fold::{Give, TakeBack};
pub use core_grant::{GrantId, GrantKind, GrantState, Reach};

pub const GIVE: Name = Name::new("grant.give");
pub const GIVE_V2: Name = Name::new("grant.give_v2");
pub const CIRCLE: Name = Name::new("grant.circle");
pub const BIND: Name = Name::new("grant.bind");
pub const LEAVE: Name = Name::new("grant.leave");
pub const BLOCK: Name = Name::new("grant.block");
pub const MOVE: Name = Name::new("grant.move");
pub const RELEASE: Name = Name::new("grant.release");
pub const MATERIALIZE: Name = Name::new("grant.materialize");
pub const PREVIEW: Name = Name::new("grant.preview");
pub const BADGES: Name = Name::new("grant.badges");
pub const GIVE_ROLE: Name = Name::new("grant.give_role");
pub const MAKE_OWNER: Name = Name::new("grant.make_owner");
pub const TAKE_BACK: Name = Name::new("grant.take_back");
pub const SHOW: Name = Name::new("grant.show");
pub const MAKE_PASS: Name = Name::new("grant.make_pass");
pub const GIVE_OWN_DATA: Name = Name::new("grant.give_own_data");
/// The Owner resumes a paused Grant of an app or agent (S19): its last use moves to now.
pub const RESUME: Name = Name::new("grant.resume");

/// `grant.give_role`: a role of the role table, at a reach.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleArgs {
    pub holder: Holder,
    pub role: Name,
    pub reach: Reach,
}

/// `grant.make_pass`: a one-time pass for one effect, admitted on this machine (OP-3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassArgs {
    pub holder: Holder,
    pub power: Name,
    pub reach: Reach,
    pub effect: Id,
    pub ends: Option<Moment>,
    pub fork: Option<Id>,
}

/// The Grants visible to this caller and the details attached to them by `grant.show`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub grants: Vec<(core_grant::Grant, GrantState)>,
    /// How each ended Grant of `grants` ended, one entry each, in the same order: of a Grant not
    /// shown, nothing.
    #[serde(default)]
    pub ends: Vec<GrantEndSeen>,
    /// Retired `owner_open` opening list, kept only for wire compatibility when decoding older
    /// `grant.show` bytes; `grant.show` now unconditionally returns an empty list.
    #[serde(default, deserialize_with = "grant_openings::read_list")]
    pub openings: Vec<GrantOpening>,
}

/// Ending details for one visible ended Grant in `grant.show`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantEndSeen {
    pub grant: core_grant::GrantId,
    pub cause: core_grant::EndCause,
    /// The authority clock of the act that ended it, as the log holds that act.
    pub ended_at: Option<Moment>,
    /// The person that act's signer speaks for: nobody for a Grant that ran out by its own end.
    pub ended_by: Option<PersonId>,
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let grants = [effects::GRANTS, guarded::WORLD_WIDENING];
    let edit = |verb: Name, power, run| CoreVerb {
        decl: write(
            verb,
            "grant.change_set",
            "grant.nothing",
            classes::WIDEN_OTHERS_GRANT,
            Undo::OneWay,
            &grants,
            &[Loss::SecretLeaving, Loss::OwnerLockedOut],
            power,
        ),
        run,
    };
    vec![
        CoreVerb {
            decl: write(
                GIVE_V2,
                "grant.give_v2",
                "grant.nothing",
                classes::WIDEN_OTHERS_GRANT,
                Undo::ByVerb { verb: TAKE_BACK },
                &grants,
                &[Loss::SecretLeaving],
                powers::GIVE,
            ),
            run: give_v2,
        },
        edit(CIRCLE, powers::GIVE, |c, v, i, f| {
            change(CIRCLE, c, v, i, f)
        }),
        edit(BIND, powers::ASSIGN_ROLE, |c, v, i, f| {
            change(BIND, c, v, i, f)
        }),
        edit(LEAVE, powers::READ, |c, v, i, f| change(LEAVE, c, v, i, f)),
        edit(BLOCK, powers::TAKE_BACK, |c, v, i, f| {
            change(BLOCK, c, v, i, f)
        }),
        edit(MOVE, powers::ASSIGN_ROLE, |c, v, i, f| {
            change(MOVE, c, v, i, f)
        }),
        edit(RELEASE, powers::GIVE, |c, v, i, f| {
            change(RELEASE, c, v, i, f)
        }),
        edit(MATERIALIZE, powers::GIVE, |c, v, i, f| {
            change(MATERIALIZE, c, v, i, f)
        }),
        CoreVerb {
            decl: read(PREVIEW, "grant.change_set", "grant.preview", powers::READ),
            run: preview,
        },
        CoreVerb {
            decl: read(BADGES, "grant.holder", "grant.badges", powers::READ),
            run: badges,
        },
        // A give widens what someone may see: an agent's widening of a world is guarded (Check-in
        // names it only when the actor is an agent).
        CoreVerb {
            decl: write(GIVE, "grant.give", "grant.nothing", classes::WIDEN_OTHERS_GRANT, Undo::ByVerb { verb: TAKE_BACK }, &grants, &[Loss::SecretLeaving], powers::GIVE),
            run: give,
        },
        CoreVerb {
            decl: write(GIVE_ROLE, "grant.role_args", "grant.nothing", classes::WIDEN_OTHERS_GRANT, Undo::ByVerb { verb: TAKE_BACK }, &grants, &[Loss::SecretLeaving], powers::ASSIGN_ROLE),
            run: give_role,
        },
        // Making an Owner hands over ownership (a guarded act). A guard is bound to what a verb
        // DECLARES, so the Owner role has a verb of its own: were it one role among others of
        // `grant.give_role`, every give of any role would meet the floor.
        // TRIAL[verbs-b-28]: an effect a verb reaches only for some inputs (the Owner role; an export that carries secrets) cannot be declared per input; built as a verb of its own, and the other verbs refuse that input.
        CoreVerb {
            decl: write(
                MAKE_OWNER,
                "grant.holder",
                "grant.nothing",
                classes::OWNERSHIP_TRANSFER,
                Undo::ByVerb { verb: TAKE_BACK },
                &[effects::GRANTS, guarded::WORLD_WIDENING, guarded::OWNERSHIP_TRANSFER],
                &[Loss::SecretLeaving],
                MAKE_OWNER,
            ),
            run: make_owner,
        },
        // TRIAL[verbs-b-11]: "taking back is free for the one who gave or holds" and "a person's own data: that person" cannot be declared: a verb names ONE power and the Gate judges it before the body runs, so a giver without `grant.take_back` (or a person without `grant.give_own_data`) is refused before Grant's own rule (GR-6, own data) is reached. The holder's own give-up is judged by the Gate on the holder itself (`judge::judge_power_of_call`, M2-20).
        CoreVerb {
            decl: write(TAKE_BACK, "grant.take_back", "grant.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &[effects::GRANTS], &[Loss::OwnerLockedOut], powers::TAKE_BACK),
            run: take_back,
        },
        CoreVerb { decl: read(SHOW, "grant.nothing", "grant.shown", powers::READ), run: show },
        // A power in no role's row: the Owner alone holds it. The next use of the Grant moves the row again.
        CoreVerb { decl: write(RESUME, "grant.grant_id", "grant.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &[effects::GRANTS], &[], RESUME), run: resume },
        CoreVerb {
            decl: write(MAKE_PASS, "grant.pass_args", "grant.pass", classes::WIDEN_OTHERS_GRANT, Undo::ByVerb { verb: TAKE_BACK }, &[effects::GRANTS], &[], powers::GIVE),
            run: make_pass,
        },
        CoreVerb {
            decl: write(GIVE_OWN_DATA, "grant.own_data_give", "grant.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: TAKE_BACK }, &grants, &[Loss::SecretLeaving], GIVE_OWN_DATA),
            run: give_own_data,
        },
    ]
}

/// The role table in force, as the Gate hands it among the Settings (`grant.role_scope`). With
/// none handed, an empty table: every give of a role is refused, and the Owner still holds every
/// power (Grant's rule; a bad table never shuts the Owner out).
pub(crate) fn role_table(cx: &ActContext) -> Value {
    cx.settings.get(&core_grant::KEY_ROLE_TABLE).cloned().unwrap_or(Value::Map(BTreeMap::new()))
}

fn unsuppressed_owner(person: PersonId, kind: &Name, facts: &CoreFacts<'_>) -> bool {
    let f = facts.folded;
    core_grant::is_owner(person, &f.grant, &f.people)
        && !core_grant::judge::suppressed_at(
            &f.grant,
            Holder::person(person),
            kind,
            &Reach::Vault,
            &core_scope::ParentChain::default(),
            facts.times.authority,
            None,
        )
}

/// The optional loss acknowledgement travels in the signed payload. Older callers
/// submit only the action, without an exception to the last-Owner rule.
pub(super) fn reviewed<T: serde::de::DeserializeOwned>(
    verb: &Name,
    kind: &Name,
    input: &[u8],
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> Result<Option<core_checkin::act::LockoutReview>, Refusal> {
    use core_checkin::act::LockoutReview;
    let Ok((_, review)) = args::<(T, LockoutReview)>(verb, input) else {
        return Ok(None);
    };
    let person = person_of(cx)?;
    if review != LockoutReview::for_action(kind.clone())
        || !unsuppressed_owner(person, kind, facts)
        || facts.called_by.is_some()
    {
        return Err(Refusal::new(
            core_grant::words::LAST_OWNER,
            "only the Owner can acknowledge this loss",
        ));
    }
    Ok(Some(review))
}

/// One of Grant's acts: a draft in a rooted vault; rows on one machine with no root (also the
/// pack's own Grant, `pack.give_grant`).
pub(crate) fn grant_act(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, kind: Name, payload: Vec<u8>, reach: &Reach) -> Result<CoreAnswer, Refusal> {
    let f = facts.folded;
    if f.rooted {
        return Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![crate::types::ActDraft { kind, payload }] });
    }
    let person = person_of(cx)?;
    let mut grant = f.grant.clone();
    let limit = kind == act_kinds::LIMIT;
    if limit || kind == act_kinds::TAKE_BACK {
        use core_checkin::act::LockoutReview;
        let acknowledged = if limit {
            LockoutReview::signed_with::<ChangeSet>(&kind, &payload)
        } else {
            LockoutReview::signed_with::<TakeBack>(&kind, &payload)
        } && unsuppressed_owner(person, &kind, facts);
        let mut policy = grant.policy().clone();
        policy.last_owner_lockout = f.lockout_guard(&facts.tables.keys, limit) && !acknowledged;
        grant.resolve_policy(policy);
    }
    let act = super::act_id(cx);
    let (next, batch) = core_grant::rows::apply_on_one_machine_with_authority(
        view,
        &grant,
        Some(person),
        &kind,
        &payload,
        act,
        cx.at,
        facts.times.authority,
        &f.people,
        &role_table(cx),
        &super::chain_of(reach),
        &super::vault_place(),
    )?;
    // A give counts as the first use by an app or agent, including in an unrooted vault.
    let id = core_grant::GrantId::of(&[&act.to_stored()]);
    let batch = match next.grant(&id) {
        Some((g, _))
            if (kind == act_kinds::GIVE || kind == act_kinds::GIVE_V2)
                && core_grant::access::is_app_or_agent(&g.holder, &f.people) =>
        {
            batch.put(core_grant::access::last_use_row(
                id,
                cx.at,
                &super::vault_place(),
            ))
        }
        _ => batch,
    };
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

/// The Owner role is given only by `grant.make_owner`, the verb that declares the guarded effect.
pub(super) fn not_the_owner_role(role: Option<&Name>) -> Result<(), Refusal> {
    if role == Some(&core_decls::grant::roles::OWNER) {
        return Err(Refusal::new(super::words::OWNER_ROLE_OWN_VERB, "the Owner role is given by grant.make_owner, which asks as a hand-over of ownership"));
    }
    Ok(())
}

fn give(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    give_direct(cx, view, facts, args(&GIVE, input)?)
}

fn give_direct(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    give: Give,
) -> Result<CoreAnswer, Refusal> {
    not_the_owner_role(give.role.as_ref())?;
    let give = prepare_give(cx, view, facts, give)?;
    grant_act(
        cx,
        view,
        facts,
        act_kinds::GIVE,
        core_grant::fold::payload(&give),
        &give.reach,
    )
}

fn give_v2(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let mut g: GiveV2 = args(&GIVE_V2, input)?;
    if let core_grant::GrantTarget::Direct(holder) = g.target {
        g.kind = resolve_direct_kind(cx, view, facts, g.kind, &holder)?;
    }
    grant_act(
        cx,
        view,
        facts,
        act_kinds::GIVE_V2,
        core_grant::fold::payload(&g),
        &g.reach,
    )
}

fn change(
    verb: Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let set: ChangeSet = args(&verb, input)?;
    let expected = match &set.change {
        Change::Circle(_) => CIRCLE,
        Change::Bind(_) | Change::Confirm(_) => BIND,
        Change::Leave(_) => LEAVE,
        Change::Block(_) => BLOCK,
        Change::Move { .. } => MOVE,
        Change::ReleaseLimit(_) | Change::ReleaseRestrictions(_) => RELEASE,
        Change::Materialize(_) => MATERIALIZE,
    };
    if expected != verb {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "wrong verb for change",
        ));
    }
    set.check_owners_electorate()?;
    let review = if verb == BLOCK {
        reviewed::<ChangeSet>(&verb, &set.kind(), input, cx, facts)?
    } else {
        None
    };
    let payload = match review {
        Some(review) => output(&(&set, review)),
        None => core_grant::fold::payload(&set),
    };
    grant_act(cx, view, facts, set.kind(), payload, &set.reach())
}

fn preview(
    cx: &ActContext,
    _: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let set: ChangeSet = args(&PREVIEW, input)?;
    set.check_owners_electorate()?;
    let f = facts.folded;
    let chain = super::chain_of(&set.reach());
    let result = f.grant.preview(
        set,
        person_of(cx)?,
        facts.times.authority,
        &f.people,
        f.role_table(),
        &chain,
    )?;
    Ok(CoreAnswer {
        output: output(&result),
        ..CoreAnswer::default()
    })
}

fn badges(
    cx: &ActContext,
    _: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let subject: Holder = args(&BADGES, input)?;
    let badges: Vec<_> = facts
        .folded
        .grant
        .badges(cx.actor, subject, facts.times.authority)
        .into_iter()
        .map(|c| c.label.clone())
        .collect();
    Ok(CoreAnswer {
        output: output(&badges),
        ..CoreAnswer::default()
    })
}

fn give_role(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RoleArgs = args(&GIVE_ROLE, input)?;
    let give = Give::new(
        a.holder,
        Some(a.role),
        BTreeSet::new(),
        a.reach,
        GrantKind::Ordinary,
    );
    give_direct(cx, view, facts, give)
}

fn is_left_to_vault(kind: GrantKind) -> bool {
    matches!(kind, GrantKind::Ordinary) || is_unresolved_default(kind)
}

fn is_unresolved_default(kind: GrantKind) -> bool {
    matches!(
        kind,
        GrantKind::OrdinaryEnding { end: EndChoice::Default }
            | GrantKind::DelegateEnding { end: EndChoice::Default }
            | GrantKind::Proposal { end: EndChoice::Default }
    )
}

fn widened_kind(
    facts: &CoreFacts<'_>,
    old: core_grant::GrantId,
    g: &Give,
) -> Option<GrantKind> {
    let kept = facts
        .folded
        .grant
        .grant(&old)
        .map(|(grant, _)| grant.kind)
        .filter(|old_kind| is_left_to_vault(g.kind) && old_kind.is_proposal() == g.kind.is_proposal());
    kept.or_else(|| (!is_unresolved_default(g.kind)).then_some(g.kind))
}

fn cap_default_kind(kind: GrantKind, cap: Option<Moment>, left_to_the_vault: bool) -> GrantKind {
    let Some(cap) = cap.filter(|_| left_to_the_vault) else {
        return kind;
    };
    match kind {
        GrantKind::OrdinaryEnding { end: EndChoice::At(end) } if end > cap => {
            GrantKind::OrdinaryEnding { end: EndChoice::At(cap) }
        }
        GrantKind::DelegateEnding { end: EndChoice::At(end) } if end > cap => {
            GrantKind::DelegateEnding { end: EndChoice::At(cap) }
        }
        GrantKind::Proposal { end: EndChoice::At(end) } if end > cap => {
            GrantKind::Proposal { end: EndChoice::At(cap) }
        }
        // The vault sets no end (unset or cleared after the giver's Grant): use the giver's end.
        GrantKind::Ordinary | GrantKind::OrdinaryEnding { end: EndChoice::Default } => {
            GrantKind::OrdinaryEnding { end: EndChoice::At(cap) }
        }
        GrantKind::DelegateEnding { end: EndChoice::Default } => {
            GrantKind::DelegateEnding { end: EndChoice::At(cap) }
        }
        GrantKind::Proposal { end: EndChoice::Default | EndChoice::Never } => {
            GrantKind::Proposal { end: EndChoice::At(cap) }
        }
        other => other,
    }
}

fn resolve_direct_kind(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    kind: GrantKind,
    holder: &Holder,
) -> Result<GrantKind, Refusal> {
    let left_to_the_vault = is_left_to_vault(kind);
    let at = crate::core_body::part_a::setting::read_at(view, cx, facts)?;
    let in_force = |key| core_setting::value_in_force(view, &facts.tables.keys, key, &at).map(|v| v.value).unwrap_or(Value::Absent);
    let (person, delegate) = (in_force(&core_decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS), in_force(&core_decls::grant::keys::DELEGATE_ENDS_AFTER_MS));
    let kind = core_grant::access::end_at_give(kind, holder, &person, &delegate, cx.at);
    let giver = cx.actor.person_id().map(PersonId).filter(|p| !core_grant::is_owner(*p, &facts.folded.grant, &facts.folded.people));
    let cap = giver.and_then(|p| facts.folded.grant.standing_of(&Holder::person(p)).iter().filter_map(|g| g.kind.ends()).filter(|end| *end > cx.at).min());
    Ok(cap_default_kind(kind, cap, left_to_the_vault))
}

/// Resolve defaults before signing so every replica folds the same end. A widening
/// inherits the original end unless the giver chose one. A new default cannot
/// outlast the standing Grant of a non-Owner giver.
pub(super) fn prepare_give(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    mut give: Give,
) -> Result<Give, Refusal> {
    give.kind = match give.widens.and_then(|old| widened_kind(facts, old, &give)) {
        Some(kind) => kind,
        None => resolve_direct_kind(cx, view, facts, give.kind, &give.holder)?,
    };
    Ok(give)
}

/// Ownership has its own hand-over verb and never takes the vault's access deadline.
fn make_owner(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let g = Give::new(
        args(&MAKE_OWNER, input)?,
        Some(core_decls::grant::roles::OWNER),
        BTreeSet::new(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    grant_act(cx, view, facts, act_kinds::GIVE, core_grant::fold::payload(&g), &Reach::Vault)
}

fn take_back(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let t: TakeBack = args(&TAKE_BACK, input)?;
    let reach = facts.folded.grant.grant(&t.grant).map(|(g, _)| g.reach).unwrap_or(Reach::Vault);
    let kind = act_kinds::TAKE_BACK;
    let payload = match reviewed::<TakeBack>(&TAKE_BACK, &kind, input, cx, facts)? {
        Some(review) => output(&(t, review)),
        None => core_grant::fold::payload(&t),
    };
    grant_act(cx, view, facts, kind, payload, &reach)
}

/// A Grant given at a place beyond the caller's reach is not shown: the list is the one a vault without it gives
/// (`WithinReach`, by the reach the Grant was given at). The ends are read from that list alone.
fn show(cx: &ActContext, view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let reach = crate::core_body::within_reach(cx, view, facts, powers::READ);
    let mut covered = HashMap::new();
    let within = facts.folded.grant.all().filter(|(g, _)| match &g.reach {
        Reach::At(place) if place.is_inside(&cx.place) => true,
        other => *covered.entry(*other).or_insert_with(|| reach.covers_reach(other)),
    });
    let grants: Vec<_> = within.map(|(g, s)| (g.clone(), s)).collect();
    let ended = grants.iter().filter(|(_, s)| *s == GrantState::Ended);
    let mut legacy = HashMap::new();
    let ends = ended.filter_map(|(g, _)| end_seen(view, facts, g.id, &mut legacy)).collect();
    let openings = grant_openings::shown(view, facts, &grants);
    let shown = Shown { grants, ends, openings };
    Ok(CoreAnswer { output: output(&shown), batch: Batch::new(), acts: Vec::new() })
}

/// How one shown Grant ended. Only old folds without the signed facts need the log.
/// An end can reach many Grants; remember a missing act as well as a present one.
fn end_seen(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    grant: core_grant::GrantId,
    legacy: &mut HashMap<core_vault::ActId, Option<(Moment, Option<PersonId>)>>,
) -> Option<GrantEndSeen> {
    let ended = facts.folded.grant.end_of(&grant)?;
    let details = |meta: core_grant::EndActMeta| {
        (meta.at, signer_person(&facts.folded.people, &meta))
    };
    let act = ended.meta.map(details).or_else(|| {
        let by = ended.by?;
        *legacy.entry(by).or_insert_with(|| {
            core_vault::log::act(view, &by).map(|act| details((&act.body).into()))
        })
    });
    let (ended_at, signer) = act.unzip();
    // A lapse is the core's own upkeep, never a take-back by the signing machine.
    let ended_by = signer.flatten().filter(|_| ended.cause != core_grant::EndCause::RanOut);
    Some(GrantEndSeen { grant, cause: ended.cause, ended_at, ended_by })
}

/// The person an act's signer speaks for, as People holds the key, when the act names no other
/// actor (People's first rule of `whom_signer_proves`). A key that speaks for nobody: `None`.
fn signer_person(people: &core_people::PeoplePart, act: &core_grant::EndActMeta) -> Option<PersonId> {
    let person = people.person_of_key(&act.signer)?;
    act.actor.is_none_or(|actor| actor == person.0).then_some(person)
}

/// `grant.resume`: resumes another holder's paused Grant of an app or agent (S19): the Grant's last use is now,
/// so it is counted unused from here. It ends, widens, revives, and gives nothing; anyone without an active
/// Owner opening (`grant.owner_open.resume`) is refused, and no caller may resume its own Grant.
fn resume(cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let grant: core_grant::GrantId = args(&RESUME, input)?;
    let _ = person_of(cx)?;
    if !facts.grant_basis().is_granted() {
        return Err(Refusal::new(
            core_people::words::NOT_AN_OWNER_KEY,
            "a paused Grant is resumed by an Owner",
        ));
    }
    let (target, _) = facts.folded.grant.grant(&grant).ok_or_else(|| Refusal::new(core_grant::words::UNKNOWN_GRANT, "no such Grant in this vault"))?;
    reject_self_resume(cx, facts, target.holder)?;
    let batch = Batch::new().put(core_grant::access::last_use_row(grant, cx.at, &super::vault_place()));
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn reject_self_resume(cx: &ActContext, facts: &CoreFacts<'_>, holder: Holder) -> Result<(), Refusal> {
    let caller_holders = [Some(cx.actor), Some(cx.for_whom), facts.called_by.map(core_decls::grant::pack_holder)];
    if caller_holders.contains(&Some(holder)) {
        return Err(Refusal::new(core_grant::words::OWN_WIDENING, "a caller cannot resume its own Grant"));
    }
    Ok(())
}

fn make_pass(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: PassArgs = args(&MAKE_PASS, input)?;
    if facts.folded.rooted {
        let m = PassMake { holder: a.holder, power: a.power, reach: a.reach, effect: a.effect, machine: facts.machine, ends: a.ends, fork: a.fork };
        return Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![draft(act_kinds::PASS_MAKE, &m)] });
    }
    // On one machine a pass is a row and moves by the pass's own row moves (grant.pass_moves_by_rows).
    let id = PassId::of(&[&cx.act.to_stored()]);
    let pass = core_grant::Pass::make(id, a.holder, a.power, a.reach, a.effect, facts.machine, a.ends, a.fork)?;
    let batch = core_grant::pass::make_pass(view, &pass, &super::vault_place())?;
    Ok(CoreAnswer { output: output(&id), batch, acts: Vec::new() })
}

fn give_own_data(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let g: OwnDataGive = args(&GIVE_OWN_DATA, input)?;
    let reach = g.reach;
    grant_act(cx, view, facts, act_kinds::OWN_DATA_GIVE, core_grant::fold::payload(&g), &reach)
}

#[cfg(test)]
mod core_body {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn grant_show_matches_the_log_with_one_judgement_per_outer_reach() {
        use core_grant::EndCause;
        use core_rows::store::{Row, RowKey};
        use proofs_host::grant_history::grant_history;
        use std::cell::Cell;

        struct Counting<'a> {
            view: &'a dyn View,
            acts: Cell<usize>,
            projects: Cell<usize>,
        }

        impl Counting<'_> {
            fn count(&self, table: &Name) {
                if *table == core_vault::log::TABLE_ACT {
                    self.acts.set(self.acts.get() + 1);
                }
                if *table == core_project::TABLE_IN_FORCE {
                    self.projects.set(self.projects.get() + 1);
                }
            }
        }

        impl View for Counting<'_> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                self.count(&key.table);
                self.view.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                self.count(table);
                self.view.scan(table, prefix)
            }
            fn seq(&self) -> u64 {
                self.view.seq()
            }
        }

        let history = grant_history();
        let mut bed = Bed::new();
        let mut cx = bed.cx(history.owner, "show");
        cx.place = history.here;
        bed.folded.rooted = true;
        bed.folded.people = history.people.into();
        bed.folded.grant = history.folded.into();
        let view = Counting {
            view: &history.log,
            acts: Cell::new(0),
            projects: Cell::new(0),
        };
        let run = verb(SHOW.as_str()).run;
        let input = frame(&());
        let fast = run(&cx, &view, &input, &bed.facts()).unwrap().output;
        assert_eq!(view.acts.get(), 0);
        assert_eq!(view.projects.get(), 2, "vault and the other project only");
        bed.folded.grant = history.legacy.into();
        let from_log = run(&cx, &view, &input, &bed.facts()).unwrap().output;
        assert_eq!(view.acts.get(), 4, "one read per distinct visible end");
        assert!(fast == from_log, "the complete Shown bytes must agree");
        let shown: Shown = postcard::from_bytes(&fast).unwrap();
        assert_eq!(shown.grants.len(), 2_000);
        assert_eq!(shown.ends.len(), 1_500);
        assert!(shown.openings.is_empty());
        for cause in [EndCause::TakenBack, EndCause::GivenUp, EndCause::RanOut] {
            let end = shown.ends.iter().find(|e| e.cause == cause).unwrap();
            assert!(end.ended_at.is_some());
            assert_eq!(end.ended_by.is_none(), cause == EndCause::RanOut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn p08_policy_seed_authorized_override_and_unauthorized_attempt_evidence() {
        use core_decls::grant::keys::*;
        use core_grant::access::{Visibility, fallback_value};
        use core_grant::circles::starter;
        use core_grant::{Fallback, GrantTarget, Limit, LimitKind, Regime};
        use core_setting::{KeyTable, SettingPart};
        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, core_people::PersonKind::Human);
        let root = bed.grant_basis(ann).grant().unwrap();
        let labels: BTreeSet<_> = bed
            .folded
            .grant
            .circles()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "inner",
                "family",
                "work",
                "collaborators",
                "guests",
                "sandboxed",
                "stranger"
            ]
            .into()
        );
        let slot = starter("guests");
        let edit = GiveV2 {
            target: GrantTarget::Conditional(slot),
            powers: [powers::WORK].into(),
            reach: Reach::Vault,
            regime: Regime::Bound {
                sponsor_basis: root,
            },
            authored_under: root,
            parents: BTreeSet::new(),
            change_set_id: id("edit"),
            kind: GrantKind::Ordinary,
        };
        let has_work = |bed: &Bed| {
            bed.folded
                .grant
                .template(slot)
                .any(|c| c.give.powers.contains(&powers::WORK))
        };
        assert!(!has_work(&bed));
        let unauthorized = bed.run(&verb("grant.give_v2"), bob, "not ann", &edit);
        assert_eq!(word(unauthorized), core_grant::words::GIVER_LACKS_POWER);
        assert!(!has_work(&bed));
        let change = bed.run(&verb("grant.give_v2"), ann, "edit", &edit).unwrap();
        bed.apply_grants(change.batch);
        assert!(has_work(&bed));
        let decls = core_grant::access::setting_keys();
        bed.tables.keys =
            KeyTable::build(decls.into_iter().map(|d| (Name::new("grant"), d))).unwrap();
        bed.apply(core_setting::first_commit(&bed.tables.keys));
        let none = Fallback::default();
        let stranger = Some(starter("stranger"));
        let fallback = Fallback {
            unverified: stranger,
            unclassified: stranger,
        };
        let set = registered(&setting::SET);
        let get = registered(&setting::READ);
        let read = |bed: &Bed, key: &Name| {
            let answer = bed.run(&get, ann, "read", key).unwrap();
            decode::<setting::ValueInForce>(&answer).value
        };
        let lock = ChangeSet {
            change_set_id: id("lock"),
            authored_under: Some(root),
            change: Change::Block(Limit {
                subject: Holder::person(ann),
                reach: Reach::Vault,
                kind: LimitKind::Deny,
                expires: None,
            }),
        };
        let block = verb("grant.block");
        assert_eq!(
            word(bed.run(&block, ann, "locked", &lock)),
            core_grant::words::LAST_OWNER
        );
        for (key, seed, after) in [
            (MAX_HOPS, Value::Int(8), Value::Int(12)),
            (LAST_OWNER_LOCKOUT, Value::Bool(true), Value::Bool(false)),
            (
                CIRCLE_FALLBACK,
                fallback_value(fallback),
                fallback_value(none),
            ),
            (
                CIRCLE_VISIBILITY,
                Value::Text("private".into()),
                Value::Text("self_badge".into()),
            ),
        ] {
            let write = setting::SlotValue {
                key: key.clone(),
                place: SettingPlace::Vault,
                value: after.clone(),
            };
            assert_eq!(read(&bed, &key), seed);
            let unauthorized = bed.run(&set, bob, "refused", &write);
            assert_eq!(word(unauthorized), core_setting::words::RISKY_NEEDS_OWNER);
            assert_eq!(read(&bed, &key), seed);
            let approved = bed.run(&set, ann, key.as_str(), &write).unwrap();
            bed.apply(approved.batch);
            assert_eq!(read(&bed, &key), after);
        }
        let view = bed.store.snapshot();
        bed.folded.setting = SettingPart::from_rows(&view).into();
        bed.folded.refresh_role_table(&view, &bed.tables.keys);
        let policy = bed.folded.grant.policy();
        assert_eq!(policy.max_hops, 12);
        assert_eq!(policy.fallback, none);
        assert_eq!(policy.default_visibility, Visibility::SelfBadge);
        assert!(!policy.last_owner_lockout);
        let lockout = bed.run(&block, ann, "overridden", &lock).unwrap();
        bed.apply_grants(lockout.batch);
        assert!(bed.folded.grant.limits(Holder::person(ann)).any(|l| l.owner_basis));
    }

    fn member_give(holder: Holder) -> RoleArgs {
        RoleArgs { holder, role: core_decls::grant::roles::MEMBER, reach: Reach::Vault }
    }

    #[test]
    fn in_a_rooted_vault_a_give_is_one_draft_of_grants_kind() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.rooted = true;
        let bob = Holder::person(person("bob"));
        let a = bed.run(&verb("grant.give_role"), person("ann"), "give", &member_give(bob)).expect("the draft");
        assert!(a.batch.is_empty());
        assert_eq!(a.acts.len(), 1);
        assert_eq!(a.acts[0].kind, act_kinds::GIVE);
        let give: Give = postcard::from_bytes(&a.acts[0].payload).expect("Grant's payload");
        assert_eq!((give.holder, give.role), (bob, Some(core_decls::grant::roles::MEMBER)));
    }

    #[test]
    fn the_owner_role_is_given_only_by_the_verb_that_declares_the_hand_over() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), core_people::PersonKind::Human);
        // Card T23: the Owner's role is given to a person who holds a key of their own. Bob's is bound first.
        let mut device = core_secret::Keystore::in_memory();
        let bobs_key = device.generate();
        bed.folded.people.bind_key(person("bob"), device.public(&bobs_key).expect("the device keeps the key it made"));
        let bob = Holder::person(person("bob"));
        let r = bed.run(&verb("grant.give_role"), person("ann"), "give", &RoleArgs { holder: bob, role: core_decls::grant::roles::OWNER, reach: Reach::Vault });
        assert_eq!(word(r), super::super::words::OWNER_ROLE_OWN_VERB);
        let a = bed.run(&verb("grant.make_owner"), person("ann"), "owner", &bob).expect("ann makes bob an Owner");
        bed.apply_grants(a.batch);
        assert!(core_grant::is_owner(person("bob"), &bed.folded.grant, &bed.folded.people));
        assert!(!core_grant::would_leave_no_owner(person("ann"), &bed.folded.grant, &bed.folded.people));
    }

    #[test]
    fn a_take_back_of_the_last_owners_grant_is_refused_by_grants_rule() {
        let bed = Bed::with_owner("ann");
        let ann = Holder::person(person("ann"));
        let standing = bed.folded.grant.standing_of(&ann);
        let grant = standing.last().map(|g| g.id).expect("ann's Owner Grant");
        let r = bed.run(&verb("grant.take_back"), person("ann"), "tb", &TakeBack { grant });
        assert_eq!(word(r), core_grant::words::LAST_OWNER);
    }

    #[test]
    fn a_pass_on_one_machine_is_a_row() {
        let mut bed = Bed::with_owner("ann");
        let a = bed
            .run(
                &verb("grant.make_pass"),
                person("ann"),
                "pass",
                &PassArgs { holder: Holder::person(person("bob")), power: core_decls::grant::powers::WORK, reach: Reach::Vault, effect: id("one effect"), ends: None, fork: None },
            )
            .expect("the pass");
        let pass: PassId = postcard::from_bytes(&a.output).unwrap();
        bed.apply(a.batch);
        let rows = bed.store.snapshot().scan(&core_grant::rows::TABLE_PASS, &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, pass.0.to_stored());
    }

    #[test]
    fn show_lists_who_holds_what() {
        let bed = Bed::with_owner("ann");
        let a = bed.run(&verb("grant.show"), person("ann"), "show", &()).unwrap();
        let shown: Shown = postcard::from_bytes(&a.output).unwrap();
        assert!(shown.grants.iter().any(|(g, s)| g.holder == Holder::person(person("ann")) && *s == GrantState::Standing));
    }

    #[test]
    fn a_grant_out_of_reach_is_shown_exactly_as_one_that_is_not_there() {
        use core_rows::scope::Place;
        let mut bed = Bed::with_owner("ann");
        for name in ["bob", "cat"] {
            bed.folded.people.admit(person(name), core_people::PersonKind::Human);
        }
        let (hidden, elsewhere) = (Place::whole_world(id("a hidden world")), Place::whole_world(id("another world")));
        let show = |bed: &Bed, who: &str, at: Place| {
            let mut cx = bed.cx(person(who), "show");
            cx.place = at;
            (verb("grant.show").run)(&cx, &bed.store.snapshot(), &frame(&()), &bed.facts()).map(|a| a.output)
        };
        let (never_given, owner_before) = (show(&bed, "cat", elsewhere), show(&bed, "ann", elsewhere));
        let give = RoleArgs { holder: Holder::person(person("bob")), role: core_decls::grant::roles::MEMBER, reach: Reach::At(hidden) };
        let a = bed.run(&verb("grant.give_role"), person("ann"), "give", &give).expect("the give");
        bed.apply_grants(a.batch);
        assert_eq!(show(&bed, "cat", elsewhere), never_given, "out of reach equals never given");
        assert_ne!(show(&bed, "cat", hidden), never_given, "at the Grant's own place it is shown");
        assert_ne!(show(&bed, "ann", elsewhere), owner_before, "the Owner's Grant reaches it from anywhere");
    }

    use crate::core_body::part_a::{setting, testing::{Bench, output as decode, registered}};
    use crate::core_body::signed_tests::{Rooted, draft, single};
    use core_gate_read::fold::FoldOutcome;
    use core_grant::{GrantTarget, LimitKind, Regime};
    use core_setting::SettingPlace;
    use core_vault::log;

    fn rooted() -> Rooted {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
        let mut decl = declaration();
        decl.keys = core_grant::access::setting_keys();
        decl.keys.push(
            KeyDecl::new(
                core_grant::KEY_ROLE_TABLE,
                core_grant::default_role_table(),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        decl.keys
            .extend(["machine.set_name", "machine.set_residence"].map(legacy_switch));
        Rooted::new(Bench::of(&decl))
    }

    fn assert_grant(rv: &Rooted, id: GrantId, expected: GrantState) {
        assert_eq!(rv.b.folded.grant.grant(&id).unwrap().1, expected);
    }

    fn take_back(grant: GrantId) -> crate::types::ActDraft {
        draft(act_kinds::TAKE_BACK, &TakeBack { grant })
    }

    #[test]
    fn a_limited_owner_can_still_give_up_their_own_grant() {
        let mut rv = rooted();
        let owner = person("owner-b");
        let key = rv.second_owner(owner);
        let own = rv.grant(owner);
        rv.block(owner, Reach::Vault, LimitKind::Deny);
        rv.count(key, take_back(own));
        assert_grant(&rv, own, GrantState::Ended);
        assert_grant(&rv, rv.grant(rv.owner), GrantState::Standing);
    }

    #[test]
    fn p08_owner_basis_limit_blocks_owner_take_back_role_change_and_risky_setting() {
        use core_decls::grant::{keys::*, roles};
        use core_grant::access::fallback_value;
        use core_grant::act_power::{RolePowerChange, act_power_name};
        use core_grant::words::{
            GIVER_LACKS_POWER, LAST_OWNER, NOT_YOURS_TO_TAKE_BACK, OWNER_ONLY,
        };
        use core_setting::{SettingActPayload, SlotId, SlotWrite};

        let mut rv = rooted();
        let owner = person("owner-b");
        let key = rv.second_owner(owner);
        let carol = person("carol");
        rv.admit_with_key(carol);
        let grant = Give::new(
            Holder::person(carol),
            None,
            [powers::READ].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let issued = rv.count(key, draft(act_kinds::GIVE, &grant));
        let carol_grant = GrantId::of(&[&issued.to_stored()]);

        let existing = act_power_name("machine.set_name").unwrap();
        let new = act_power_name("machine.set_residence").unwrap();
        let give =
            |power| RolePowerChange::give(roles::MEMBER, power, Reach::Vault, vec![]).unwrap();
        let remove =
            RolePowerChange::take(roles::MEMBER, existing.clone(), Reach::Vault, vec![]).unwrap();
        let changes = [give(new), remove];
        rv.count(rv.key, draft(act_kinds::ROLE_POWER_CHANGE, &give(existing)));
        let first = rv.grant(rv.owner);
        let limit = rv.block(owner, Reach::Vault, LimitKind::Deny);
        let f = &rv.b.folded;
        assert!(core_grant::is_owner(owner, &f.grant, &f.people));
        let owners = core_grant::owners(&f.grant, &f.people);
        assert!(owners.contains(&rv.owner) && owners.contains(&owner));
        assert_eq!(
            core_grant::judge::available_owners(&f.grant, &f.people, rv.b.now()),
            vec![rv.owner]
        );

        let refused = |rv: &mut Rooted, signer, draft, word| {
            let act = rv.sign(signer, draft);
            assert_eq!(rv.take(&act), FoldOutcome::Refused);
            assert_eq!(
                log::verdict(&rv.b.view(), &act.id()),
                Some(log::Verdict::CountsForNothing(word))
            );
        };
        for (signer, target, why) in [
            (rv.key, first, LAST_OWNER),
            (key, first, OWNER_ONLY),
            (key, carol_grant, NOT_YOURS_TO_TAKE_BACK),
        ] {
            refused(&mut rv, signer, take_back(target), why);
            assert_grant(&rv, target, GrantState::Standing);
        }
        for change in &changes {
            refused(
                &mut rv,
                key,
                draft(act_kinds::ROLE_POWER_CHANGE, change),
                GIVER_LACKS_POWER,
            );
        }

        let set = |rv: &mut Rooted, slot_key, value| {
            let arg = core_decls::setting::SlotValue {
                key: slot_key,
                place: SettingPlace::Vault,
                value,
            };
            rv.b.call_raw_as(
                &setting::SET,
                Holder::person(owner),
                place(),
                postcard::to_allocvec(&arg).unwrap(),
                core_decls::grant::GrantBasis::None,
            )
        };
        for (setting, value) in [
            (LAST_OWNER_LOCKOUT, Value::Bool(false)),
            (MAX_HOPS, Value::Int(4)),
            (
                CIRCLE_FALLBACK,
                fallback_value(core_grant::Fallback::default()),
            ),
        ] {
            let before = rv.b.vault_value(&setting);
            assert!(set(&mut rv, setting.clone(), value.clone()).is_err());
            let slot = SlotId {
                key: setting.clone(),
                place: SettingPlace::Vault,
            };
            let write = SlotWrite::set(
                setting.clone(),
                slot.place,
                &value,
                rv.b.folded.setting.heads(&slot),
            );
            let payload = SettingActPayload {
                writes: vec![write],
            }
            .encode();
            let act = rv.sign(
                key,
                crate::types::ActDraft {
                    kind: core_setting::ACT_SET,
                    payload,
                },
            );
            rv.take(&act);
            let rev =
                rv.b.folded
                    .setting
                    .slot_revision(&slot, &rv.b.tables.keys)
                    .unwrap();
            assert_eq!(rev.standing, core_decls::setting::SlotStanding::Pending);
            assert_eq!(rev.value, None);
            assert_eq!(rv.b.vault_value(&setting), before);
        }
        let normal = core_setting::MarkMove {
            key: MAX_HOPS,
            to: core_decls::setting::SetBy::Normal,
        };
        let act = rv.sign(
            key,
            crate::types::ActDraft {
                kind: core_setting::ACT_MOVE_MARK,
                payload: normal.encode(),
            },
        );
        assert_eq!(rv.take(&act), FoldOutcome::Refused);

        rv.release(limit);
        let write = single(set(&mut rv, MAX_HOPS, Value::Int(4)).unwrap());
        rv.count(key, write);
        assert_eq!(rv.b.vault_value(&MAX_HOPS), Value::Int(4));
        for change in &changes {
            rv.count(key, draft(act_kinds::ROLE_POWER_CHANGE, change));
        }
        rv.count(key, take_back(carol_grant));
        assert_grant(&rv, carol_grant, GrantState::Ended);
    }

    fn direct(target: PersonId, authored_under: GrantId, kind: GrantKind) -> GiveV2 {
        GiveV2 {
            target: GrantTarget::Direct(Holder::person(target)),
            powers: [powers::READ].into(),
            reach: Reach::Vault,
            regime: Regime::Independent,
            authored_under,
            parents: BTreeSet::new(),
            change_set_id: id(&format!("give-{}", target.0.to_hex())),
            kind,
        }
    }

    #[test]
    fn direct_grants_resolve_default_expiry_and_never_outlive_the_giver() {
        use core_decls::grant::keys::{DELEGATE_ENDS_AFTER_MS, PERSON_ACCESS_ENDS_AFTER_MS};
        let mut bed = Bed::with_owner("ann");
        let mut decl = declaration();
        decl.keys = core_grant::access::setting_keys();
        bed.tables = crate::core_body::part_a::testing::put_together(&decl, &[]).unwrap();
        bed.apply(core_setting::first_commit(&bed.tables.keys));
        let (ann, bob, cat, dan) = (person("ann"), person("bob"), person("cat"), person("dan"));
        for p in [bob, cat, dan] {
            bed.folded.people.admit(p, core_people::PersonKind::Human);
        }
        let set = |bed: &mut Bed, key: &Name, delay| {
            bed.apply(bed.owner_setting(key, Value::Int(delay)));
        };
        let issue = |bed: &mut Bed, by, to: PersonId, give: GiveV2| {
            let ans = bed
                .run(&verb("grant.give_v2"), by, &to.0.to_hex(), &give)
                .unwrap();
            bed.apply_grants(ans.batch);
            let grants = bed.folded.grant.standing_of(&Holder::person(to));
            assert_eq!(grants.len(), 1);
            (grants[0].id, grants[0].kind)
        };
        set(&mut bed, &PERSON_ACCESS_ENDS_AFTER_MS, 500);
        set(&mut bed, &DELEGATE_ENDS_AFTER_MS, 200);
        let root = bed.grant_basis(ann).grant().unwrap();
        let mut give = direct(bob, root, GrantKind::Ordinary);
        give.powers.insert(powers::GIVE);
        let cap = GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(bed.at + 500)),
        };
        let (grant, kind) = issue(&mut bed, ann, bob, give);
        assert_eq!(kind, cap);

        let delegate = direct(
            dan,
            root,
            GrantKind::DelegateEnding {
                end: EndChoice::Default,
            },
        );
        let end = EndChoice::At(Moment(bed.at + 200));
        assert_eq!(
            issue(&mut bed, ann, dan, delegate).1,
            GrantKind::DelegateEnding { end }
        );
        set(&mut bed, &PERSON_ACCESS_ENDS_AFTER_MS, 2000);
        let child = direct(cat, grant, GrantKind::Ordinary);
        assert_eq!(issue(&mut bed, bob, cat, child).1, cap);
    }

    #[test]
    fn a_concurrent_take_back_settles_both_delivery_orders_of_a_signed_give_v2() {
        let bob = person("bob");
        let cat = person("cat");
        for give_first in [true, false] {
            let mut rv = rooted();
            let signer = rv.admit_with_key(bob);
            rv.admit_with_key(cat);
            let kind = GrantKind::OrdinaryEnding {
                end: EndChoice::At(Moment(rv.b.n + 500)),
            };
            let mut give = direct(bob, rv.grant(rv.owner), kind);
            give.powers.insert(powers::GIVE);
            let issued = rv.count(rv.key, draft(act_kinds::GIVE_V2, &give));
            let parent = GrantId::of(&[&issued.to_stored()]);
            assert_eq!(rv.b.folded.grant.grant(&parent).unwrap().0.kind, kind);
            rv.b.n += 9;
            let child = rv.sign(
                signer,
                draft(act_kinds::GIVE_V2, &direct(cat, parent, kind)),
            );
            let end = rv.sign(rv.key, take_back(parent));
            assert_eq!(child.body.parents, end.body.parents);
            if give_first {
                assert_eq!(rv.take(&child), FoldOutcome::Counted);
                assert_eq!(rv.take(&end), FoldOutcome::Counted);
            } else {
                assert_eq!(rv.take(&end), FoldOutcome::Counted);
                assert_eq!(rv.take(&child), FoldOutcome::Refused);
            }
            let snapshot = rv.b.view();
            assert_eq!(
                log::verdict(&snapshot, &end.id()),
                Some(log::Verdict::Proved)
            );
            assert_eq!(
                log::verdict(&snapshot, &child.id()),
                Some(log::Verdict::CountsForNothing(
                    core_grant::words::CONCURRENT_TAKE_BACK
                ))
            );
            let grant = GrantId::of(&[&child.id().0.to_stored()]);
            let f = &rv.b.folded;
            assert_eq!(
                f.grant.end_of(&grant).unwrap().cause,
                core_grant::EndCause::ReachedByEnd
            );
            assert!(
                !core_grant::judge_with(
                    &Holder::person(cat),
                    &powers::READ,
                    &Reach::Vault,
                    &f.grant,
                    f.role_table(),
                    &f.people,
                    &core_scope::ParentChain::default(),
                    Moment(child.body.at.0 + 1),
                )
                .is_yes()
            );
        }
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("grant.nothing"));
    w.form::<Give>(Name::new("grant.give"));
    w.form::<GiveV2>(GIVE_V2);
    w.form::<ChangeSet>(Name::new("grant.change_set"));
    w.form::<Preview>(PREVIEW);
    w.form::<Vec<String>>(BADGES);
    w.form::<RoleArgs>(Name::new("grant.role_args"));
    w.form::<Holder>(Name::new("grant.holder"));
    w.form::<TakeBack>(Name::new("grant.take_back"));
    w.form::<Shown>(Name::new("grant.shown"));
    w.form::<core_grant::GrantId>(Name::new("grant.grant_id"));
    w.form::<PassArgs>(Name::new("grant.pass_args"));
    // The pass's id, on one machine; in a rooted vault the pass is a signed act and the output is empty.
    w.form::<PassId>(Name::new("grant.pass"));
    w.form::<OwnDataGive>(Name::new("grant.own_data_give"));
}
