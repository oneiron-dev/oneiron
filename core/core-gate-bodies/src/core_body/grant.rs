//! Grant's verbs (DESIGN.md 3.6; step 3, 1.8; "What a bare node can do" item 2): give a role, or a
//! Grant written by hand; take a Grant back; show who holds what; make a one-time pass; the say
//! over a person's own data.
//!
//! In a rooted vault each change is a signed act of Grant's kind (`ActDraft`), folded by the Gate;
//! on one machine with no root it is rows, by the same rule (`core_grant::rows::apply_on_one_machine`).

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

/// Optional extension of the existing argument form. Acknowledgement is part of the
/// signed payload; old callers still submit only the ordinary action.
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
    let f = facts.folded;
    let person = person_of(cx)?;
    if review != LockoutReview::for_action(kind.clone())
        || !core_grant::is_owner(person, &f.grant, &f.people)
        || core_grant::judge::suppressed_at(
            &f.grant,
            Holder::person(person),
            kind,
            &Reach::Vault,
            &core_scope::ParentChain::default(),
            facts.times.authority,
            None,
        )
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
    let mut grant = f.grant.clone();
    let limit = kind == act_kinds::LIMIT;
    if limit || kind == act_kinds::TAKE_BACK {
        use core_checkin::act::LockoutReview;
        let person = person_of(cx)?;
        let acknowledged = if limit {
            LockoutReview::signed_with::<ChangeSet>(&kind, &payload)
        } else {
            LockoutReview::signed_with::<TakeBack>(&kind, &payload)
        } && core_grant::is_owner(person, &grant, &f.people)
            && !core_grant::judge::suppressed_at(
                &grant,
                Holder::person(person),
                &kind,
                &Reach::Vault,
                &core_scope::ParentChain::default(),
                facts.times.authority,
                None,
            );
        let mut policy = grant.policy().clone();
        policy.last_owner_lockout = f.lockout_guard(&facts.tables.keys, limit) && !acknowledged;
        grant.resolve_policy(policy);
    }
    let (next, batch) = core_grant::rows::apply_on_one_machine_with_authority(
        view,
        &grant,
        Some(person_of(cx)?),
        &kind,
        &payload,
        super::act_id(cx),
        cx.at,
        facts.times.authority,
        &f.people,
        &role_table(cx),
        &super::chain_of(reach),
        &super::vault_place(),
    )?;
    // S19: the give is the first use of the Grant of an app or agent it makes, as the Gate writes it at a signed give.
    let id = core_grant::GrantId::of(&[&super::act_id(cx).to_stored()]);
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
pub(super) fn not_the_owner_role(role: &Option<Name>) -> Result<(), Refusal> {
    if role.as_ref() == Some(&core_decls::grant::roles::OWNER) {
        return Err(Refusal::new(super::words::OWNER_ROLE_OWN_VERB, "the Owner role is given by grant.make_owner, which asks as a hand-over of ownership"));
    }
    Ok(())
}

