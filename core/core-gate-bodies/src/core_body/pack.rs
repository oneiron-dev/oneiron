//! Pack's verbs (DESIGN.md 4.5; step 3, 1.16; "What a bare node can do", item 10): install a pack,
//! replace a candidate, upgrade, lift a hold, switch off, switch on, remove while keeping the
//! declaration that explains the rows it leaves behind; and tell an agent what this vault knows and
//! what it can call (the catalogue with each pack's state, and every verb in force with its owner).
//!
//! Pack declares its seven install verbs itself (`core_pack::declaration_part()`); here they get
//! bodies under that same declaration and are not declared again. The two reads are part A's.
//! A body checks an install against the tables in force (`core_pack::check_install`) and calls the
//! catalogue's move; the Gate joins the pack's jobs, and builds the table of verbs again from the
//! marker the move owes (`pack.rebuild_verb_table`).
//!
//! Two verbs of this file are the core's own beside Pack's seven: [`RECORD_VERDICT`], the verdict
//! of the core's test run on a candidate (or on an upgrade beside the pin), recorded by a holder
//! of its power (PK-2: "installed code waits as a candidate for its test"); and [`GIVE_GRANT`], the
//! pack's own Grant for its jobs and hooks, exactly the powers its declaration asks
//! (`grant_asked`), given at install or later, shown by `grant.show` and taken back by
//! `grant.take_back` like any other (DESIGN.md 4.3 item 13).
//!
//! The two listings, called through `call`, are handed the table of verbs and the bodies this
//! machine has by the Gate's step (`call/hands.rs`, `Hands::VerbTable`): [`verbs_here`] and
//! [`listing_here`].

use super::{answer, args, frame_args, read_answer};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_decls::grant::powers;
use core_pack::verbs as pv;
use core_pack_api::{ActContext, Declaration, Pin, PlaceFrom, VerbDecl};
use core_pack::{BodyHere, CatalogueRow, Here, PackState, Verdict, Widening};
use core_base::register::{Name, Refusal};
use core_rows::store::{Batch, RowKey, View, Want};
use serde::{Deserialize, Serialize};

pub const LIST_CATALOGUE: Name = Name::new("pack.list_catalogue");
pub const LIST_VERBS: Name = Name::new("pack.list_verbs");
/// The verdict of the core's test run on a pack's candidate.
pub const RECORD_VERDICT: Name = Name::new("pack.record_verdict");
/// The pack's own Grant: the powers its declaration asks.
pub const GIVE_GRANT: Name = Name::new("pack.give_grant");

const F_NOTHING: Name = Name::new("pack.nothing");
const F_CATALOGUE: Name = Name::new("pack.catalogue_listing");
const F_VERBS: Name = Name::new("pack.verb_listing");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb { decl: pack_verb(&pv::INSTALL), run: install },
        CoreVerb { decl: pack_verb(&pv::REPLACE), run: replace },
        CoreVerb { decl: pack_verb(&pv::UPGRADE), run: upgrade },
        CoreVerb { decl: pack_verb(&pv::LIFT_HOLD), run: lift_hold },
        CoreVerb { decl: pack_verb(&pv::SWITCH_OFF), run: switch_off },
        CoreVerb { decl: pack_verb(&pv::SWITCH_ON), run: switch_on },
        CoreVerb { decl: pack_verb(&pv::REMOVE), run: remove },
        CoreVerb { decl: list_catalogue_decl(), run: list_catalogue },
        CoreVerb { decl: list_verbs_decl(), run: list_verbs },
        CoreVerb { decl: record_verdict_decl(), run: record_verdict },
        CoreVerb { decl: give_grant_decl(), run: give_grant },
    ]
}

/// Recording a verdict moves the catalogue as an install does; a passing verdict makes the
/// candidate active, which a switch-off undoes.
// TRIAL[gate-ja-5]: the design has the core's test run give the verdict (step 3, 1.16 "test passes / test fails") and no notion runs a pack's tests; built: a verb by which a holder of its power records the verdict of a run made outside the core (gate-j2-12).
fn record_verdict_decl() -> VerbDecl {
    VerbDecl::write(
        RECORD_VERDICT,
        Name::new("pack.verdict_args"),
        Name::new("pack.catalogue_row"),
        core_checkin::classes::REVERSIBLE_WORK,
        core_pack_api::Undo::ByVerb { verb: pv::SWITCH_OFF },
        &[core_pack::EFFECT_CATALOGUE],
    )
}

