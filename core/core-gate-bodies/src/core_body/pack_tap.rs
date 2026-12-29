//! The pack tap: one act per pack names its agents, on a permissions screen that lists each agent with its
//! definition to open. A declaration names the agents its pack brings
//! (`core_pack_api::AgentBrought`); the act that installs or upgrades it names its hash, so the installer's one act
//! names every agent by its digest and with its Grant. Two verbs:
//!
//! - [`AGENTS_BROUGHT`], a read: the permissions screen of a declaration, before its install or upgrade is signed;
//! - [`ADMIT_AGENT`], the pack's body's nested admission of one agent the declaration IN FORCE brings, with the same
//!   digest and exactly its declared Grant, once. The Gate signs the admission and the give with the key of the person
//!   whose install act named it (`call::hands`, `Step::AdmitAgent`), never with a key of the pack's.
//!
//! It can NOT: admit an agent another pack brings, one the declaration in force does not name, one whose definition
//! changed, give it a power its declaration does not declare, or sign any other act for a body: a body's nested
//! `people.invite`, `people.accept` or `grant.give` still ends in `gate.no_key_here`.

use super::super::part_a::{args, frame_args, read_answer};
use crate::types::{ActDraft, CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_checkin::classes;
use core_decls::grant::powers;
use core_pack_api::declaration::{InstallImpact, InstallPreview, InstallScreen, PackageRow};
use core_pack_api::{
    ADMIT_AGENT, ADMIT_AGENT_OF_ACT, AGENTS_BROUGHT, ActContext, AdmitAgentArgs, AdmitOfActArgs,
    AgentOnScreen, Declaration, PlaceFrom, Undo, VerbDecl,
};
use core_people::PersonId;
use core_rows::store::{Batch, View};

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![CoreVerb { decl: agents_brought_decl(), run: agents_brought }, CoreVerb { decl: admit_agent_decl(), run: admit_agent }, CoreVerb { decl: admit_of_act_decl(), run: admit_agent }]
}

fn agents_brought_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, place: PlaceFrom::Call, ..VerbDecl::read(AGENTS_BROUGHT, Name::new("pack.declaration_bytes"), Name::new("pack.agents_on_screen")) }
}

/// Admitting an agent adds a person and gives a Grant: judged under `people.invite`, of the class of an admission.
fn admit_agent_decl() -> VerbDecl {
    let reaches = [super::effects::ROSTER, super::effects::GRANTS];
    VerbDecl {
        power: powers::INVITE,
        ..VerbDecl::write(ADMIT_AGENT, Name::new("pack.admit_agent_args"), Name::new("people.person"), classes::MEMBER_ADD, Undo::ByVerb { verb: super::people::PUT_OUT }, &reaches)
    }
}

/// Need ADEF-NEW-6: the admission of one agent inside a person's own act, judged as the tap's is, under `people.invite`.
fn admit_of_act_decl() -> VerbDecl {
    VerbDecl { name: ADMIT_AGENT_OF_ACT, input: Name::new("pack.admit_of_act_args"), ..admit_agent_decl() }
}

/// The permissions screen: each agent the declaration brings, with its digest, its powers and its definition to
/// open, and whether the declaration of that pack in force named it already with the same digest and no fewer powers.
fn agents_brought(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let bytes = frame_args(&agents_brought_decl(), cx, input)?;
    if let Ok(preview) = core_rows::form::decode::<InstallPreview>(&bytes) {
        let decl = Declaration::decode(&preview.declaration)?;
        return Ok(read_answer(&install_screen(
            cx, view, facts, &decl, &preview,
        )?));
    }
    let decl = Declaration::decode(&bytes)?;
    if decl.overrides().next().is_some() {
        let preview = InstallPreview {
            declaration: bytes,
            package: None,
            rollback: None,
            receipt_requested: true,
        };
        return Ok(read_answer(&install_screen(
            cx, view, facts, &decl, &preview,
        )?));
    }
    Ok(read_answer(&agents(view, &decl)))
}