fn give(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let g: Give = args(&GIVE, input)?;
    not_the_owner_role(&g.role)?;
    let g = Give { kind: kind_at_give(cx, view, facts, &g)?, ..g };
    let reach = g.reach;
    grant_act(
        cx,
        view,
        facts,
        act_kinds::GIVE,
        core_grant::fold::payload(&g),
        &reach,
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
    not_the_owner_role(&Some(a.role.clone()))?;
    let g = Give {
        holder: a.holder,
        role: Some(a.role),
        powers: BTreeSet::new(),
        reach: a.reach,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let g = Give { kind: kind_at_give(cx, view, facts, &g)?, ..g };
    grant_act(cx, view, facts, act_kinds::GIVE, core_grant::fold::payload(&g), &a.reach)
}

/// S19, the end chosen at the give (Grant's `access::end_at_give`): a NEW Grant's end left to the vault is written
/// here from the values in force of `grant.person_access_ends_after_ms` and `grant.delegate_ends_after_ms`, into the
/// act's payload, so every machine folds the same end. A WIDENING keeps the end of the Grant it widens unless its giver
/// wrote one: a Grant given before the key was set keeps no end. A giver who is no Owner gives no end left to the
/// vault later than the earliest end of the Grants they stand under, nor one with no end where the vault sets none: it
/// is capped there, as Grant's fold bounds a give, and never refused for it (`grant.give` and `grant.give_role`). Not for `grant.make_owner`: an Owner holds the vault with no end.
fn is_left_to_vault(kind: GrantKind) -> bool {
    matches!(
        kind,
        GrantKind::Ordinary
            | GrantKind::OrdinaryEnding { end: EndChoice::Default }
            | GrantKind::DelegateEnding { end: EndChoice::Default }
            | GrantKind::Proposal { end: EndChoice::Default }
    )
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
    left_to_the_vault: bool,
) -> Option<GrantKind> {
    let kept = facts
        .folded
        .grant
        .grant(&old)
        .map(|(grant, _)| grant.kind)
        .filter(|old_kind| left_to_the_vault && old_kind.is_proposal() == g.kind.is_proposal());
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

pub(super) fn kind_at_give(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, g: &Give) -> Result<GrantKind, Refusal> {
    let left_to_the_vault = is_left_to_vault(g.kind);
    if let Some(kind) = g.widens.and_then(|old| widened_kind(facts, old, g, left_to_the_vault)) {
        return Ok(kind);
    }
    resolve_direct_kind(cx, view, facts, g.kind, &g.holder)
}

/// An Owner of the vault: the Owner role at the whole vault. Only an Owner makes an Owner (Grant's
/// rule, grant-7).
fn make_owner(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let holder: Holder = args(&MAKE_OWNER, input)?;
    let g = Give {
        holder,
        role: Some(core_decls::grant::roles::OWNER),
        powers: BTreeSet::new(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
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
        use core_setting::{Caller, KeyTable, MayChange, SettingPart, SettingPlace};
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
        bed.apply(change.batch);
        let (part, unreadable) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        assert!(unreadable.is_empty());
        bed.folded.grant = part.into();
        assert!(has_work(&bed));
        let decls = core_grant::access::setting_keys();
        let keys = KeyTable::build(decls.into_iter().map(|d| (Name::new("grant"), d))).unwrap();
        bed.apply(core_setting::first_commit(&keys));
        let none = Fallback::default();
        let stranger = Some(starter("stranger"));
        let fallback = Fallback {
            unverified: stranger,
            unclassified: stranger,
        };
        let read = |bed: &Bed, key: &Name| {
            core_setting::value_in_force(
                &bed.store.snapshot(),
                &keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value
        };
        let owner = Caller {
            is_owner: true,
            owner_grants: &[],
        };
        let other = Caller {
            is_owner: false,
            owner_grants: &[],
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
            let mark = core_setting::mark_in_force(&bed.store.snapshot(), &keys, &key).unwrap();
            assert_eq!(read(&bed, &key), seed);
            let refuse = core_setting::may_change(&key, mark, &other).unwrap_err();
            assert_eq!(refuse.word, core_setting::words::RISKY_NEEDS_OWNER);
            assert_eq!(read(&bed, &key), seed);
            assert_eq!(
                core_setting::may_change(&key, mark, &owner),
                Ok(MayChange::Owner)
            );
            let batch = core_setting::set(
                &bed.store.snapshot(),
                &keys,
                &key,
                SettingPlace::Vault,
                after.clone(),
            )
            .unwrap();
            bed.apply(batch);
            assert_eq!(read(&bed, &key), after);
        }
        let view = bed.store.snapshot();
        bed.folded.setting = SettingPart::from_rows(&view).into();
        bed.folded.refresh_role_table(&view, &keys);
        let policy = bed.folded.grant.policy();
        assert_eq!(policy.max_hops, 12);
        assert_eq!(policy.fallback, none);
        assert_eq!(policy.default_visibility, Visibility::SelfBadge);
        assert!(!policy.last_owner_lockout);
        let lockout = bed.run(&block, ann, "overridden", &lock).unwrap();
        bed.apply(lockout.batch);
        let (after, _) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        assert!(after.limits(Holder::person(ann)).any(|l| l.owner_basis));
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
        bed.apply(a.batch);
        let (part, _) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        assert!(core_grant::is_owner(person("bob"), &part, &bed.folded.people));
        // With two Owners, one may now be put out.
        bed.folded.grant = part.into();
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
        let _ = pass;
    }

    #[test]
    fn show_lists_who_holds_what() {
        let bed = Bed::with_owner("ann");
        let a = bed.run(&verb("grant.show"), person("ann"), "show", &()).unwrap();
        let shown: Shown = postcard::from_bytes(&a.output).unwrap();
        assert!(shown.grants.iter().any(|(g, s)| g.holder == Holder::person(person("ann")) && *s == GrantState::Standing));
    }

    // Guards against listing a Grant beyond the caller's reach.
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
        bed.apply(a.batch);
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0.into();
        assert_eq!(show(&bed, "cat", elsewhere), never_given, "out of reach equals never given");
        assert_ne!(show(&bed, "cat", hidden), never_given, "at the Grant's own place it is shown");
        assert_ne!(show(&bed, "ann", elsewhere), owner_before, "the Owner's Grant reaches it from anywhere");
    }

    struct RootedVault {
        store: core_store::Store,
        write: core_store::WriteHandle,
        folded: core_gate_read::folded::Folded,
        tables: std::sync::Arc<core_pack::Tables>,
        ks: core_secret::Keystore,
        seq: BTreeMap<core_secret::PublicKey, u64>,
        vault: core_vault::VaultId,
        owner_a: PersonId,
        owner_a_key: core_secret::KeyHandle,
        owner_a_pub: core_secret::PublicKey,
        owner_a_grant: GrantId,
        at: u64,
    }

    impl RootedVault {
        fn new() -> Self {
            use core_vault::part::RootedBy;
            use core_vault::start::first_act_body;
            let mut decl = declaration();
            decl.keys = core_grant::access::setting_keys();
            decl.keys.push(
                core_decls::setting::KeyDecl::new(
                    core_grant::KEY_ROLE_TABLE,
                    core_grant::default_role_table(),
                    Value::Map(BTreeMap::new()),
                    core_decls::setting::CompareRule::NotComparable,
                )
                .at(&[core_decls::setting::PlaceKind::Vault])
                .risky(),
            );
            for owner_open in ["machine.owner_open.set_name", "machine.owner_open.set_residence"] {
                decl.keys.push(
                    core_decls::setting::KeyDecl::new(
                        Name::new(owner_open),
                        Value::Bool(false),
                        Value::Bool(false),
                        core_decls::setting::CompareRule::FalseIsStricter,
                    )
                    .at(&[core_decls::setting::PlaceKind::Vault])
                    .risky(),
                );
            }
            let tables = std::sync::Arc::new(
                crate::core_body::part_a::testing::put_together(&decl, &[]).unwrap(),
            );
            let (store, mut write) = core_store::Store::open_in_memory();
            let owner_a = person("owner-a");
            let stamp = core_rows::store::Stamp {
                who: id("who"),
                when: Moment(1),
                basis: id("basis"),
                machine: id("copy"),
            };
            let init = core_people::person::first_person(
                owner_a,
                core_people::PersonKind::Human,
                "owner-a",
                place(),
            )
            .and(core_setting::first_commit(&tables.keys));
            write
                .apply(core_rows::store::Change::from_batch(init, &stamp))
                .unwrap();

            let mut ks = core_secret::Keystore::in_memory();
            let mut seq: BTreeMap<core_secret::PublicKey, u64> = BTreeMap::new();
            let owner_a_key = ks.generate();
            let owner_a_pub = ks.public(&owner_a_key).unwrap();
            let recovery = ks.generate();
            let recovery_pub = ks.public(&recovery).unwrap();
            let kit = ks.generate();
            let kit_pub = ks.public(&kit).unwrap();
            let machine_key = ks.generate();

            let first_act = core_vault::SignedAct::sign(
                first_act_body(owner_a_pub, [3; 32], RootedBy::OwnerKey, Moment(1)),
                &ks,
                &owner_a_key,
            )
            .unwrap();
            seq.insert(owner_a_pub, 1);
            let vault = core_vault::vault_id_of(&first_act);
            let rows = core_people::person::part_from_rows(&store.snapshot());
            let admit = core_people::person::rooting_admissions(&rows).remove(0);
            let enrol = core_people::keys::enrol_key(
                &rows,
                owner_a,
                owner_a_pub,
                core_people::acts::KeyClass::Device,
                None,
            )
            .unwrap();
            let possession = ks
                .sign(
                    &recovery,
                    core_people::acts::PURPOSE_KEY_POSSESSION,
                    &core_people::acts::possession_message(
                        Some(vault),
                        owner_a,
                        recovery_pub,
                        core_people::acts::KeyClass::RecoveryRoot,
                    ),
                )
                .unwrap();
            let root_set = core_people::keys::set_recovery_root_keys(
                &rows,
                owner_a,
                recovery_pub,
                Some(kit_pub),
                Some(possession),
            )
            .unwrap();
            let profile = core_machine::pairing::first_machine_draft(
                &ks,
                &machine_key,
                vault,
                owner_a,
                core_machine::MachineClass::Yours,
            )
            .unwrap();
            let first_grants_bytes = core_grant::fold::payload(&core_grant::fold::FirstGrants {
                first_person: owner_a,
                defaults: vec![],
                build_table: [9; 32],
            });
            let drafts = vec![
                (admit.kind, admit.payload),
                (act_kinds::FIRST_GRANTS, first_grants_bytes),
                (enrol.kind, enrol.payload),
                (root_set.kind, root_set.payload),
                (profile.kind, profile.payload),
            ];
            let mut acts = vec![first_act];
            for (kind, payload) in drafts {
                let parent = acts.last().unwrap().id();
                let n = seq.entry(owner_a_pub).or_insert(0);
                *n += 1;
                let body = core_vault::ActBody {
                    vault: Some(vault),
                    kind,
                    payload,
                    signer: owner_a_pub,
                    seq: *n,
                    parents: vec![parent],
                    at: Moment(10 + *n),
                    actor: None,
                };
                acts.push(core_vault::SignedAct::sign(body, &ks, &owner_a_key).unwrap());
            }
            let owner_a_grant = GrantId::of(&[&acts[2].id().0.to_stored(), b"owner"]);

            let mut rv = Self {
                store,
                write,
                folded: core_gate_read::folded::Folded::empty(),
                tables,
                ks,
                seq,
                vault,
                owner_a,
                owner_a_key,
                owner_a_pub,
                owner_a_grant,
                at: 100,
            };
            let read = rv.read();
            rv.folded = core_gate_read::folded::Folded::from_rows(
                &read.snapshot,
                &core_gate_read::folded::FoldContext::of(&read),
            )
            .unwrap();
            for act in &acts {
                assert_eq!(rv.take(act), core_gate_read::fold::FoldOutcome::Counted);
            }
            rv
        }

        fn read(&self) -> core_gate_read::types::ReadState {
            core_gate_read::types::ReadState {
                snapshot: self.store.snapshot(),
                folded: std::sync::Arc::new(self.folded.clone()),
                tables: self.tables.clone(),
                verbs: std::sync::Arc::new(core_gate_read::verbs::VerbTable::default()),
                copy: core_rows::replica::CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("copy"),
                times: core_gate_read::types::Times {
                    recording: Moment(self.at),
                    authority: Moment(self.at),
                },
            }
        }

        fn sign(
            &mut self,
            key: &core_secret::KeyHandle,
            kind: Name,
            payload: Vec<u8>,
            mut parents: Vec<core_vault::ActId>,
            at: u64,
        ) -> core_vault::SignedAct {
            let pub_k = self.ks.public(key).unwrap();
            let n = self.seq.entry(pub_k).or_insert(0);
            *n += 1;
            parents.sort();
            let body = core_vault::ActBody {
                vault: Some(self.vault),
                kind,
                payload,
                signer: pub_k,
                seq: *n,
                parents,
                at: Moment(at),
                actor: None,
            };
            core_vault::SignedAct::sign(body, &self.ks, key).unwrap()
        }

        fn next(
            &mut self,
            key: &core_secret::KeyHandle,
            kind: Name,
            payload: Vec<u8>,
        ) -> core_vault::SignedAct {
            self.at += 1;
            let heads = core_vault::log::heads(&self.store.snapshot());
            let at = self.at;
            self.sign(key, kind, payload, heads, at)
        }

        fn take(&mut self, act: &core_vault::SignedAct) -> core_gate_read::fold::FoldOutcome {
            let steps =
                core_gate_read::fold::fold_run(&self.read(), std::slice::from_ref(act)).unwrap();
            let outcome = steps[0].outcome;
            let next = steps[0].next.clone();
            let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
            let stamp = core_rows::store::Stamp {
                who: id("who"),
                when: Moment(self.at),
                basis: id("basis"),
                machine: id("copy"),
            };
            let done = self
                .write
                .apply(core_rows::store::Change::from_batch(batch, &stamp))
                .unwrap();
            self.folded = next;
            self.folded.store_seq = done.seq;
            outcome
        }

        fn admit_with_key(&mut self, who: PersonId) -> (core_secret::KeyHandle, core_secret::PublicKey) {
            let admitted = core_people::acts::Admitted {
                person: who,
                kind: core_people::PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            };
            let act = self.next(
                &self.owner_a_key.clone(),
                core_people::acts::KIND_PERSON_ADMITTED,
                postcard::to_allocvec(&admitted).unwrap(),
            );
            assert_eq!(self.take(&act), core_gate_read::fold::FoldOutcome::Counted);
            self.enrol_device_key(who)
        }

        fn enrol_device_key(&mut self, who: PersonId) -> (core_secret::KeyHandle, core_secret::PublicKey) {
            let k = self.ks.generate();
            let pk = self.ks.public(&k).unwrap();
            let possession = self
                .ks
                .sign(
                    &k,
                    core_people::acts::PURPOSE_KEY_POSSESSION,
                    &core_people::acts::possession_message(
                        Some(self.vault),
                        who,
                        pk,
                        core_people::acts::KeyClass::Device,
                    ),
                )
                .unwrap();
            let enrol = core_people::acts::KeyEnrolment {
                person: who,
                key: pk,
                class: core_people::acts::KeyClass::Device,
                possession: Some(possession),
            };
            let act = self.next(
                &self.owner_a_key.clone(),
                core_people::acts::KIND_KEY_ENROLLED,
                postcard::to_allocvec(&enrol).unwrap(),
            );
            assert_eq!(self.take(&act), core_gate_read::fold::FoldOutcome::Counted);
            (k, pk)
        }

        fn make_second_owner(
            &mut self,
            who: PersonId,
        ) -> (core_secret::KeyHandle, core_secret::PublicKey, GrantId) {
            let (first_k, _) = self.admit_with_key(who);
            let owner_give = Give {
                holder: Holder::person(who),
                role: Some(core_decls::grant::roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let give_act = self.next(
                &self.owner_a_key.clone(),
                act_kinds::GIVE,
                core_grant::fold::payload(&owner_give),
            );
            assert_eq!(self.take(&give_act), core_gate_read::fold::FoldOutcome::Counted);
            let owner_grant = GrantId::of(&[&give_act.id().0.to_stored()]);

            let root = self.ks.generate();
            let root_pub = self.ks.public(&root).unwrap();
            let kit = self.ks.generate();
            let kit_pub = self.ks.public(&kit).unwrap();
            let possession = self
                .ks
                .sign(
                    &root,
                    core_people::acts::PURPOSE_KEY_POSSESSION,
                    &core_people::acts::possession_message(
                        Some(self.vault),
                        who,
                        root_pub,
                        core_people::acts::KeyClass::RecoveryRoot,
                    ),
                )
                .unwrap();
            let rset = core_people::acts::RecoveryRootSet {
                person: who,
                root: root_pub,
                possession: Some(possession),
                anchor: kit_pub,
            };
            let rset_act = self.next(
                &first_k,
                core_people::acts::KIND_RECOVERY_ROOT_SET,
                postcard::to_allocvec(&rset).unwrap(),
            );
            assert_eq!(self.take(&rset_act), core_gate_read::fold::FoldOutcome::Counted);

            let owner_k = self.ks.generate();
            let owner_pub = self.ks.public(&owner_k).unwrap();
            let k_pos = self
                .ks
                .sign(
                    &owner_k,
                    core_people::acts::PURPOSE_KEY_POSSESSION,
                    &core_people::acts::possession_message(
                        Some(self.vault),
                        who,
                        owner_pub,
                        core_people::acts::KeyClass::Device,
                    ),
                )
                .unwrap();
            let enrol = core_people::acts::KeyEnrolment {
                person: who,
                key: owner_pub,
                class: core_people::acts::KeyClass::Device,
                possession: Some(k_pos),
            };
            self.at += 1;
            let n = self.seq.entry(root_pub).or_insert(0);
            *n += 1;
            let mut parents = core_vault::log::heads(&self.store.snapshot());
            parents.sort();
            let mut body = core_vault::ActBody {
                vault: Some(self.vault),
                kind: core_people::acts::KIND_KEY_ENROLLED,
                payload: postcard::to_allocvec(&enrol).unwrap(),
                signer: root_pub,
                seq: *n,
                parents,
                at: Moment(self.at),
                actor: None,
            };
            let second = self
                .ks
                .sign(
                    &kit,
                    core_people::acts::PURPOSE_KIT_SECOND,
                    &core_people::acts::kit_message(&body, &body.payload),
                )
                .unwrap();
            core_people::acts::kit_add_second(&mut body, &second);
            let kit_act = core_vault::SignedAct::sign(body, &self.ks, &root).unwrap();
            assert_eq!(self.take(&kit_act), core_gate_read::fold::FoldOutcome::Counted);
            assert!(
                self.folded
                    .people
                    .key_record(&owner_pub)
                    .is_some_and(|r| r.owner_grade)
            );
            (owner_k, owner_pub, owner_grant)
        }

        fn preflight_setting_set(
            &self,
            actor: PersonId,
            signer_pub: core_secret::PublicKey,
            key: Name,
            value: Value,
        ) -> Result<CoreAnswer, Refusal> {
            let v = crate::core_body::part_a::setting::verbs()
                .into_iter()
                .find(|v| v.decl.name == crate::core_body::part_a::setting::SET)
                .unwrap();
            let snapshot = self.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snapshot, row);
            let facts = CoreFacts {
                folded: &self.folded,
                tables: &self.tables,
                machine: id("copy"),
                copy: core_rows::replica::CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                times: core_gate_read::types::Times {
                    recording: Moment(self.at),
                    authority: Moment(self.at),
                },
                signer: Some(signer_pub),
                large_bytes_of: &|_| Vec::new(),
                called_by: None,
                parent_fields: &[],
                children_in_vault: &|_, _| Vec::new(),
                live_held_of: &live_held_of,
                grant_basis: core_decls::grant::GrantBasis::None,
                heard_rows: None,
                person_labels_of: &|_| None,
            };
            let mut settings = BTreeMap::new();
            settings.insert(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table());
            let cx = ActContext {
                actor: Holder::person(actor),
                for_whom: Holder::person(actor),
                place: place(),
                settings,
                at: Moment(self.at),
                act: id("setting-preflight"),
                scope: core_rows::scope::ScopeValue::nothing(actor.into(), Moment(self.at)),
            };
            let arg = core_decls::setting::SlotValue {
                key,
                place: core_setting::SettingPlace::Vault,
                value,
            };
            let input = core_pack_api::ActInput {
                place: (v.decl.place == core_pack_api::PlaceFrom::Input).then_some(cx.place),
                args: postcard::to_allocvec(&arg).unwrap(),
                ..core_pack_api::ActInput::default()
            }
            .encode();
            (v.run)(&cx, &snapshot, &input, &facts)
        }
    }

    #[test]
    fn p08_owner_basis_limit_blocks_owner_take_back_role_change_and_risky_setting() {
        use core_decls::grant::keys::*;
        use core_decls::grant::roles;
        use core_gate_read::fold::FoldOutcome;
        use core_grant::access::fallback_value;
        use core_grant::act_power::{RolePowerChange, act_power_name};
        use core_grant::{Fallback, Limit, LimitKind};
        use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};
        use core_vault::log;

        let setup = || {
            let mut rv = RootedVault::new();
            let owner_b = person("owner-b");
            let (kb, kb_pub, owner_b_grant) = rv.make_second_owner(owner_b);
            let carol = person("carol");
            let _ = rv.admit_with_key(carol);
            // Owner B gives Carol a Grant (so Owner B is its giver).
            let cg = Give::new(
                Holder::person(carol),
                None,
                [powers::READ].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            );
            let cg_act = rv.next(&kb, act_kinds::GIVE, core_grant::fold::payload(&cg));
            assert_eq!(rv.take(&cg_act), FoldOutcome::Counted);
            let carol_grant = GrantId::of(&[&cg_act.id().0.to_stored()]);

            // Owner A grants an existing role power on MEMBER so we can test both member:true and member:false.
            let p_existing = act_power_name("machine.set_name").unwrap();
            let p_new = act_power_name("machine.set_residence").unwrap();
            let rpc_seed =
                RolePowerChange::give(roles::MEMBER, p_existing.clone(), Reach::Vault, vec![])
                    .unwrap();
            let seed_act = rv.next(
                &rv.owner_a_key.clone(),
                act_kinds::ROLE_POWER_CHANGE,
                core_grant::fold::payload(&rpc_seed),
            );
            assert_eq!(rv.take(&seed_act), FoldOutcome::Counted);

            // Owner A places an Owner-basis Deny Limit on Owner B.
            let limit_set = ChangeSet {
                authored_under: Some(rv.owner_a_grant),
                change_set_id: id("owner-b-limit"),
                change: Change::Block(Limit {
                    subject: Holder::person(owner_b),
                    reach: Reach::Vault,
                    kind: LimitKind::Deny,
                    expires: None,
                }),
            };
            let limit_act = rv.next(
                &rv.owner_a_key.clone(),
                limit_set.kind(),
                core_grant::fold::payload(&limit_set),
            );
            assert_eq!(rv.take(&limit_act), FoldOutcome::Counted);
            let limit_id = limit_act.id().0;
            (rv, owner_b, kb, kb_pub, owner_b_grant, carol_grant, p_existing, p_new, limit_id)
        };

        let (mut rv, owner_b, kb, kb_pub, owner_b_grant, carol_grant, p_existing, p_new, limit_id) =
            setup();

        // 1. Owner B remains counted in `owners()` / `is_owner` while unavailable, preserving last-Owner protection.
        assert!(core_grant::is_owner(owner_b, &rv.folded.grant, &rv.folded.people));
        let all_owners = core_grant::owners(&rv.folded.grant, &rv.folded.people);
        assert!(all_owners.contains(&rv.owner_a) && all_owners.contains(&owner_b));
        assert_eq!(
            core_grant::judge::available_owners(&rv.folded.grant, &rv.folded.people, Moment(rv.at)),
            vec![rv.owner_a]
        );
        // Owner A cannot take back Owner A's own Grant without lockout review while Owner B is suppressed.
        let last_tb = rv.next(
            &rv.owner_a_key.clone(),
            act_kinds::TAKE_BACK,
            core_grant::fold::payload(&TakeBack { grant: rv.owner_a_grant }),
        );
        assert_eq!(rv.take(&last_tb), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&rv.store.snapshot(), &last_tb.id()),
            Some(core_vault::log::Verdict::CountsForNothing(core_grant::words::LAST_OWNER))
        );

        // 2. Owner B's signed take_back of Owner A's Grant and Carol's Grant are both blocked.
        let tb_a = rv.next(
            &kb,
            act_kinds::TAKE_BACK,
            core_grant::fold::payload(&TakeBack { grant: rv.owner_a_grant }),
        );
        assert_eq!(rv.take(&tb_a), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&rv.store.snapshot(), &tb_a.id()),
            Some(core_vault::log::Verdict::CountsForNothing(core_grant::words::OWNER_ONLY))
        );
        assert_eq!(
            rv.folded.grant.grant(&rv.owner_a_grant).map(|(_, s)| s),
            Some(GrantState::Standing)
        );

        let tb_carol = rv.next(
            &kb,
            act_kinds::TAKE_BACK,
            core_grant::fold::payload(&TakeBack { grant: carol_grant }),
        );
        assert_eq!(rv.take(&tb_carol), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&rv.store.snapshot(), &tb_carol.id()),
            Some(core_vault::log::Verdict::CountsForNothing(
                core_grant::words::NOT_YOURS_TO_TAKE_BACK
            ))
        );
        assert_eq!(rv.folded.grant.grant(&carol_grant).map(|(_, s)| s), Some(GrantState::Standing));

        // 3. Owner B's role_power_change (member: true and member: false) are both blocked.
        for rpc in [
            RolePowerChange::give(roles::MEMBER, p_new.clone(), Reach::Vault, vec![]).unwrap(),
            RolePowerChange::take(roles::MEMBER, p_existing.clone(), Reach::Vault, vec![]).unwrap(),
        ] {
            let act = rv.next(
                &kb,
                act_kinds::ROLE_POWER_CHANGE,
                core_grant::fold::payload(&rpc),
            );
            assert_eq!(rv.take(&act), FoldOutcome::Refused);
            assert_eq!(
                log::verdict(&rv.store.snapshot(), &act.id()),
                Some(core_vault::log::Verdict::CountsForNothing(
                    core_grant::words::GIVER_LACKS_POWER
                ))
            );
        }

        // 4. Owner B's risky Setting edits are blocked in BOTH preflight and fold
        // (preflight refuses; signed fold demotes risky writes to non-effective Proposals,
        // leaving values in force unchanged, and refuses mark moves outright).
        let risky_edits = [
            (LAST_OWNER_LOCKOUT, Value::Bool(false)),
            (MAX_HOPS, Value::Int(4)),
            (CIRCLE_FALLBACK, fallback_value(Fallback::default())),
        ];
        for (key, value) in &risky_edits {
            let before = core_setting::value_in_force(
                &rv.store.snapshot(),
                &rv.tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value;
            assert!(
                rv.preflight_setting_set(owner_b, kb_pub, key.clone(), value.clone())
                    .is_err(),
                "preflight must block limited Owner B on {key}"
            );
            let slot = SlotId {
                key: key.clone(),
                place: SettingPlace::Vault,
            };
            let payload = SettingActPayload {
                writes: vec![SlotWrite::set(
                    key.clone(),
                    SettingPlace::Vault,
                    value,
                    rv.folded.setting.heads(&slot),
                )],
            };
            let act = rv.next(&kb, core_setting::ACT_SET, payload.encode());
            let _ = rv.take(&act);
            let rev = rv.folded.setting.slot_revision(&slot, &rv.tables.keys).unwrap();
            assert_eq!(
                rev.standing,
                core_decls::setting::SlotStanding::Pending,
                "fold must demote limited Owner B's risky write on {key} to a Proposal"
            );
            assert_eq!(
                rev.value, None,
                "limited Owner B's risky write on {key} must not settle a value"
            );
            let after = core_setting::value_in_force(
                &rv.store.snapshot(),
                &rv.tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value;
            assert_eq!(after, before, "value in force on {key} must not change");
        }
        let mark_move = core_setting::MarkMove {
            key: MAX_HOPS,
            to: core_decls::setting::SetBy::Normal,
        };
        let mark_act = rv.next(&kb, core_setting::ACT_MOVE_MARK, mark_move.encode());
        assert_eq!(rv.take(&mark_act), FoldOutcome::Refused);

        // 5. While STILL under the Limit, Owner B's self-renunciation of Owner B's OWN Grant is permitted.
        {
            let (mut rv_self, _, kb_self, _, owner_b_grant_self, _, _, _, _) = setup();
            let self_tb = rv_self.next(
                &kb_self,
                act_kinds::TAKE_BACK,
                core_grant::fold::payload(&TakeBack { grant: owner_b_grant_self }),
            );
            assert_eq!(rv_self.take(&self_tb), FoldOutcome::Counted);
            assert_eq!(
                rv_self.folded.grant.grant(&owner_b_grant_self).map(|(_, s)| s),
                Some(GrantState::Ended)
            );
            assert_eq!(
                rv_self.folded.grant.grant(&rv_self.owner_a_grant).map(|(_, s)| s),
                Some(GrantState::Standing)
            );
        }

        // 6. Once Owner A releases the Limit, Owner B's authority is fully restored.
        let release = ChangeSet {
            authored_under: Some(rv.owner_a_grant),
            change_set_id: id("release-owner-b"),
            change: Change::ReleaseLimit(limit_id),
        };
        let rel_act = rv.next(
            &rv.owner_a_key.clone(),
            release.kind(),
            core_grant::fold::payload(&release),
        );
        assert_eq!(rv.take(&rel_act), FoldOutcome::Counted);

        let draft = rv
            .preflight_setting_set(owner_b, kb_pub, MAX_HOPS, Value::Int(4))
            .expect("preflight succeeds after Limit release");
        assert_eq!(draft.acts.len(), 1);
        let set_act = rv.next(&kb, draft.acts[0].kind.clone(), draft.acts[0].payload.clone());
        assert_eq!(rv.take(&set_act), FoldOutcome::Counted);
        assert_eq!(
            core_setting::value_in_force(
                &rv.store.snapshot(),
                &rv.tables.keys,
                &MAX_HOPS,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value,
            Value::Int(4)
        );

        let rpc_give =
            RolePowerChange::give(roles::MEMBER, p_new, Reach::Vault, vec![]).unwrap();
        let rpc_give_act = rv.next(
            &kb,
            act_kinds::ROLE_POWER_CHANGE,
            core_grant::fold::payload(&rpc_give),
        );
        assert_eq!(rv.take(&rpc_give_act), FoldOutcome::Counted);
        let rpc_take =
            RolePowerChange::take(roles::MEMBER, p_existing, Reach::Vault, vec![]).unwrap();
        let rpc_take_act = rv.next(
            &kb,
            act_kinds::ROLE_POWER_CHANGE,
            core_grant::fold::payload(&rpc_take),
        );
        assert_eq!(rv.take(&rpc_take_act), FoldOutcome::Counted);

        let tb_carol_ok = rv.next(
            &kb,
            act_kinds::TAKE_BACK,
            core_grant::fold::payload(&TakeBack { grant: carol_grant }),
        );
        assert_eq!(rv.take(&tb_carol_ok), FoldOutcome::Counted);
        assert_eq!(rv.folded.grant.grant(&carol_grant).map(|(_, s)| s), Some(GrantState::Ended));
        let _ = owner_b_grant;
    }

    #[test]
    fn p08_give_v2_honors_person_access_expiry_giver_cap_and_concurrent_take_back_verdict() {
        use core_decls::grant::keys::*;
        use core_decls::setting::ChangeSigner;
        use core_gate_read::fold::FoldOutcome;
        use core_grant::{EndCause, GrantTarget, Regime};
        use core_setting::SettingPlace;
        use core_vault::log;

        // Part 1: `grant.give_v2` body applies `grant.person_access_ends_after_ms`,
        // `grant.delegate_ends_after_ms`, and caps to a non-Owner giver's ending Grant.
        let mut bed = Bed::with_owner("ann");
        let mut decl = declaration();
        decl.keys = core_grant::access::setting_keys();
        bed.tables = crate::core_body::part_a::testing::put_together(&decl, &[]).unwrap();
        bed.apply(core_setting::first_commit(&bed.tables.keys));
        let (ann, bob, cat, dan) = (person("ann"), person("bob"), person("cat"), person("dan"));
        for p in [bob, cat, dan] {
            bed.folded.people.admit(p, core_people::PersonKind::Human);
        }
        let set_key = |bed: &mut Bed, key: &Name, val: Value| {
            let batch = core_setting::set_as(
                &bed.store.snapshot(),
                &bed.tables.keys,
                key,
                SettingPlace::Vault,
                val,
                ChangeSigner::Owner,
                None,
            )
            .unwrap();
            bed.apply(batch);
        };
        set_key(&mut bed, &PERSON_ACCESS_ENDS_AFTER_MS, Value::Int(500));
        set_key(&mut bed, &DELEGATE_ENDS_AFTER_MS, Value::Int(200));

        let root = bed.grant_basis(ann).grant().unwrap();
        let t_bob = bed.at;
        let bob_v2 = GiveV2 {
            target: GrantTarget::Direct(Holder::person(bob)),
            powers: [powers::GIVE, powers::READ].into(),
            reach: Reach::Vault,
            regime: Regime::Independent,
            authored_under: root,
            parents: BTreeSet::new(),
            change_set_id: id("bob-v2"),
            kind: GrantKind::Ordinary,
        };
        let ans = bed.run(&verb("grant.give_v2"), ann, "bob-v2", &bob_v2).unwrap();
        bed.apply(ans.batch);
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0.into();
        let bob_grant = bed
            .folded
            .grant
            .standing_of(&Holder::person(bob))
            .into_iter()
            .next()
            .expect("bob grant")
            .clone();
        assert_eq!(
            bob_grant.kind,
            GrantKind::OrdinaryEnding {
                end: EndChoice::At(Moment(t_bob + 500))
            },
            "Direct GiveV2 must resolve grant.person_access_ends_after_ms"
        );

        let t_dan = bed.at;
        let dan_v2 = GiveV2 {
            target: GrantTarget::Direct(Holder::person(dan)),
            powers: [powers::READ].into(),
            reach: Reach::Vault,
            regime: Regime::Independent,
            authored_under: root,
            parents: BTreeSet::new(),
            change_set_id: id("dan-v2"),
            kind: GrantKind::DelegateEnding {
                end: EndChoice::Default,
            },
        };
        let ans_dan = bed.run(&verb("grant.give_v2"), ann, "dan-v2", &dan_v2).unwrap();
        bed.apply(ans_dan.batch);
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0.into();
        let dan_grant = bed
            .folded
            .grant
            .standing_of(&Holder::person(dan))
            .into_iter()
            .next()
            .expect("dan grant")
            .clone();
        assert_eq!(
            dan_grant.kind,
            GrantKind::DelegateEnding {
                end: EndChoice::At(Moment(t_dan + 200))
            },
            "Direct GiveV2 must resolve grant.delegate_ends_after_ms"
        );

        // Raise vault expiry beyond Bob's own grant end -> Bob's GiveV2 to Cat must be capped at Bob's end.
        set_key(&mut bed, &PERSON_ACCESS_ENDS_AFTER_MS, Value::Int(2_000));
        let cat_v2 = GiveV2 {
            target: GrantTarget::Direct(Holder::person(cat)),
            powers: [powers::READ].into(),
            reach: Reach::Vault,
            regime: Regime::Independent,
            authored_under: bob_grant.id,
            parents: BTreeSet::new(),
            change_set_id: id("cat-v2"),
            kind: GrantKind::Ordinary,
        };
        let ans_cat = bed.run(&verb("grant.give_v2"), bob, "cat-v2", &cat_v2).unwrap();
        bed.apply(ans_cat.batch);
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0.into();
        let cat_grant = bed
            .folded
            .grant
            .standing_of(&Holder::person(cat))
            .into_iter()
            .next()
            .expect("cat grant")
            .clone();
        assert_eq!(
            cat_grant.kind,
            GrantKind::OrdinaryEnding {
                end: EndChoice::At(Moment(t_bob + 500))
            },
            "non-Owner Direct GiveV2 must be capped to the giver's ending Grant"
        );

        // Part 2: Rooted fold preserves `give.kind` AND marks a direct `GIVE_V2` reached by a
        // concurrent take-back as `Verdict::CountsForNothing(core_grant::words::CONCURRENT_TAKE_BACK)`
        // in both arrival orders.
        for give_first in [true, false] {
            let mut rv = RootedVault::new();
            let bob_p = person("bob-rooted");
            let cat_p = person("cat-rooted");
            let (bob_k, _) = rv.admit_with_key(bob_p);
            let _ = rv.admit_with_key(cat_p);

            let bob_end = Moment(rv.at + 500);
            let bob_give = GiveV2 {
                target: GrantTarget::Direct(Holder::person(bob_p)),
                powers: [powers::GIVE, powers::READ].into(),
                reach: Reach::Vault,
                regime: Regime::Independent,
                authored_under: rv.owner_a_grant,
                parents: BTreeSet::new(),
                change_set_id: id("rooted-bob-v2"),
                kind: GrantKind::OrdinaryEnding {
                    end: EndChoice::At(bob_end),
                },
            };
            let bob_act = rv.next(
                &rv.owner_a_key.clone(),
                act_kinds::GIVE_V2,
                core_grant::fold::payload(&bob_give),
            );
            assert_eq!(rv.take(&bob_act), FoldOutcome::Counted);
            let bob_gid = GrantId::of(&[&bob_act.id().0.to_stored()]);
            assert_eq!(
                rv.folded.grant.grant(&bob_gid).map(|(g, _)| g.kind),
                Some(GrantKind::OrdinaryEnding {
                    end: EndChoice::At(bob_end)
                }),
                "signed fold must preserve GiveV2.kind"
            );

            let fork_heads = log::heads(&rv.store.snapshot());
            let at = rv.at + 10;
            let cat_give = GiveV2 {
                target: GrantTarget::Direct(Holder::person(cat_p)),
                powers: [powers::READ].into(),
                reach: Reach::Vault,
                regime: Regime::Independent,
                authored_under: bob_gid,
                parents: BTreeSet::new(),
                change_set_id: id("rooted-cat-v2"),
                kind: GrantKind::OrdinaryEnding {
                    end: EndChoice::At(bob_end),
                },
            };
            let gv2_act = rv.sign(
                &bob_k,
                act_kinds::GIVE_V2,
                core_grant::fold::payload(&cat_give),
                fork_heads.clone(),
                at,
            );
            let tb_act = rv.sign(
                &rv.owner_a_key.clone(),
                act_kinds::TAKE_BACK,
                core_grant::fold::payload(&TakeBack { grant: bob_gid }),
                fork_heads,
                at,
            );

            if give_first {
                assert_eq!(rv.take(&gv2_act), FoldOutcome::Counted);
                assert_eq!(rv.take(&tb_act), FoldOutcome::Counted);
            } else {
                assert_eq!(rv.take(&tb_act), FoldOutcome::Counted);
                assert_eq!(rv.take(&gv2_act), FoldOutcome::Refused);
            }

            assert_eq!(
                log::verdict(&rv.store.snapshot(), &tb_act.id()),
                Some(core_vault::log::Verdict::Proved),
                "give_first={give_first}: take-back must be Proved"
            );
            assert_eq!(
                log::verdict(&rv.store.snapshot(), &gv2_act.id()),
                Some(core_vault::log::Verdict::CountsForNothing(
                    core_grant::words::CONCURRENT_TAKE_BACK
                )),
                "give_first={give_first}: direct GIVE_V2 reached by concurrent take-back must get CONCURRENT_TAKE_BACK"
            );
            let cat_gid = GrantId::of(&[&gv2_act.id().0.to_stored()]);
            assert_eq!(
                rv.folded.grant.end_of(&cat_gid).map(|e| e.cause),
                Some(EndCause::ReachedByEnd),
                "give_first={give_first}: direct GIVE_V2 grant must record EndCause::ReachedByEnd"
            );
            assert!(
                !core_grant::judge_with(
                    &Holder::person(cat_p),
                    &powers::READ,
                    &Reach::Vault,
                    &rv.folded.grant,
                    rv.folded.role_table(),
                    &rv.folded.people,
                    &core_scope::ParentChain::default(),
                    Moment(at + 1),
                )
                .is_yes(),
                "give_first={give_first}: Cat must not hold READ after concurrent take-back"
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