/// Giving a pack its Grant widens what it may do: judged like `grant.give`, under its power.
// TRIAL[gate-ja-6]: the contract says "given at install or later" without a move for "later"; built: the commit that brings the pack into force gives what the one who made the move may give (`give_in_force`, card T13), and this verb gives later, by a holder of `grant.give`; the Grant is an ordinary Grant held by the pack (`judge::pack_holder`), so `grant.show` shows it and `grant.take_back` takes it back.
fn give_grant_decl() -> VerbDecl {
    let effects = [crate::core_body::part_b::effects::GRANTS, core_checkin::effects::WORLD_WIDENING];
    VerbDecl {
        power: powers::GIVE,
        losses: vec![core_decls::setting::Loss::SecretLeaving],
        ..VerbDecl::write(
            GIVE_GRANT,
            Name::new("pack.grant_args"),
            Name::new("pack.nothing"),
            core_checkin::classes::WIDEN_OTHERS_GRANT,
            core_pack_api::Undo::ByVerb { verb: crate::core_body::part_b::grant::TAKE_BACK },
            &effects,
        )
    }
}

/// `pack.record_verdict`: the pack and whether its test run passed. The verdict names the hash of
/// the candidate it judged (the catalogue's candidate, or the upgrade beside the pin).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictArgs {
    pub pack: Name,
    pub hash: core_pack_api::ContentHash,
    pub passed: bool,
}

/// `pack.give_grant`: the pack and where its Grant reaches. The powers are the declaration's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackGrantArgs {
    pub pack: Name,
    pub reach: core_grant::Reach,
}

fn record_verdict(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&RECORD_VERDICT, cx, view, input, facts)
}

/// The powers the pack's declaration in force asks, given to the pack as one ordinary Grant.
fn give_grant(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: PackGrantArgs = args(&give_grant_decl(), cx, input)?;
    let (rows, _) = core_pack::read_catalogue(view);
    let row = rows.into_iter().find(|r| r.name() == &a.pack).ok_or_else(|| Refusal::new(core_pack::words::NOT_INSTALLED, format!("{} is not installed", a.pack)))?;
    let pin = row.pin_in_force().ok_or_else(|| Refusal::new(core_pack::words::NOT_INSTALLED, format!("{} has no declaration in force", a.pack)))?;
    let decl = row.declaration(&pin.hash)?;
    if decl.grant_asked.powers.is_empty() {
        return Err(Refusal::new(core_grant::words::MISSING_POWER, format!("{} asks for no power", a.pack)));
    }
    let give = core_grant::fold::Give {
        holder: crate::judge::pack_holder(&a.pack),
        role: None,
        powers: decl.grant_asked.powers.clone(),
        reach: a.reach.clone(),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    let payload = core_grant::fold::payload(&give);
    crate::core_body::part_b::grant::grant_act(cx, view, facts, core_grant::act_kinds::GIVE, payload, &a.reach)
}

/// The declaration Pack gives one of its seven install verbs.
fn pack_verb(name: &Name) -> VerbDecl {
    core_pack::declaration_part()
        .verbs
        .into_iter()
        .find(|v| &v.name == name)
        .expect("Pack's part of the core's declaration declares its seven install verbs")
}

fn list_catalogue_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, place: PlaceFrom::Call, ..VerbDecl::read(LIST_CATALOGUE, F_NOTHING, F_CATALOGUE) }
}
// TRIAL[verbs-a-23]: the brief names this read `core.verbs.list`; `core` is no notion's prefix and the checks refuse it (`pack.not_under_own_name`), so it is Pack's, the owner of the tables of declarations.
fn list_verbs_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(LIST_VERBS, F_NOTHING, F_VERBS) }
}

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// What an install verb answers: the catalogue row after the move (none once a candidate's row is
/// gone), and for an upgrade what the new version wants that the old did not (the Gate opens the
/// ask with it when it is not empty: PK-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueAnswer {
    pub row: Option<CatalogueRow>,
    pub widening: Option<Widening>,
    /// The powers the pack asks for itself that the commit bringing it into force did not give (the
    /// one who made the move may not give them): the Gate opens ONE ask for them, never a silent give.
    pub give_asked: Vec<Name>,
    /// The ports a removal halts (PK7): the Gate closes their routes in the removal's commit.
    pub halted: Vec<Name>,
}

impl CatalogueAnswer {
    fn of(row: Option<CatalogueRow>, widening: Option<Widening>) -> CatalogueAnswer {
        CatalogueAnswer { row, widening, give_asked: Vec::new(), halted: Vec::new() }
    }
}

/// Whether a pack is active on this machine (PK-4), as `core_pack::here` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyHereAnswer {
    Active,
    PassedOn,
    NoPinInForce,
    Candidate,
    Off,
    Removed,
}