fn agents(view: &dyn View, decl: &Declaration) -> Vec<AgentOnScreen> {
    let in_force = in_force(view, &decl.name).ok();
    let screen: Vec<AgentOnScreen> = decl
        .agents
        .iter()
        .map(|a| AgentOnScreen {
            name: a.name.clone(),
            label: a.label.clone(),
            digest: a.digest(),
            powers: a.grant.powers.iter().cloned().collect(),
            definition: a.definition.clone(),
            tapped_before: in_force.as_ref().is_some_and(|(d, _)| core_pack::agent_tapped_in(d, a)),
        })
        .collect();
    screen
}

pub(crate) fn stale_install() -> Refusal {
    Refusal::new(
        core_gate_read::words::STALE,
        "the install needs a fresh preview: check the exact pin, authority and Setting diff",
    )
}

/// This is also run at acceptance and again on resume; a supplied card is never a source of writes.
pub(crate) fn install_screen(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &Declaration,
    preview: &InstallPreview,
) -> Result<InstallScreen, Refusal> {
    if facts.called_by.is_some() || cx.actor != cx.for_whom || cx.actor.person_id().is_none() {
        return Err(Refusal::new(
            super::super::part_a::words::ADMISSION_NOT_OWN_ACT,
            "only a person's own act can consent to an install",
        ));
    }
    if preview.rollback.is_none() {
        core_pack::check_install(facts.tables, decl)?;
    }
    let pin = decl.pin();
    let installed = core_pack::read_row(view, &decl.name)?;
    if preview.rollback.is_some()
        && !installed.as_ref().is_some_and(|(_, row)| {
            row.pin_in_force().as_ref() == Some(&pin) && row.declaration(&pin.hash).is_ok()
        })
    {
        return Err(stale_install());
    }
    let (resolved, ref_version, package_version) = if let Some(key) = &preview.package {
        let shown = |key| {
            view.get(key)
                .filter(|row| {
                    row.place.is_inside(&cx.place)
                        && facts.tables.kinds.get(&row.kind).is_some_and(|kind| {
                            core_memory::plain_row_shown_to(view, kind, key, row, [&cx.scope])
                        })
                })
                .ok_or_else(stale_install)
        };
        let row = shown(key)?;
        let package: PackageRow = row.read_in_form().map_err(|_| stale_install())?;
        let resolved = package.resolved.ok_or_else(stale_install)?;
        let reference = shown(&resolved.reference)?;
        if reference.stamp != row.stamp
            || resolved.member_hash != pin.hash
            || !key.key.ends_with(resolved.content_hash.as_bytes())
        {
            return Err(stale_install());
        }
        (
            Some(resolved),
            Some(reference.version()),
            Some(row.version()),
        )
    } else {
        (None, None, None)
    };
    let settings =
        super::super::part_a::setting::install_diff(cx, view, facts, decl, preview.rollback)?;
    let impact = InstallImpact {
        pin,
        installed: installed.map(|(row, _)| row.version()),
        actor: cx.actor,
        place: cx.place,
        package: preview.package.clone(),
        resolved,
        ref_version,
        package_version,
        replaces: decl.replaces.clone(),
        switches_off: decl.switches_off.clone(),
        settings,
        grant: decl.grant_asked.clone(),
        visibility: decl
            .verbs
            .iter()
            .map(|v| (v.name.clone(), v.shows_to))
            .collect(),
        spend: decl
            .verbs
            .iter()
            .filter_map(|v| Some((v.name.clone(), v.money.clone()?)))
            .collect(),
        effects: decl
            .verbs
            .iter()
            .map(|v| (v.name.clone(), v.effects.clone()))
            .collect(),
        rollback: preview.rollback,
        receipt_requested: preview.receipt_requested,
    };
    Ok(InstallScreen {
        agents: agents(view, decl),
        impact: Some(impact),
    })
}

