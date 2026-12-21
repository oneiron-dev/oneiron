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
use core_grant::fold::{Give, OwnDataGive, PassMake, TakeBack};
use core_decls::grant::{EndChoice, Holder};
use core_people::PersonId;
use core_decls::grant::powers;
use core_grant::{GrantKind, GrantState, PassId, Reach, act_kinds};
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_decls::setting::{Loss, Value};
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "grant_openings.rs"]
mod grant_openings;
pub use grant_openings::GrantOpening;

pub const GIVE: Name = Name::new("grant.give");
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
    /// All live explicit openings for a direct Owner; empty for every other reader.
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
    vec![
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

/// One of Grant's acts: a draft in a rooted vault; rows on one machine with no root (also the
/// pack's own Grant, `pack.give_grant`).
pub(crate) fn grant_act(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, kind: Name, payload: Vec<u8>, reach: &Reach) -> Result<CoreAnswer, Refusal> {
    let f = facts.folded;
    if f.rooted {
        return Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![crate::types::ActDraft { kind, payload }] });
    }
    let (next, batch) = core_grant::rows::apply_on_one_machine_with_authority(
        view,
        &f.grant,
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
        Some((g, _)) if kind == act_kinds::GIVE && core_grant::access::is_app_or_agent(&g.holder, &f.people) => {
            batch.put(core_grant::access::last_use_row(id, cx.at, &super::vault_place()))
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
    grant_act(cx, view, facts, act_kinds::GIVE, core_grant::fold::payload(&g), &reach)
}

fn give_role(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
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

pub(super) fn kind_at_give(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, g: &Give) -> Result<GrantKind, Refusal> {
    let left_to_the_vault = is_left_to_vault(g.kind);
    if let Some(kind) = g.widens.and_then(|old| widened_kind(facts, old, g, left_to_the_vault)) {
        return Ok(kind);
    }
    let at = crate::core_body::part_a::setting::read_at(view, cx, facts)?;
    let in_force = |key| core_setting::value_in_force(view, &facts.tables.keys, key, &at).map(|v| v.value).unwrap_or(Value::Absent);
    let (person, delegate) = (in_force(&core_decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS), in_force(&core_decls::grant::keys::DELEGATE_ENDS_AFTER_MS));
    let kind = core_grant::access::end_at_give(g.kind, &g.holder, &person, &delegate, cx.at);
    let giver = cx.actor.person_id().map(PersonId).filter(|p| !core_grant::is_owner(*p, &facts.folded.grant, &facts.folded.people));
    let cap = giver.and_then(|p| facts.folded.grant.standing_of(&Holder::person(p)).iter().filter_map(|g| g.kind.ends()).filter(|end| *end > cx.at).min());
    Ok(cap_default_kind(kind, cap, left_to_the_vault))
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
    grant_act(cx, view, facts, act_kinds::TAKE_BACK, core_grant::fold::payload(&t), &reach)
}

/// A Grant given at a place beyond the caller's reach is not shown: the list is the one a vault without it gives
/// (`WithinReach`, by the reach the Grant was given at). The ends are read from that list alone.
fn show(cx: &ActContext, view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let reach = crate::core_body::within_reach(cx, view, facts, powers::READ);
    let within = facts.folded.grant.all().filter(|(g, _)| reach.covers_reach(&g.reach));
    let grants: Vec<_> = within.map(|(g, s)| (g.clone(), s)).collect();
    let ended = grants.iter().filter(|(_, s)| *s == GrantState::Ended);
    let ends = ended.filter_map(|(g, _)| end_seen(view, facts, g.id)).collect();
    let openings = grant_openings::shown(view, facts, &grants);
    let shown = Shown { grants, ends, openings };
    Ok(CoreAnswer { output: output(&shown), batch: Batch::new(), acts: Vec::new() })
}

/// How one shown Grant ended: Grant's cause, and the moment and the person of the act that ended
/// it, read from that act as the log holds it. No such act here (one machine with no root, or an
/// act this log lacks): no moment and nobody. Never a stand-in: not an Owner, not the giver.
fn end_seen(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    grant: core_grant::GrantId,
) -> Option<GrantEndSeen> {
    let ended = facts.folded.grant.end_of(&grant)?;
    let act = ended.by.and_then(|by| core_vault::log::act(view, &by));
    let ended_at = act.as_ref().map(|a| a.body.at);
    // A lapse is the core's own upkeep, signed by the key of the machine that saw the end pass:
    // a Grant that ran out by its own end was taken by nobody.
    let taken = act.filter(|_| ended.cause != core_grant::EndCause::RanOut);
    let ended_by = taken.and_then(|a| signer_person(&facts.folded.people, &a.body));
    Some(GrantEndSeen { grant, cause: ended.cause, ended_at, ended_by })
}

/// The person an act's signer speaks for, as People holds the key, when the act names no other
/// actor (People's first rule of `whom_signer_proves`). A key that speaks for nobody: `None`.
fn signer_person(people: &core_people::PeoplePart, act: &core_vault::ActBody) -> Option<PersonId> {
    let person = people.person_of_key(&act.signer)?;
    act.actor.is_none_or(|actor| actor == person.0).then_some(person)
}

/// `grant.resume`: resumes another holder's paused Grant of an app or agent (S19): the Grant's last use is now,
/// so it is counted unused from here. It ends, widens, revives, and gives nothing; anyone without an active
/// Owner opening (`grant.owner_open.resume`) is refused, and no caller may resume its own Grant.
fn resume(cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let grant: core_grant::GrantId = args(&RESUME, input)?;
    let _ = person_of(cx)?;
    if !facts.owner_access().is_open() {
        return Err(facts.deny_opening(Refusal::new(
            core_people::words::NOT_AN_OWNER_KEY,
            "a paused Grant is resumed by an Owner",
        )));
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

/// The Grant a test or a host finds again by holder (the newest standing one).
#[cfg(test)]
pub(crate) fn standing_id(facts_grant: &core_grant::GrantPart, holder: &Holder) -> Option<core_grant::GrantId> {
    facts_grant.standing_of(holder).last().map(|g| g.id)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn member_give(holder: Holder) -> RoleArgs {
        RoleArgs { holder, role: core_decls::grant::roles::MEMBER, reach: Reach::Vault }
    }

    /// On one machine with no root the give of an agent's Grant writes its last
    /// use at the give, so an agent's Grant never used is paused counted from its give, as with a root.
    #[test]
    fn with_no_root_the_give_of_an_agents_grant_writes_its_last_use() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("ava"), core_people::PersonKind::Agent);
        let given_at = bed.cx(person("ann"), "give").at;
        let a = bed.run(&verb("grant.give_role"), person("ann"), "give", &member_give(Holder::person(person("ava")))).expect("the give");
        bed.apply(a.batch);
        let id = core_grant::GrantId::of(&[&super::super::act_id(&bed.cx(person("ann"), "give")).to_stored()]);
        assert_eq!(core_grant::access::last_use_of(&bed.store.snapshot(), &id), Some(given_at));
    }

    #[test]
    fn with_no_root_a_role_lands_as_rows_by_grants_rule() {
        let mut bed = Bed::with_owner("ann");
        let bob = Holder::person(person("bob"));
        bed.folded.people.admit(person("bob"), core_people::PersonKind::Human);
        let a = bed.run(&verb("grant.give_role"), person("ann"), "give", &member_give(bob)).expect("the give");
        assert!(a.acts.is_empty());
        bed.apply(a.batch);
        let (part, unreadable) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        assert!(unreadable.is_empty());
        let g = part.standing_of(&bob);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].role, Some(core_decls::grant::roles::MEMBER));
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
        bed.folded.grant = part;
        assert!(!core_grant::would_leave_no_owner(person("ann"), &bed.folded.grant, &bed.folded.people));
    }

    #[test]
    fn a_take_back_of_the_last_owners_grant_is_refused_by_grants_rule() {
        let bed = Bed::with_owner("ann");
        let ann = Holder::person(person("ann"));
        let grant = standing_id(&bed.folded.grant, &ann).expect("ann's Owner Grant");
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

    /// A read door of the core (gate G1, the twin vaults): a Grant given at a place beyond the caller's reach is not
    /// shown, and the answer is, byte for byte, the one of a vault in which it was never given. Within reach it is
    /// shown: at its own place, and from anywhere to the Owner, whose Grant reaches the whole vault.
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
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0;
        assert_eq!(show(&bed, "cat", elsewhere), never_given, "out of reach equals never given");
        assert_ne!(show(&bed, "cat", hidden), never_given, "at the Grant's own place it is shown");
        assert_ne!(show(&bed, "ann", elsewhere), owner_before, "the Owner's Grant reaches it from anywhere");
    }

    #[test]
    fn kind_at_give_resolves_proposal_default_end_and_caps_for_non_owner() {
        let mut bed = Bed::with_owner("ann");
        let ada = person("ada");
        let scout = person("scout");
        bed.folded.people.admit(ada, core_people::PersonKind::Human);
        bed.folded.people.admit(scout, core_people::PersonKind::Agent);

        // Give ada an ending Ordinary grant so her default-end Proposal give must cap at her end.
        let cap = Moment(bed.cx(person("ann"), "cap").at.0 + 5_000);
        let to_ada = Give::new(
            Holder::person(ada),
            None,
            BTreeSet::from([powers::GIVE, powers::WORK]),
            Reach::Vault,
            GrantKind::OrdinaryEnding { end: EndChoice::At(cap) },
        );
        let a = bed.run(&verb("grant.give"), person("ann"), "give-ada", &to_ada).expect("give ada");
        bed.apply(a.batch);
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0;

        let prop_default = Give::new(
            Holder::person(scout),
            None,
            BTreeSet::from([powers::WORK]),
            Reach::Vault,
            GrantKind::Proposal { end: EndChoice::Default },
        );
        // With no person_access_ends_after_ms, Proposal { Default } resolves to Proposal { Never }.
        let owner_cx = bed.cx(person("ann"), "p-owner");
        let resolved_owner =
            kind_at_give(&owner_cx, &bed.store.snapshot(), &bed.facts(), &prop_default)
                .expect("owner kind");
        assert_eq!(resolved_owner, GrantKind::Proposal { end: EndChoice::Never });

        // Non-owner giver with an ending Grant caps Proposal { Default } at her own end.
        let ada_cx = bed.cx(ada, "p-ada");
        let resolved_ada =
            kind_at_give(&ada_cx, &bed.store.snapshot(), &bed.facts(), &prop_default)
                .expect("ada kind");
        assert_eq!(resolved_ada, GrantKind::Proposal { end: EndChoice::At(cap) });
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("grant.nothing"));
    w.form::<Give>(Name::new("grant.give"));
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