impl From<Here> for BodyHereAnswer {
    fn from(h: Here) -> BodyHereAnswer {
        match h {
            Here::Active => BodyHereAnswer::Active,
            Here::PassedOn => BodyHereAnswer::PassedOn,
            Here::NoPinInForce => BodyHereAnswer::NoPinInForce,
            Here::Candidate => BodyHereAnswer::Candidate,
            Here::Off => BodyHereAnswer::Off,
            Here::Removed => BodyHereAnswer::Removed,
        }
    }
}

/// One pack of the catalogue, as an agent is told it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueEntry {
    pub name: Name,
    pub state: PackState,
    pub pin_in_force: Option<Pin>,
    pub upgrade: Option<Pin>,
    pub verdict: Option<Verdict>,
    /// `None`: the body of this verb is not told which bodies this machine has (TRIAL[verbs-a-18]).
    pub here: Option<BodyHereAnswer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueListing {
    pub packs: Vec<CatalogueEntry>,
    /// Catalogue rows that cannot be read: named, never read as absent.
    pub unreadable: Vec<RowKey>,
}

/// One verb in force, with its owner and what the Gate reads off it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbListed {
    pub name: Name,
    pub owner: Name,
    pub input: Name,
    pub output: Name,
    pub writes: bool,
    pub power: Name,
    pub effects: Vec<Name>,
    pub holds_on_silence: bool,
}

/// The catalogue as an agent is told it. With the bodies this machine has, each pack says whether
/// its verbs run here (PK-4); without them, `here` is not known.
pub(crate) fn listing(view: &dyn View, bodies: Option<&[BodyHere]>) -> CatalogueListing {
    let (rows, unreadable) = core_pack::read_catalogue(view);
    let packs = rows
        .into_iter()
        .map(|row| CatalogueEntry {
            name: row.name().clone(),
            state: row.state,
            pin_in_force: row.pin_in_force(),
            upgrade: row.upgrade.as_ref().map(|u| u.pin.clone()),
            verdict: row.verdict,
            here: bodies.map(|b| core_pack::here(&row, b).into()),
        })
        .collect();
    CatalogueListing { packs, unreadable }
}

/// The catalogue row a move's batch writes for `pack`.
fn row_after(batch: &Batch, pack: &Name) -> Option<CatalogueRow> {
    let key = core_pack::row_key(pack);
    batch.wants.iter().find_map(|w| match w {
        Want::Put(d) if d.key == key => postcard::from_bytes(&d.body).ok(),
        _ => None,
    })
}

/// The declaration an install verb carries: its canonical bytes are the frame's arguments.
fn declaration(name: &Name, cx: &ActContext, input: &[u8]) -> Result<Declaration, Refusal> {
    Declaration::decode(&frame_args(&pack_verb(name), cx, input)?)
}

/// The declaration `batch` brings into force for `pack`, and whether the pack was in force before
/// under another pin (an accepted upgrade). None for a candidate, a pack switched off or on again
/// (it keeps its pin), a removal, and a move that changes nothing.
fn comes_into_force(view: &dyn View, pack: &Name, batch: &Batch) -> Result<Option<(Declaration, bool)>, Refusal> {
    let Some(after) = row_after(batch, pack) else { return Ok(None) };
    let before = core_pack::read_catalogue(view).0.into_iter().find(|r| r.name() == pack).filter(|r| matches!(r.state, PackState::Active | PackState::Off));
    let Some(pin) = after.pin_in_force().filter(|_| after.state == PackState::Active) else { return Ok(None) };
    if before.as_ref().and_then(|r| r.pin_in_force()).is_some_and(|was| was == pin) {
        return Ok(None);
    }
    Ok(Some((after.declaration(&pin.hash)?, before.is_some())))
}

/// Card T17: the first due rows of the jobs a declaration coming into force declares (Schedule's
/// `first_due_rows`), for the same commit, so the first tick after it runs them with no reopen. That
/// is an install with no code, a candidate's hold lifted, a passing verdict, and an accepted upgrade
/// that declares a new job. A job armed already (a pack removed and installed again, a job the old
/// pin had) is left as it is.
fn first_due_rows(view: &dyn View, facts: &CoreFacts<'_>, decl: &Declaration) -> Result<Batch, Refusal> {
    let jobs: Vec<_> = decl.jobs.iter().filter(|j| view.get(&core_schedule::DueKey::new(j.name.clone(), None).row_key()).is_none()).cloned().collect();
    // The cadence a job reads from a Setting: the value in force at the vault, or the default the
    // same declaration gives a key of its own (its row is written when the tables are built again).
    let mut in_force = core_schedule::InForce::new();
    for key in jobs.iter().flat_map(|j| j.keys()) {
        if facts.tables.keys.get(&key).is_some() {
            in_force.insert(key.clone(), core_setting::value_in_force(view, &facts.tables.keys, &key, &core_setting::ReadAt::vault())?.value);
        } else if let Some(own) = decl.keys.iter().find(|k| k.name == key) {
            in_force.insert(key, own.default.clone());
        }
    }
    let arming = core_schedule::Arming { now: facts.times.recording, place: crate::core_body::part_b::vault_place(), this_copy: facts.copy.storage, armed_by: None };
    let home = facts.folded.machine.home().is_none_or(|h| h.0 == facts.machine);
    core_schedule::first_due_rows(&jobs, &in_force, &arming, home)
}