/// Never run: the admission is signed with the key of the person whose act named the agent, which only the Gate's
/// step holds (`call::hands`, `Step::AdmitAgent`).
fn admit_agent(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(Refusal::new(super::words::BODY_NEEDS_SIGNED_ACT, "the admission is signed by the person whose install act named the agent; the Gate's step runs it"))
}

/// The declaration in force of `pack`, with the person whose act installed that hash by their own hand (no pack's body
/// made the call): a nested install names no agent.
fn in_force(view: &dyn View, pack: &Name) -> Result<(Declaration, Option<PersonId>), Refusal> {
    let not = || Refusal::new(core_pack::words::NOT_INSTALLED, format!("{pack} has no declaration in force"));
    let (_, row) = core_pack::read_row(view, pack)?.ok_or_else(not)?;
    let pin = row.pin_in_force().filter(|_| row.state == core_pack::PackState::Active).ok_or_else(not)?;
    let installer = row.gives.get(&pin.hash).filter(|g| g.by_own_hand).and_then(|g| g.installer.person_id()).map(PersonId);
    Ok((row.declaration(&pin.hash)?, installer))
}

/// What the Gate's step signs and commits for one admission: the agent, its row and Grant's give, the two drafts
/// (the admission, the give) and the person whose key signs them.
pub struct TappedAdmission {
    pub person: PersonId,
    pub batch: Batch,
    pub acts: Vec<ActDraft>,
    pub signer: PersonId,
}