/// Card T13: the commit that brings a pack into force for the first time gives it the part of the
/// Grant it asks for itself that the one who makes the move may give by `grant.give` at that moment
/// (DESIGN.md 4.3 item 13: "given at install or later"): they hold the power to give at the vault
/// and each power given. The rest is answered as `beyond`, for ONE ask; a power the pack holds
/// already is neither. A candidate is given nothing, so one that is refused or dropped keeps nothing.
// TRIAL[join-T13-give]: Grant's fold also asks that the giver may pass each power on and that no line maximum is wider; a body is handed no judgement of that, so such a give is still refused by the fold with its commit. The give is not bound to the content hash: a Grant names its holder, not a pin.
fn give_in_force(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, decl: &Declaration) -> Result<(CoreAnswer, Vec<Name>), Refusal> {
    let reach = core_grant::Reach::Vault;
    let (grant, people, table, chain) = (&facts.folded.grant, &facts.folded.people, crate::core_body::part_b::grant::role_table(cx), crate::core_body::part_b::chain_of(&reach));
    let holds = |holder: &core_decls::grant::Holder, power: &Name| core_grant::judge(holder, power, &reach, grant, &table, people, &chain, facts.times.authority).is_yes();
    let pack = crate::judge::pack_holder(&decl.name);
    let may_give = holds(&cx.actor, &powers::GIVE);
    let (given, beyond): (std::collections::BTreeSet<Name>, std::collections::BTreeSet<Name>) =
        decl.grant_asked.powers.iter().filter(|p| !holds(&pack, p)).cloned().partition(|p| may_give && holds(&cx.actor, p));
    let gives = match core_grant::fold::pack_give(pack.id, &given, reach.clone()) {
        Some(give) => crate::core_body::part_b::grant::grant_act(cx, view, facts, core_grant::act_kinds::GIVE, core_grant::fold::payload(&give), &reach)?,
        None => CoreAnswer::default(),
    };
    Ok((gives, beyond.into_iter().collect()))
}

/// What a move of the catalogue comes to once the declaration it brings into force is joined.
struct Moved {
    pack: Name,
    row: Option<CatalogueRow>,
    widening: Option<Widening>,
    batch: Batch,
    acts: Vec<crate::types::ActDraft>,
    give_asked: Vec<Name>,
    /// The commit gives the pack a Grant: an effect of its own, judged as a give (see [`reaches`]).
    gives: bool,
}

/// One of Pack's moves of the catalogue, with what the declaration it brings into force owes in the
/// same commit: the first due rows of its jobs, and at the first time the give of its own Grant.
fn moved(verb: &Name, cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<Moved, Refusal> {
    let (pack, row, widening, batch) = if *verb == pv::INSTALL {
        let decl = declaration(verb, cx, input)?;
        core_pack::check_install(facts.tables, &decl)?;
        let (row, batch) = core_pack::install(view, &decl, cx.place)?;
        (decl.name, Some(row), None, batch)
    } else if *verb == pv::UPGRADE {
        let decl = declaration(verb, cx, input)?;
        core_pack::check_install(facts.tables, &decl)?;
        let (widening, batch) = core_pack::upgrade(view, &decl, cx.place)?;
        (decl.name, None, Some(widening), batch)
    } else if *verb == RECORD_VERDICT {
        let a: VerdictArgs = args(&record_verdict_decl(), cx, input)?;
        let batch = core_pack::record_verdict(view, &a.pack, Verdict { hash: a.hash, passed: a.passed }, cx.place)?;
        (a.pack, None, None, batch)
    } else {
        let pack: Name = args(&pack_verb(verb), cx, input)?;
        let step = if *verb == pv::LIFT_HOLD { core_pack::lift_hold } else if *verb == pv::SWITCH_OFF { core_pack::switch_off } else { core_pack::switch_on };
        let batch = step(view, &pack, cx.place)?;
        (pack, None, None, batch)
    };
    let row = row.or_else(|| row_after(&batch, &pack));
    let mut out = Moved { pack, row, widening, batch, acts: Vec::new(), give_asked: Vec::new(), gives: false };
    let Some((decl, upgrade)) = comes_into_force(view, &out.pack, &out.batch)? else { return Ok(out) };
    out.batch = out.batch.and(first_due_rows(view, facts, &decl)?);
    if !upgrade {
        let (given, beyond) = give_in_force(cx, view, facts, &decl)?;
        out.gives = !(given.batch.is_empty() && given.acts.is_empty());
        out.batch = out.batch.and(given.batch);
        out.acts = given.acts;
        out.give_asked = beyond;
    }
    Ok(out)
}

/// The commit that accepts an upgrade (Pack's `accept_upgrade`: its test passed and, where it widens,
/// its ask is settled): the new pin in force and, in the same commit, the first due row of every job
/// the new declaration adds (card T17). The pack's Grant is not widened here: what the new version
/// wants more went by its ask.
// TRIAL[join-T17-upgrade]: no verb and no step of the Gate accepts an upgrade yet (`core_pack::accept_upgrade` has no caller); the step that settles the upgrade's ask calls this and commits the batch.
pub fn upgrade_accepted(view: &dyn View, facts: &CoreFacts<'_>, pack: &Name, ask_settled: bool, place: core_rows::scope::Place) -> Result<Batch, Refusal> {
    let batch = core_pack::accept_upgrade(view, pack, ask_settled, place)?;
    match comes_into_force(view, pack, &batch)? {
        Some((decl, _)) => Ok(batch.and(first_due_rows(view, facts, &decl)?)),
        None => Ok(batch),
    }
}

fn catalogue_move(verb: &Name, cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let m = moved(verb, cx, view, input, facts)?;
    let seen = CatalogueAnswer { give_asked: m.give_asked, ..CatalogueAnswer::of(m.row, m.widening) };
    Ok(CoreAnswer { acts: m.acts, ..answer(&seen, m.batch) })
}

/// What THIS move of the catalogue reaches beyond its verb's declared effects: the give of the
/// pack's own Grant, when the move brings the pack into force and gives one. It is the effect
/// `pack.give_grant` declares (Grant's rows, a widening of what another may do), so the Gate's
/// judgement judges it as a give. The Gate asks it through [`crate::core_body::reaches`].
pub(crate) fn reaches(verb: &Name, cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<std::collections::BTreeSet<Name>, Refusal> {
    Ok(match moved(verb, cx, view, input, facts)?.gives {
        true => give_grant_decl().effects.into_iter().collect(),
        false => Default::default(),
    })
}

/// The verbs whose move can bring a pack into force, and so can give.
pub(crate) const BRING_INTO_FORCE: [Name; 3] = [pv::INSTALL, pv::LIFT_HOLD, RECORD_VERDICT];

fn install(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::INSTALL, cx, view, input, facts)
}

fn replace(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let decl = declaration(&pv::REPLACE, cx, input)?;
    core_pack::check_install(facts.tables, &decl)?;
    let (row, batch) = core_pack::replace(view, &decl, cx.place)?;
    Ok(answer(&CatalogueAnswer::of(Some(row), None), batch))
}

fn upgrade(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::UPGRADE, cx, view, input, facts)
}

fn lift_hold(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::LIFT_HOLD, cx, view, input, facts)
}
fn switch_off(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::SWITCH_OFF, cx, view, input, facts)
}
fn switch_on(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::SWITCH_ON, cx, view, input, facts)
}

/// `pack.remove` (PK7): Pack's one removal, which says the ports it halts, and in the same commit
/// the end of every Grant the pack holds: a Grant taken back ends a reserved job, a running job and
/// an open socket, so nothing of a removed pack, or of a candidate that is dropped, runs on.
fn remove(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let pack: Name = args(&pack_verb(&pv::REMOVE), cx, input)?;
    let (found, row) = core_pack::read_row(view, &pack)?.ok_or_else(|| Refusal::new(core_pack::words::NOT_INSTALLED, format!("{pack} is not installed")))?;
    // The kinds the row still holds rows of, read in the act's view: Pack keeps a removed row for them.
    let live = core_pack::catalogue::live_held(view, &row)?;
    let core_pack::Removal { batch, halted } = core_pack::removal(&found, row, &live, cx.place)?;
    let mut out = answer(&CatalogueAnswer { halted, ..CatalogueAnswer::of(row_after(&batch, &pack), None) }, batch);
    for grant in facts.folded.grant.standing_of(&crate::judge::pack_holder(&pack)) {
        let end = core_grant::fold::payload(&core_grant::fold::TakeBack { grant: grant.id });
        let ended = crate::core_body::part_b::grant::grant_act(cx, view, facts, core_grant::act_kinds::TAKE_BACK, end, &grant.reach)?;
        out.batch = out.batch.and(ended.batch);
        out.acts.extend(ended.acts);
    }
    Ok(out)
}