/// The Gate's check of a body's admission against the act that named the agent: the call comes from the body of
/// the pack that brings it, the declaration of that pack in force names it with this digest, and its installer is a
/// person of the vault. Its id is made of the pack, the agent's name and the digest, so each agent is admitted once.
/// The Grant given is exactly the declared one, at the vault. A rooted vault only: with no root
/// a body's nested `people.invite`, `people.accept` and `grant.give` need no key.
pub fn tapped_admission(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<TappedAdmission, Refusal> {
    super::needs_root(&ADMIT_AGENT, facts)?;
    let a: AdmitAgentArgs = args(&admit_agent_decl(), cx, input)?;
    let not_tapped = |why: String| Refusal::new(core_pack::words::AGENT_NOT_TAPPED, why);
    let pack = facts.called_by.ok_or_else(|| not_tapped(format!("{ADMIT_AGENT} is called by the body of the pack that brings the agent")))?;
    let (decl, installer) = in_force(view, pack)?;
    let agent = decl.agents.iter().find(|b| b.name == a.agent).ok_or_else(|| not_tapped(format!("the declaration of {pack} in force brings no agent {}", a.agent)))?;
    if agent.digest() != a.digest {
        return Err(not_tapped(format!("the definition of {} is not the one the install act named (another digest)", a.agent)));
    }
    let signer = installer.ok_or_else(|| not_tapped(format!("no install act of a person's own hand named the agents of {pack}")))?;
    let seed: [&[u8]; 3] = [pack.as_str().as_bytes(), a.agent.as_str().as_bytes(), &a.digest.0];
    let standing = PersonId::of(&seed);
    if facts.folded.people.standing(&standing).is_some() {
        return narrowed_to_the_declaration(facts, standing, &agent.grant.powers, signer).ok_or_else(|| Refusal::new(core_pack::words::AGENT_ADMITTED_ALREADY, format!("{} with this definition was admitted already, within the powers its declaration in force gives", a.agent)));
    }
    let admitted = core_people::invitation::admit_brought(&facts.folded.people, signer, &agent.label, &seed, cx.place, true)?;
    let acts = admitted.admission.into_iter().map(super::act).chain([give(admitted.person, agent.grant.powers.clone())]).collect();
    Ok(TappedAdmission { person: admitted.person, batch: admitted.batch, acts, signer })
}

/// Need ADEF-NEW-6: the Gate's check of a body's admission of ONE agent inside a person's own act (`ADMIT_AGENT_OF_ACT`),
/// signed, as the core's invite is, with the key of that person (`signer`). The call comes from the body of a pack
/// (`CoreFacts::called_by`) inside an act whose proved actor is a person and which is not the pack's own act; the
/// person may add an agent member at the act's place today (`people.invite`); the agent is named under the pack's
/// own name; every power of its Grant is one the person holds at the vault, where it is given. Its id is made of the
/// pack, the agent's name and the digest, so each version's agent is admitted once.
/// It can NOT give a power past the caller's, admit for a job, an entry that hears or a hook, or sign any other act.
pub fn act_admission(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<TappedAdmission, Refusal> {
    super::needs_root(&ADMIT_AGENT_OF_ACT, facts)?;
    let a: AdmitOfActArgs = args(&admit_of_act_decl(), cx, input)?;
    let not_tapped = |why: String| Refusal::new(core_pack::words::AGENT_NOT_TAPPED, why);
    let pack = facts.called_by.ok_or_else(|| not_tapped(format!("{ADMIT_AGENT_OF_ACT} is called by the body of the pack that makes the agent")))?;
    let signer = super::person_of(cx).ok().filter(|_| !cx.is_own_act_of(pack)).ok_or_else(|| not_tapped(format!("{ADMIT_AGENT_OF_ACT} runs inside a person's own act, not in an act {pack} started itself")))?;
    if !a.agent.is_under(pack) {
        return Err(not_tapped(format!("the agent {} is not named under the pack's own name {pack}", a.agent)));
    }
    if !crate::core_body::within_reach(cx, view, facts, powers::INVITE).covers(&cx.place) {
        return Err(Refusal::new(crate::core_body::part_a::words::OUTSIDE_THE_PLACE, format!("the caller may not add an agent member here ({}): the admission is never stronger than the core's invite", powers::INVITE)));
    }
    if let Some(power) = a.grant.powers.iter().find(|power| !crate::core_body::within_reach(cx, view, facts, (*power).clone()).covers_reach(&core_grant::Reach::Vault)) {
        return Err(Refusal::new(crate::core_body::part_a::words::OUTSIDE_THE_PLACE, format!("the agent's Grant names {power}, which the caller does not hold at the vault: it is given no power past the caller's")));
    }
    let seed: [&[u8]; 3] = [pack.as_str().as_bytes(), a.agent.as_str().as_bytes(), &a.digest.0];
    if facts.folded.people.standing(&PersonId::of(&seed)).is_some() {
        return Err(Refusal::new(core_pack::words::AGENT_ADMITTED_ALREADY, format!("{} with this digest was admitted already", a.agent)));
    }
    let admitted = core_people::invitation::admit_brought(&facts.folded.people, signer, &a.label, &seed, cx.place, true)?;
    // B3 (good defaults, 28 Dec 2026): an agent made from a definition is a resident agent, and `delegate` is the
    // engine's role for one (the agent toolkit of the packs' presets: Code Mode, the board, folds, notes, recall).
    // It joins the bound's own Grant at the admission's place, given only where the caller may give a role there
    // (`grant.give_role`'s power), so the admission is never stronger than the caller's own `grant.give_role`.
    let may_give_role = crate::core_body::within_reach(cx, view, facts, powers::ASSIGN_ROLE).covers(&cx.place);
    let role = may_give_role.then(|| delegate_role_at(admitted.person, cx.place));
    let acts = admitted.admission.into_iter().map(super::act).chain([give(admitted.person, a.grant.powers)]).chain(role).collect();
    Ok(TappedAdmission { person: admitted.person, batch: admitted.batch, acts, signer })
}

/// The role Grant an agent admitted inside a person's own act holds beside its bound (B3): `delegate`, at the
/// admission's place, with no powers of its own (the role table's row and the packs' presets give them), ordinary.
pub fn delegate_role_at(person: PersonId, place: core_rows::scope::Place) -> ActDraft {
    let give = core_grant::fold::Give::new(
        core_decls::grant::Holder::person(person),
        Some(core_decls::grant::roles::DELEGATE),
        std::collections::BTreeSet::new(),
        core_grant::Reach::At(place),
        core_grant::GrantKind::Ordinary,
    );
    ActDraft { kind: core_grant::act_kinds::GIVE, payload: core_grant::fold::payload(&give) }
}

/// The Grant the tap gives an admitted agent: `powers`, at the whole vault, with no role, of the ordinary kind.
fn give(person: PersonId, powers: std::collections::BTreeSet<Name>) -> ActDraft {
    let give = core_grant::fold::Give::new(core_decls::grant::Holder::person(person), None, powers, core_grant::Reach::Vault, core_grant::GrantKind::Ordinary);
    ActDraft { kind: core_grant::act_kinds::GIVE, payload: core_grant::fold::payload(&give) }
}

/// An agent admitted earlier (the same pack, name and definition) that is in and holds a standing Grant giving MORE
/// than the declaration in force declares (a narrowing upgrade or replace, or the pack removed and installed again
/// with fewer powers): each such Grant is taken back, in the one step the installer signs, so the agent holds no
/// power the screen did not show. What is given again reads what the agent holds now: only the declared powers it
/// held in the Grants taken back, and nothing where a Grant within the declaration still stands, so an Owner's own
/// narrowing stands (a declared power the agent held only in a wider Grant is then lost: narrower, never wider).
/// Only a Grant of the admission's own form is taken back: at the whole vault, with no role, of the ordinary kind.
/// `None` where nothing is to be narrowed (each such Grant is within the declared powers) or the agent is out.
/// It can NOT take back a Grant of anyone but that agent, a Grant given at a place or with a role, nor widen one:
/// the give, when there is one, holds only declared powers the agent held in the Grants taken back.
// CHOICE[pack-tap-narrow]: a Grant the Owner gave the agent by hand in the admission's own form (vault, no role, ordinary) is taken back too; the agent's id names the pack's definition, and the screen the Owner tapped shows its powers.
fn narrowed_to_the_declaration(facts: &CoreFacts<'_>, agent: PersonId, declared: &std::collections::BTreeSet<Name>, signer: PersonId) -> Option<TappedAdmission> {
    let holder = core_decls::grant::Holder::person(agent);
    let admissions_form = |grant: &core_grant::Grant| grant.reach == core_grant::Reach::Vault && grant.role.is_none() && grant.kind == core_grant::GrantKind::Ordinary;
    let (wider, within): (Vec<_>, Vec<_>) = facts.folded.grant.standing_of(&holder).into_iter().filter(|grant| admissions_form(grant)).partition(|grant| !grant.powers.is_subset(declared));
    if wider.is_empty() || !facts.folded.people.is_in(&agent) {
        return None;
    }
    let again: std::collections::BTreeSet<Name> = match within.is_empty() {
        true => wider.iter().flat_map(|grant| grant.powers.intersection(declared).cloned()).collect(),
        false => Default::default(),
    };
    let take_back = |grant| ActDraft { kind: core_grant::act_kinds::TAKE_BACK, payload: core_grant::fold::payload(&core_grant::fold::TakeBack { grant }) };
    let acts = wider.iter().map(|grant| take_back(grant.id)).chain((!again.is_empty()).then(|| give(agent, again))).collect();
    Some(TappedAdmission { person: agent, batch: Batch::new(), acts, signer })
}

#[cfg(test)]
#[path = "pack_tap_tests.rs"]
mod tests;

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    // A declaration's canonical bytes (`Declaration::decode`), taken as they come.
    w.bytes(Name::new("pack.declaration_bytes"));
    w.form::<InstallScreen>(Name::new("pack.agents_on_screen"));
    w.form::<AdmitAgentArgs>(Name::new("pack.admit_agent_args"));
    w.form::<AdmitOfActArgs>(Name::new("pack.admit_of_act_args"));
    // The admit's output `people.person` is People's form, listed in People's file.
}