/// The catalogue as an agent is told it on this machine: each pack says what it is here, by the
/// table of verbs (the core, always active, and every installed pack), else by Pack's own rule over
/// the bodies this machine has (PK-4).
pub fn listing_here(view: &dyn View, verbs: &crate::verbs::VerbTable, bodies: &[BodyHere]) -> CatalogueListing {
    let mut out = listing(view, Some(bodies));
    for entry in &mut out.packs {
        if let Some(here) = verbs.here_of(&entry.name) {
            entry.here = Some(here.into());
        }
    }
    out
}

/// Every verb that can be called on this machine: the table of verbs, without a verb whose body is
/// not here (DESIGN.md 4.3 item 12: such a verb would be passed on, which is not built).
pub fn verbs_here(verbs: &crate::verbs::VerbTable) -> Vec<VerbListed> {
    verbs
        .iter()
        .filter(|row| !matches!(row.body, crate::verbs::VerbBody::NotHere))
        .map(|row| VerbListed {
            name: row.entry.decl.name.clone(),
            owner: row.owner.clone(),
            input: row.entry.decl.input.clone(),
            output: row.entry.decl.output.clone(),
            writes: row.entry.decl.is_write(),
            power: row.entry.decl.power.clone(),
            effects: row.entry.decl.effects.clone(),
            holds_on_silence: row.entry.holds_on_silence,
        })
        .collect()
}

// TRIAL[verbs-a-18]: `CoreFacts` carries neither the bodies this machine has nor the table of verbs, so the body cannot say whether a pack's verbs run here; through `call` the Gate's step answers instead (`listing_here`, `verbs_here`); this body answers only on a bench with no Gate.
fn list_catalogue(cx: &ActContext, view: &dyn View, input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&list_catalogue_decl(), cx, input)?;
    Ok(read_answer(&listing(view, None)))
}

fn list_verbs(cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&list_verbs_decl(), cx, input)?;
    let verbs: Vec<VerbListed> = facts
        .tables
        .verbs
        .iter()
        .map(|d| VerbListed {
            name: d.name.clone(),
            owner: d.owner.clone(),
            input: d.what.decl.input.clone(),
            output: d.what.decl.output.clone(),
            writes: d.what.decl.is_write(),
            power: d.what.decl.power.clone(),
            effects: d.what.decl.effects.clone(),
            holds_on_silence: d.what.holds_on_silence,
        })
        .collect();
    Ok(read_answer(&verbs))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, output, world};
    use super::*;
    use core_pack_api::{BodyForm, Version};
    use core_people::PersonKind;
    use core_rows::store::{KindDecl, Shape};

    fn notes(version: Version) -> Declaration {
        let mut d = Declaration::new(Name::new("notes"), version);
        d.body = BodyForm::None;
        d.kinds = vec![KindDecl::new(Name::new("notes.note"), Name::new("notes.note"), Shape::Table)];
        d
    }

    fn state_of(b: &mut Bench, who: core_decls::grant::Holder, pack: &str) -> Option<PackState> {
        let listing: CatalogueListing = output(&b.call(&LIST_CATALOGUE, who, world(), &Nothing).unwrap());
        listing.packs.into_iter().find(|p| p.name.as_str() == pack).map(|p| p.state)
    }

    #[test]
    fn a_pack_is_installed_switched_off_and_on_and_removed_keeping_its_declaration() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let v1 = notes(Version::new(1, 0, 0));
        let installed: CatalogueAnswer = output(&b.call_raw(&pv::INSTALL, ana, world(), v1.encode()).unwrap());
        assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active), "a pack with no code lands active");
        assert_eq!(b.store.markers(&core_pack::WORK_REBUILD_VERB_TABLE).len(), 1, "the table of verbs is built again");
        assert_eq!(state_of(&mut b, ana, "notes"), Some(PackState::Active));

        let name = Name::new("notes");
        b.call(&pv::SWITCH_OFF, ana, world(), &name).unwrap();
        assert_eq!(state_of(&mut b, ana, "notes"), Some(PackState::Off));
        b.call(&pv::SWITCH_ON, ana, world(), &name).unwrap();
        let removed: CatalogueAnswer = output(&b.call(&pv::REMOVE, ana, world(), &name).unwrap());
        let row = removed.row.expect("an active pack's row stays when it is removed");
        assert_eq!(row.state, PackState::Removed);
        assert!(row.declaration(&v1.content_hash()).is_ok(), "its declaration stays to explain its rows (PK-1)");
    }

    /// Card T13 and the second reader's finding on the install's give: the pack's own Grant is given
    /// in the commit that brings the pack into force, as far as the one who makes the move may give by
    /// `grant.give`; the give is an effect of its own that the Gate can ask for; what is beyond is
    /// answered for one ask; a candidate is given nothing, so a dropped one keeps nothing.
    #[test]
    fn the_commit_that_brings_a_pack_into_force_gives_what_the_mover_may_give_and_answers_the_rest() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        let member = b.person("member", PersonKind::Human);
        b.owner(owner);
        let asking = |name: &'static str, kind: &'static str, body: BodyForm| {
            let mut d = notes(Version::new(1, 0, 0));
            (d.name, d.body) = (Name::new(name), body);
            d.kinds = vec![KindDecl::new(Name::new(kind), Name::new(kind), Shape::Table)];
            d.grant_asked.powers.insert(Name::new("memory.read"));
            d
        };
        let give: Vec<Name> = give_grant_decl().effects;
        // Someone who may not give: the pack is in force, nothing is given, the asked power is answered.
        let first = asking("notes", "notes.note", BodyForm::None);
        assert!(b.reaches_raw(&pv::INSTALL, member, world(), first.encode()).is_empty());
        let by_member = b.call_raw(&pv::INSTALL, member, world(), first.encode()).unwrap();
        assert_eq!(output::<CatalogueAnswer>(&by_member).give_asked, vec![Name::new("memory.read")]);
        // A candidate (a pack with code): nothing is given at its install, whoever installs it.
        let coded = asking("tasks", "tasks.task", BodyForm::Compiled);
        assert!(b.reaches_raw(&pv::INSTALL, owner, world(), coded.encode()).is_empty(), "a candidate is given nothing");
        let candidate: CatalogueAnswer = output(&b.call_raw(&pv::INSTALL, owner, world(), coded.encode()).unwrap());
        assert_eq!(candidate.row.map(|r| r.state), Some(PackState::Candidate));
        // The Owner's move that brings it into force gives: the effect of a give, and in a rooted vault one signed give.
        let verdict = VerdictArgs { pack: Name::new("tasks"), hash: coded.content_hash(), passed: true };
        let mut reached = b.reaches(&RECORD_VERDICT, owner, world(), &verdict);
        reached.sort();
        let mut wanted = give.clone();
        wanted.sort();
        assert_eq!(reached, wanted, "the give is an effect of its own, judged as a give");
        b.folded.rooted = true;
        let passed = b.call(&RECORD_VERDICT, owner, world(), &verdict).unwrap();
        assert_eq!(passed.acts.iter().map(|d| d.kind.clone()).collect::<Vec<_>>(), vec![core_grant::act_kinds::GIVE]);
        assert!(output::<CatalogueAnswer>(&passed).give_asked.is_empty());
    }

    /// PK7: a removal goes through Pack's one `removal`: the answer names the ports it halts, and
    /// the commit ends every Grant the pack holds.
    #[test]
    fn a_removal_names_the_ports_it_halts_and_ends_the_packs_grants() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let mut d = notes(Version::new(1, 0, 0));
        d.grant_asked.powers.insert(Name::new("memory.read"));
        d.ports_offered = vec![core_pack_api::PortDecl::new(Name::new("notes.slot"), Name::new("notes.ask"), Name::new("notes.free"))];
        let filled = vec![Name::new("notes.slot")];
        // With no root the give is rows of Grant's; the bench's folded part is brought up to them by hand.
        b.call_raw(&pv::INSTALL, owner, world(), d.encode()).unwrap();
        let give = core_grant::fold::pack_give(crate::judge::pack_holder(&d.name).id, &d.grant_asked.powers, core_grant::Reach::Vault).unwrap();
        let (part, _) = core_grant::rows::apply_on_one_machine(
            &b.view(),
            &b.folded.grant,
            core_grant::HolderPerson::as_person(&owner),
            &core_grant::act_kinds::GIVE,
            &core_grant::fold::payload(&give),
            super::super::testing::id("the give again"),
            b.now(),
            &b.folded.people,
            &core_grant::default_role_table(),
            &crate::core_body::part_b::chain_of(&core_grant::Reach::Vault),
            &crate::core_body::part_b::vault_place(),
        )
        .expect("the pack's Grant in the part");
        b.folded.grant = part;
        b.folded.rooted = true;
        let removed = b.call(&pv::REMOVE, owner, world(), &d.name).unwrap();
        assert_eq!(output::<CatalogueAnswer>(&removed).halted, filled);
        assert_eq!(removed.acts.iter().map(|a| a.kind.clone()).collect::<Vec<_>>(), vec![core_grant::act_kinds::TAKE_BACK], "the pack's Grant ends in the removal's commit");
    }

    /// Card T17: an accepted upgrade that declares a new job arms it in the commit that puts the new pin in force.
    #[test]
    fn an_accepted_upgrade_arms_its_new_job_in_the_same_commit() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        b.call_raw(&pv::INSTALL, owner, world(), notes(Version::new(1, 0, 0)).encode()).unwrap();
        let mut v2 = notes(Version::new(2, 0, 0));
        v2.body = BodyForm::Compiled;
        let job = core_decls::schedule::JobDecl::new(Name::new("notes.tidy"), core_decls::schedule::When::Every { period_ms: 60_000 });
        v2.jobs.push(job.clone());
        b.call_raw(&pv::UPGRADE, owner, world(), v2.encode()).unwrap();
        let due = core_schedule::DueKey::new(job.name.clone(), None).row_key();
        assert!(b.view().get(&due).is_none(), "an upgrade that waits arms nothing");
        b.call(&RECORD_VERDICT, owner, world(), &VerdictArgs { pack: Name::new("notes"), hash: v2.content_hash(), passed: true }).unwrap();
        assert!(b.view().get(&due).is_none(), "a tested upgrade still waits");
        let accepted = upgrade_accepted(&b.view(), &b.facts(), &Name::new("notes"), true, world()).expect("the upgrade is accepted");
        assert_eq!(row_after(&accepted, &Name::new("notes")).and_then(|r| r.pin_in_force()), Some(v2.pin()));
        assert!(accepted.wants.iter().any(|w| matches!(w, Want::Put(d) if d.key == due)), "the new job's first due row is in the commit that accepts the upgrade");
    }

    #[test]
    fn an_upgrade_answers_with_what_it_wants_more() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.call_raw(&pv::INSTALL, ana, world(), notes(Version::new(1, 0, 0)).encode()).unwrap();
        let mut v2 = notes(Version::new(2, 0, 0));
        // Card T15: a power asked for resolves in the table of powers; the core's power to read does.
        v2.grant_asked.powers.insert(Name::new("memory.read"));
        let upgraded: CatalogueAnswer = output(&b.call_raw(&pv::UPGRADE, ana, world(), v2.encode()).unwrap());
        let widening = upgraded.widening.expect("an upgrade says what it widens");
        assert!(widening.powers.contains(&Name::new("memory.read")));
        let row = upgraded.row.expect("the row after the upgrade");
        assert_eq!(row.upgrade.map(|u| u.pin), Some(v2.pin()), "the new version waits beside the pin (PK-6)");
    }

    #[test]
    fn an_install_that_clashes_with_the_tables_in_force_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let mut bad = notes(Version::new(1, 0, 0));
        bad.name = Name::new("memory");
        bad.kinds.clear();
        assert_eq!(b.call_raw(&pv::INSTALL, ana, world(), bad.encode()).unwrap_err().word, core_pack::words::RESERVED_NAME);
        assert_eq!(b.call_raw(&pv::INSTALL, ana, world(), vec![1, 2, 3]).unwrap_err().word, core_pack::words::DECLARATION_UNREADABLE);
    }

    #[test]
    fn the_listing_says_whether_a_pack_runs_here_when_it_is_told_the_bodies() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let mut coded = notes(Version::new(1, 0, 0));
        coded.body = BodyForm::Compiled;
        b.call_raw(&pv::INSTALL, ana, world(), coded.encode()).unwrap();
        b.call(&pv::LIFT_HOLD, ana, world(), &Name::new("notes")).unwrap();
        let told = listing(&b.view(), Some(&[]));
        assert_eq!(told.packs[0].here, Some(BodyHereAnswer::PassedOn), "no body here matches its pin");
        let body = BodyHere { name: coded.name.clone(), version: coded.version, hash: coded.content_hash() };
        assert_eq!(listing(&b.view(), Some(&[body])).packs[0].here, Some(BodyHereAnswer::Active));
        let asked: CatalogueListing = output(&b.call(&LIST_CATALOGUE, ana, world(), &Nothing).unwrap());
        assert_eq!(asked.packs[0].here, None, "the verb's body is not told the bodies this machine has");
    }

    #[test]
    fn every_verb_in_force_is_listed_with_its_owner() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let verbs: Vec<VerbListed> = output(&b.call(&LIST_VERBS, ana, world(), &Nothing).unwrap());
        assert_eq!(verbs.len(), b.tables.verbs.len());
        let install = verbs.iter().find(|v| v.name == pv::INSTALL).expect("the install verb is listed");
        assert_eq!(install.owner, core_pack::CORE);
        assert!(install.writes);
    }
}
