//! Hooks before and after the verb (DESIGN.md 4.2 item 5; ARCH-0080): the declared hooks of
//! installed packs whose body is here, in the order of `Tables::hooks` (priority, then the content
//! hash). A hook never grants: its outcomes are checked against its declaration
//! (`core_pack_api::check_outcomes`), and a rewrite of the arguments is judged again as if the caller
//! had sent it.
//!
//! What a hook is handed and may stop (draft.md, the rule of PQ7: "A hook may read what is about to leave,
//! narrowed to its own Grant. It stops a send only if it is a blocking hook; otherwise it fails open"):
//! - a hook is run only for an act its pack's own Grant reaches ([`reaches`]): a verb its own pack declared, or
//!   an act whose power, at the level it was judged at, the pack's own Grant gives. For any other act its body is
//!   not called, so it is handed neither the input nor the result;
//! - only a hook that DECLARES an outcome that stops (`Skip` or `Ask`: a blocking hook, `core_pack::hooks::blocks`,
//!   the one rule Pack's point also takes a failure by) stops an act, by that outcome or by failing. A hook before
//!   the verb that declares neither fails open: a note, and the act goes on;
//! - a rewrite is judged again as the caller's act, and it must still be an act the rewriter's own Grant reaches;
//! - no hook runs before the core's verbs under `pack` and `grant` ([`never_stopped`]): nothing a pack declares
//!   stands between the Owner and the removal of a pack, its switch, or a Grant taken back.
//!
//! Built: before the verb, continue, rewrite, skip, ask (parked as a Check-in ask for Owner
//! approval, never re-asked on resume) and add a note; after it, every end is taken at Pack's
//! point (`core_pack::hooks::AtPoint::take`), which never changes the result and never refuses the
//! act, a hook's enqueued call is handed to the write as work of the hook's own pack
//! ([`HookWork`]), and an authorized after-hook proposal ([`HookProposal`]) composes atomically
//! into the act's commit batch.

use super::held::HookAskContext;
use super::measurement::HookNote;
pub(crate) use super::nested::sandboxed::run_sandboxed_hook;
use super::{Flight, judge_flight};
use crate::Gate;
use crate::judge::{Judged, Waits};
use crate::types::ReceiptId;
use crate::types::{Origin, ReadState, Times};
use crate::verbs::VerbBody;
use crate::view::{BodyOf, MadeByMemory, NarrowedView, Reader};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_grant::HolderPerson;
use core_pack::HookEntry;
use core_pack::hooks::blocks;
use core_pack_api::{
    ActorClass, CompiledBody, ContentHash, HookAt, HookDecl, HookOutcome, HookPoint, HostMoment,
    Phase,
};
use core_people::PersonKind;
use core_rows::readers::Readers;
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, RowKey, View, Want};
use core_scope::ScopeValue;
use core_scope::audience::Shown;
use core_scope::reader::Sources;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn not_built(what: &str) -> Refusal {
    Refusal::new(
        crate::words::NOT_BUILT,
        format!("{what} is not built in the trial"),
    )
}

/// The class of the actor a hook's declaration may name.
fn actor_class(read: &ReadState, judged: &Judged) -> ActorClass {
    match judged
        .actor
        .holder()
        .as_person()
        .and_then(|p| read.folded.people.kind(&p))
    {
        Some(PersonKind::Human) => ActorClass::Human,
        Some(PersonKind::Agent) => ActorClass::Agent,
        None => ActorClass::System,
    }
}

pub(crate) fn fires_for(decl: &HookDecl, class: ActorClass) -> bool {
    decl.actors.is_empty() || decl.actors.contains(&class)
}

/// True when the act is one the hook's pack may be handed: a verb the pack itself declared, or an act whose power
/// the pack's own Grant gives at the level the act was judged at (Grant's judgement of the pack as the holder,
/// with card T13's rule for the Grant of a pack). A pack that holds no Grant is handed its own verbs only.
fn reaches(read: &ReadState, judged: &Judged, pack: &Name) -> bool {
    judged.owner == *pack || holds(read, judged, pack, &judged.power.power)
}

/// BEFORE a verb of ANOTHER PACK the narrower power is enough: "run before this verb"
/// (`core_pack::hooks::run_before`), asked of the pack's own Grant at the same level. It lets the hook be handed the
/// input, stop the act and leave a note. It is the power of no verb. It can NOT rewrite the input (a rewrite chooses
/// what the verb does, and needs the verb's own power), it is not taken before a verb of the core (whose input may
/// carry what only the core is handed), and a hook after the verb, which is handed the result, is not run under it.
fn reaches_before(read: &ReadState, judged: &Judged, pack: &Name) -> bool {
    reaches(read, judged, pack)
        || (judged.owner != core_pack::CORE
            && holds(
                read,
                judged,
                pack,
                &core_pack::hooks::run_before(&judged.verb.name),
            ))
}

/// Grant's judgement of the pack as the holder of `power`, at the level the act was judged at.
fn holds(read: &ReadState, judged: &Judged, pack: &Name, power: &Name) -> bool {
    let actor = crate::judge::ProvedActor::Pack(pack.clone());
    crate::judge::judge_power_under(
        read,
        &judged.verb,
        power,
        judged.power.reach,
        &actor,
        None,
        &judged.power.place,
    )
    .is_ok()
}

/// The context a hook's body is called with: the act's own, with the Settings of the HOOK's pack's keys in place of
/// those of the verb's pack (the packs' need CR-outside-rules-2), read at the act's place and for the person the
/// act is for, as the verb's own are. A hook of the verb's own pack is handed the act's context as it is. A hook
/// reads no key of another pack here: not the verb's pack's, not a third's.
fn context_for(
    read: &ReadState,
    judged: &Judged,
    owner: &Name,
) -> Result<core_pack_api::ActContext, Refusal> {
    let mut context = judged.context();
    if judged.owner != *owner {
        let person = Some(judged.for_whom)
            .filter(|holder| holder.kind == core_decls::grant::HolderKind::Person)
            .map(|holder| holder.id);
        context.settings =
            crate::judge::settings_in_force(read, owner, &judged.power.chain, person)?;
    }
    Ok(context)
}

fn not_reached(hook: &HookEntry) -> HookNote {
    HookNote::of(
        &hook.decl.name,
        "the hook was not run: its pack's own Grant does not reach this act".into(),
    )
}

/// The core's verbs no hook runs before: the ones that install, switch and remove a pack, and that give a Grant
/// and take one back. A hook that could stop or rewrite them could keep its own pack in force against the Owner.
fn never_stopped(judged: &Judged) -> bool {
    judged.owner == core_pack::CORE
        && [Name::new("pack"), Name::new("grant")]
            .iter()
            .any(|notion| judged.verb.name.is_under(notion))
}

/// The body of the hook's pack, when it is here and is the pin in force (PK-4). A hook whose body
/// is not here could not start; it did not fail, and the act goes on (step 2, D5).
pub(crate) fn body_here(
    gate: &Gate,
    read: &ReadState,
    owner: &Name,
) -> Option<Arc<dyn CompiledBody + Send + Sync>> {
    if !read.verbs.runs_here(owner) {
        return None;
    }
    // The table of verbs was built with the body of the pin in force. Only a pack without a verb is looked for by its
    // pin: that hashes the declaration of one linked pack after another, a millisecond of every act a hook runs after.
    let of_its_verbs = read.verbs.of_pack(owner).find_map(|row| match &row.body {
        VerbBody::Pack(body) => Some(body.clone()),
        _ => None,
    });
    of_its_verbs.or_else(|| {
        gate.bodies
            .iter()
            .find(|b| {
                let pin = b.pin();
                &pin.name == owner && read.tables.pins.contains(&pin)
            })
            .cloned()
    })
}

enum HookBody {
    Compiled(Arc<dyn CompiledBody + Send + Sync>),
    Sandboxed(ContentHash),
}

fn hook_body_here(gate: &Gate, read: &ReadState, owner: &Name) -> Option<HookBody> {
    if !read.verbs.runs_here(owner) {
        return None;
    }
    if let Some(code) = read.verbs.sandbox_code(owner) {
        return Some(HookBody::Sandboxed(code));
    }
    body_here(gate, read, owner).map(HookBody::Compiled)
}

/// The hook's view: narrowed to the act's readers, for the hook's own pack.
fn view_for(
    read: &ReadState,
    judged: &Judged,
    owner: &Name,
    active: Option<&super::run_cut::ActiveCut>,
) -> NarrowedView {
    let mut readers = judged.readers.iter().cloned();
    let caller = readers.next().unwrap_or_else(|| {
        Reader::Value(ScopeValue::nothing(
            judged.actor.holder().id,
            judged.times.authority,
        ))
    });
    let mut others: Vec<Reader> = readers.collect();
    others.extend(judged.audience.readers.iter().cloned());
    super::run_cut::apply_sight(
        NarrowedView::new(read, BodyOf::Pack(owner.clone()), caller, others),
        active,
    )
}

/// The view of a hook after a READ that may enqueue: its one reader sees nothing, so it gives no Memory row and no
/// row of another pack's, and no byte the read was served can reach the pack's work through it (work keeps no
/// sources: an erase would not follow them). It gives the pack's own plain rows of a kind with no reader rule, as
/// every view of the pack's body does.
fn view_seeing_no_reader(
    read: &ReadState,
    judged: &Judged,
    owner: &Name,
    active: Option<&super::run_cut::ActiveCut>,
) -> NarrowedView {
    super::run_cut::apply_sight(
        NarrowedView::new(
            read,
            BodyOf::Pack(owner.clone()),
            Reader::Value(ScopeValue::nothing(
                judged.actor.holder().id,
                judged.times.authority,
            )),
            Vec::new(),
        ),
        active,
    )
}

/// What the hook's view served enters `floor` (the served floor, decision D4), whatever the hook answered.
fn outcomes_of(
    gate: &mut Gate,
    read: &ReadState,
    judged: &Judged,
    hook: &HookEntry,
    point: &HookPoint,
    active: Option<&super::run_cut::ActiveCut>,
    floor: &mut Option<core_rows::readers::Readers>,
) -> Result<Option<Vec<HookOutcome>>, Refusal> {
    let Some(body) = hook_body_here(gate, read, &hook.owner) else {
        return Ok(None);
    };
    let context = context_for(read, judged, &hook.owner)?;
    let outcomes = match body {
        HookBody::Compiled(body) => {
            let view = view_for(read, judged, &hook.owner, active);
            let outcomes = body.hook(&hook.decl.name, &context, &view, point);
            *floor = core_rows::readers::Readers::meet_fields(
                floor.as_ref(),
                view.served_floor().as_ref(),
            );
            let outcomes = outcomes?;
            core_pack_api::check_outcomes(&hook.decl, &outcomes)?;
            outcomes
        }
        HookBody::Sandboxed(code) => {
            super::nested::sandboxed::run_sandboxed_hook(gate, read, hook, code, &context, point)?
        }
    };
    Ok(Some(outcomes))
}

/// The hooks before the verb. A rewrite replaces the input and judges the act again (the digest of
/// the request as called stays: GA-3 is about what the caller sent).
///
/// A blocking hook (one that may stop the act) answers for the input it was handed. After a rewrite by a later
/// hook, every blocking hook that had passed is asked again for the act as rewritten: one more pass, no loop, so
/// a rewrite in that pass refuses the act ([`crate::words::HOOK_REWROTE_AGAIN`]).
struct BeforeOut<'a> {
    notes: &'a mut Vec<HookNote>,
    asks: &'a mut Vec<HookAskContext>,
}

fn check_hook_ask_holdable(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active: Option<&super::run_cut::ActiveCut>,
) -> Result<(), Refusal> {
    if super::nested::view_read::in_view_read() {
        return Err(Refusal::new(
            crate::words::READ_WROTE,
            format!(
                "a view only reads: a hook before {} asked for approval, which cannot be held in a view read",
                judged.verb.name
            ),
        ));
    }
    if matches!(f.origin, Origin::Outcome { .. }) {
        return Err(Refusal::new(
            super::words::OUTCOME_ENTRY_GUARDED,
            format!(
                "a hook before the outcome entry {} asked for approval; an outcome is told with no ask",
                judged.verb.name
            ),
        ));
    }
    if matches!(f.origin, Origin::Work { .. }) {
        return Err(Refusal::new(
            super::words::WORK_ENTRY_GUARDED,
            format!(
                "a hook before the work entry {} asked for approval; a try ends in one commit",
                judged.verb.name
            ),
        ));
    }
    if matches!(f.origin, Origin::Asked { .. }) {
        return Err(Refusal::new(
            super::words::PORT_FILL_GUARDED,
            format!(
                "a hook before the core port filler {} asked for approval; a port's answer runs with no ask",
                judged.verb.name
            ),
        ));
    }
    if super::heard::is_hearing(&read.tables, &f.origin) || f.heard.is_some() {
        return Err(Refusal::new(
            super::words::HEARING_ENTRY_GUARDED,
            format!(
                "a hook before the hearing entry {} asked for approval; its stretch runs with no ask",
                judged.verb.name
            ),
        ));
    }
    if active.is_none()
        && matches!(
            f.origin,
            Origin::Nested {
                carried: Some(_),
                ..
            }
        )
    {
        return Err(Refusal::new(
            core_gate_read::carry::words::CARRY_WOULD_HOLD,
            "a forward that would wait for a hook's ask is refused",
        ));
    }
    Ok(())
}

/// Builds the Owner Check-in ask plan and ladder for an act parked by a `Phase::Before` hook's
/// `HookOutcome::Ask`. When the caller is already an Owner, uses `AskTo::OwnProof` so that Owner
/// can confirm or deny without hitting CK-2 (`never_answers`). Otherwise routes to the live Owners
/// ladder accepting hand confirmation or a holder key.
fn hook_ask_wait(read: &ReadState, f: &Flight) -> Waits {
    use core_checkin::{
        AskPlan, AskTo, Ladder, Mode, ProofKind, ProofWanted, Rung, RungKind, Silence,
    };
    let owners = read.folded.owners().to_vec();
    let caller_owner = f
        .actor
        .holder()
        .as_person()
        .filter(|person| owners.contains(person));
    if let Some(owner) = caller_owner {
        let kind = read.folded.people.kind(&owner).unwrap_or(PersonKind::Human);
        let plan = AskPlan {
            to: AskTo::OwnProof(owner),
            proof: ProofWanted {
                answer: Some(core_checkin::own_proofs(kind)),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let ladder = Ladder {
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: vec![owner],
                waits_ms: None,
            }],
            skipped: Vec::new(),
        };
        return Waits::Ask { plan, ladder };
    }
    let plan = AskPlan {
        to: AskTo::Ladder,
        proof: ProofWanted {
            answer: Some(
                [ProofKind::ConfirmByHand, ProofKind::HolderKey]
                    .into_iter()
                    .collect(),
            ),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ladder = if owners.is_empty() {
        Ladder {
            rungs: Vec::new(),
            skipped: vec![RungKind::Owners],
        }
    } else {
        Ladder {
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: owners,
                waits_ms: None,
            }],
            skipped: Vec::new(),
        }
    };
    Waits::Ask { plan, ladder }
}

pub(super) fn before(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
    judged: &mut Judged,
    active: Option<&super::run_cut::ActiveCut>,
    notes: &mut Vec<HookNote>,
) -> Result<(), Refusal> {
    before_with_ask(gate, read, f, judged, active, notes).map(|_| ())
}

pub(super) fn before_with_ask(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
    judged: &mut Judged,
    active: Option<&super::run_cut::ActiveCut>,
    notes: &mut Vec<HookNote>,
) -> Result<Vec<HookAskContext>, Refusal> {
    let verb = judged.verb.name.clone();
    let hooks: Vec<HookEntry> = read
        .tables
        .hooks_on(&verb, Phase::Before)
        .cloned()
        .collect();
    let class = actor_class(read, judged);
    if never_stopped(judged) {
        return Ok(Vec::new());
    }
    let mut hook_asks = Vec::new();
    let fired: Vec<&HookEntry> = hooks.iter().filter(|h| fires_for(&h.decl, class)).collect();
    for (n, hook) in fired.iter().enumerate() {
        let mut out = BeforeOut {
            notes,
            asks: &mut hook_asks,
        };
        if !ask_before(gate, read, f, judged, hook, active, &mut out)? {
            continue;
        }
        for passed in fired[..n].iter().filter(|earlier| blocks(&earlier.decl)) {
            // Replace any prior ask from this blocking hook with its answer on the rewritten input.
            hook_asks.retain(|ask| ask.hook != passed.decl.name);
            // Asked again for its stop, ask and rewrite alone: its notes were written when it was first asked.
            let mut discarded_notes = Vec::new();
            let mut re_out = BeforeOut {
                notes: &mut discarded_notes,
                asks: &mut hook_asks,
            };
            if ask_before(gate, read, f, judged, passed, active, &mut re_out)? {
                return Err(Refusal::new(
                    crate::words::HOOK_REWROTE_AGAIN,
                    format!(
                        "the hook {} rewrote the input, and the hook {}, asked again for the act as rewritten, rewrote it once more: the hooks that may stop an act are asked again once",
                        hook.decl.name, passed.decl.name
                    ),
                ));
            }
        }
    }
    if !hook_asks.is_empty() && !matches!(judged.wait, Waits::Ask { .. }) {
        judged.wait = hook_ask_wait(read, f);
        if let Some(active) = active {
            let facts = super::act_facts(gate, read, f, judged)?;
            super::run_cut::admit_cut_wait(active, f, &facts, judged)?;
        }
    }
    Ok(hook_asks)
}

/// One hook before the verb, asked for the act as it stands now. True when it rewrote the input: the act as
/// rewritten is then judged again, and so is the rewriter's reach.
fn ask_before(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
    judged: &mut Judged,
    hook: &HookEntry,
    active: Option<&super::run_cut::ActiveCut>,
    out: &mut BeforeOut<'_>,
) -> Result<bool, Refusal> {
    if !reaches_before(read, judged, &hook.owner) {
        out.notes.push(not_reached(hook));
        return Ok(false);
    }
    let point = HookPoint {
        verb: judged.verb.name.clone(),
        phase: Phase::Before,
        args: f.input.clone(),
        result: None,
    };
    let outcomes = match outcomes_of(gate, read, judged, hook, &point, active, &mut f.hooks_floor) {
        Ok(Some(outcomes)) => outcomes,
        Ok(None) => return Ok(false),
        Err(refusal) if blocks(&hook.decl) => return Err(refusal),
        // It fails open: a note by the hook's name only, as for a hook after the verb.
        Err(_) => {
            out.notes.push(HookNote::of(
                &hook.decl.name,
                "the hook failed; it declares no outcome that stops, so the act goes on".into(),
            ));
            return Ok(false);
        }
    };
    let mut rewrote = false;
    for outcome in outcomes {
        match outcome {
            HookOutcome::Continue => {}
            HookOutcome::AddNote(note) => out.notes.push(HookNote::of(&hook.decl.name, note)),
            HookOutcome::Rewrite(input) => {
                // The core audit's H6: the request of a verb whose effect leaves with a kept login (`secret.use`,
                // `secret.use_paid`) is its caller's, and a hook may stop it or note on it, never choose where it goes.
                if matches!(
                    super::hands::route_of(&judged.verb.name, read.folded.rooted).map(|r| &r.step),
                    Some(super::hands::Step::Use { .. })
                ) {
                    return Err(Refusal::new(
                        crate::words::HOOK_REWROTE_OUT_OF_REACH,
                        format!(
                            "the hook {} rewrote the input of {}, whose request leaves with a kept login: a hook stops such an act or notes on it, and the caller alone names where its request goes",
                            hook.decl.name, judged.verb.name
                        ),
                    ));
                }
                // Under the power to run before the verb a hook stops and notes; a rewrite needs the verb's own power.
                if !reaches(read, judged, &hook.owner) {
                    return Err(Refusal::new(
                        crate::words::HOOK_REWROTE_OUT_OF_REACH,
                        format!(
                            "the hook {} rewrote the input of an act its pack's own Grant reaches only by the power to run before the verb: a rewrite needs the power {}",
                            hook.decl.name, judged.power.power
                        ),
                    ));
                }
                if core_pack_api::carry::RunCut::is_framed(&input) {
                    return Err(Refusal::new(
                        core_pack_api::words::INPUT_FRAME,
                        "a hook rewrite may not introduce or replace a run cut frame",
                    ));
                }
                f.input = input;
                *judged = judge_flight(gate, read, f, true)?;
                if let Some(orig) = f.from_outer.original_launch_place
                    && !judged.input.place.is_inside(&orig)
                {
                    return Err(super::run_cut::run_narrowed());
                }
                // The act as rewritten is judged again, and so is the rewriter's reach: a verb that reads its
                // place from its input lands, rewritten, at a place the hook's pack may hold no Grant at.
                if !reaches(read, judged, &hook.owner) {
                    return Err(Refusal::new(
                        crate::words::HOOK_REWROTE_OUT_OF_REACH,
                        format!(
                            "the hook {} rewrote the input into an act its pack's own Grant does not reach",
                            hook.decl.name
                        ),
                    ));
                }
                rewrote = true;
            }
            HookOutcome::Skip { reason } => {
                return Err(Refusal::new(super::words::SKIPPED_BY_HOOK, reason));
            }
            HookOutcome::Ask { question } => {
                check_hook_ask_holdable(read, f, judged, active)?;
                out.notes
                    .push(HookNote::of(&hook.decl.name, question.clone()));
                out.asks.push(HookAskContext {
                    hook: hook.decl.name.clone(),
                    question,
                });
            }
            HookOutcome::Propose(_) | HookOutcome::Enqueue { .. } => {
                return Err(not_built("a hook's proposal or enqueued call"));
            }
            HookOutcome::Annotate(_) | HookOutcome::Redact { .. } => {}
        }
    }
    Ok(rewrote)
}

#[derive(Clone)]
struct HookViewSnapshot {
    served: Vec<RowKey>,
    served_places: Vec<Place>,
    shown: Vec<Shown>,
    sources: Sources,
    floor: Option<Readers>,
}

impl Default for HookViewSnapshot {
    fn default() -> Self {
        Self {
            served: Vec::new(),
            served_places: Vec::new(),
            shown: Vec::new(),
            sources: Sources::Proved(Vec::new()),
            floor: None,
        }
    }
}

/// The hooks after the verb, before the commit, each end taken at Pack's point
/// (`core_pack::hooks::AtPoint::take`; PK21): they read the result and never change it. A hook that
/// fails, returns what it may not, or could not start refuses nothing and drops nothing: the act's
/// result is the body's, whole, and what the hooks said is kept apart from it as notes on the act's
/// measurement row (a failure by the hook's name only). The calls the hooks enqueued are answered beside the
/// result ([`HookWork`]): the write makes them work in the act's own commit (`work::batch_of_hooks`).
/// Rows proposed after a write verb ([`HookProposal`]) are validated under the hook's owning pack
/// power, kind ownership, place reach, secrecy, and scope rules before composing atomically into
/// the act's commit batch (`compose_proposals`); unauthorized proposals are dropped and noted
/// without refusing the outer act (PK21).
/// Need G34 (DESIGN-READING line 6), `forwarded`: the act is a forward or under one. A hook after it is handed no
/// result and a view that shows it no reader's row, and no call it enqueues or rows it proposes are taken: the carried
/// answer reaches no hearing pack, no proposed rows, and no work that keeps no sources.
/// What each hook's view served enters `floor` (the served floor, decision D4).
#[allow(clippy::too_many_arguments)]
pub(super) fn after(
    gate: &mut Gate,
    judged: &Judged,
    input: &[u8],
    output: Vec<u8>,
    forwarded: bool,
    active: Option<&super::run_cut::ActiveCut>,
    notes: &mut Vec<HookNote>,
    floor: &mut Option<core_rows::readers::Readers>,
) -> (Vec<u8>, Vec<HookWork>, Vec<HookProposal>) {
    use core_pack::hooks::{AtPoint, Notice, Owed};
    use core_pack_api::HookEnd;
    let verb = judged.verb.name.clone();
    let read = gate.read_state(judged.times);
    let hooks: Vec<HookEntry> = read.tables.hooks_on(&verb, Phase::After).cloned().collect();
    let class = actor_class(&read, judged);
    let mut point = AtPoint::after(output);
    let mut hook_views: BTreeMap<Name, HookViewSnapshot> = BTreeMap::new();
    for hook in hooks.iter().filter(|h| fires_for(&h.decl, class)) {
        if !reaches(&read, judged, &hook.owner) {
            notes.push(not_reached(hook));
            continue;
        }
        // After a READ, a hook that may enqueue or propose is handed no result and a view with no
        // reader's row: the answer and the rows were served under the reader's sights.
        let may_carry = !forwarded
            && (judged.verb.is_write()
                || !hook.decl.outcomes.iter().any(|kind| {
                    matches!(
                        kind,
                        core_pack_api::OutcomeKind::Enqueue | core_pack_api::OutcomeKind::Propose
                    )
                }));
        let seen = HookPoint {
            verb: verb.clone(),
            phase: Phase::After,
            args: input.to_vec(),
            result: may_carry.then(|| point.bytes.clone()),
        };
        let end = match hook_body_here(gate, &read, &hook.owner) {
            None => HookEnd::CouldNotStart {
                why: "the hook's body is not on this machine".into(),
            },
            Some(HookBody::Compiled(body)) => {
                let view = if may_carry {
                    view_for(&read, judged, &hook.owner, active)
                } else {
                    view_seeing_no_reader(&read, judged, &hook.owner, active)
                };
                let outcomes = context_for(&read, judged, &hook.owner)
                    .and_then(|context| body.hook(&hook.decl.name, &context, &view, &seen));
                let view_floor = view.served_floor();
                *floor =
                    core_rows::readers::Readers::meet_fields(floor.as_ref(), view_floor.as_ref());
                let served_rows = view.served();
                hook_views.insert(
                    hook.decl.name.clone(),
                    HookViewSnapshot {
                        served: served_rows.iter().map(|s| s.key.clone()).collect(),
                        served_places: served_rows.iter().map(|s| s.place).collect(),
                        shown: view.shown(),
                        sources: view.sources(),
                        floor: view_floor,
                    },
                );
                match outcomes {
                    Ok(outcomes) => HookEnd::Returned(outcomes),
                    Err(refusal) => HookEnd::Failed {
                        why: refusal.to_string(),
                    },
                }
            }
            Some(HookBody::Sandboxed(code)) => {
                let outcomes = context_for(&read, judged, &hook.owner).and_then(|context| {
                    super::nested::sandboxed::run_sandboxed_hook(
                        gate, &read, hook, code, &context, &seen,
                    )
                });
                match outcomes {
                    Ok(outcomes) => HookEnd::Returned(outcomes),
                    Err(refusal) => HookEnd::Failed {
                        why: refusal.to_string(),
                    },
                }
            }
        };
        point.take(hook, end);
    }
    for notice in point.notices {
        notes.push(match notice {
            Notice::Note { hook, text } | Notice::Annotation { hook, text } => {
                HookNote::of(&hook, text)
            }
            Notice::Redaction { hook, fields } => HookNote::of(
                &hook,
                format!("redacted for this caller: {}", fields.join(", ")),
            ),
            Notice::Failed { hook } => {
                HookNote::of(&hook, "the hook failed; the act's result stands".into())
            }
            Notice::CouldNotStart { hook } => {
                HookNote::of(&hook, "the hook could not start".into())
            }
        });
    }
    let mut work = Vec::new();
    let mut proposals = Vec::new();
    for owed in point.owed {
        match owed {
            Owed::Propose { hook, .. } if forwarded => notes.push(HookNote::of(
                &hook,
                "the hook's proposal was not taken: a hook proposes no rows after a forwarded act"
                    .into(),
            )),
            Owed::Propose { hook, .. } if !judged.verb.is_write() => notes.push(HookNote::of(
                &hook,
                "the hook's proposal was not taken: a hook proposes no rows after a read".into(),
            )),
            Owed::Propose { hook, rows } => {
                if rows.wants.is_empty() && rows.expects.is_empty() && rows.uses.is_empty() {
                    continue;
                }
                if let Some(pack) = hooks
                    .iter()
                    .find(|h| h.decl.name == hook)
                    .map(|h| h.owner.clone())
                {
                    let view = hook_views.get(&hook).cloned().unwrap_or_default();
                    proposals.push(HookProposal {
                        pack,
                        hook,
                        batch: rows,
                        served: view.served,
                        served_places: view.served_places,
                        shown: view.shown,
                        sources: view.sources,
                        floor: view.floor,
                    });
                }
            }
            Owed::Enqueue { hook, .. } if forwarded => notes.push(HookNote::of(&hook, "the hook's enqueued call was not taken: a hook enqueues no work after a forwarded act".into())),
            Owed::Enqueue { hook, verb, input } => {
                // One piece of work for each enqueued call of each act: the act's id, the hook, the call's number.
                let key = [judged.call.0.to_stored().as_slice(), hook.as_str().as_bytes(), &(work.len() as u32).to_be_bytes()].concat();
                let pack = hooks.iter().find(|h| h.decl.name == hook).map(|h| h.owner.clone());
                work.extend(pack.map(|pack| HookWork { pack, hook, piece: core_pack_api::EnqueueWork { kind: verb, key, bytes: input } }));
            }
        }
    }
    (point.bytes, work, proposals)
}

/// Rows proposed by a hook after a write verb (`HookOutcome::Propose(Batch)`), kept beside the
/// owning pack and what that hook's narrowed view was served so `compose_proposals` can judge
/// every write before it joins the act's commit batch.
pub(crate) struct HookProposal {
    pub pack: Name,
    pub hook: Name,
    pub batch: Batch,
    pub served: Vec<RowKey>,
    pub served_places: Vec<Place>,
    pub shown: Vec<Shown>,
    pub sources: Sources,
    pub floor: Option<Readers>,
}

pub(super) struct ProposalContext<'a> {
    pub read: &'a ReadState,
    pub flight: &'a Flight,
    pub judged: &'a Judged,
    pub body_batch: &'a Batch,
    pub body_shown: &'a [Shown],
    pub body_sources: &'a Sources,
    pub body_served: &'a [RowKey],
    pub floor: Option<&'a Readers>,
    pub allowed_pattern: Option<&'a Name>,
    pub active_cut: Option<&'a super::run_cut::ActiveCut>,
    pub times: Times,
}

fn first_secret_pattern_of_proposal(batch: &Batch, allowed: Option<&Name>) -> Option<Name> {
    for want in &batch.wants {
        let hit = match want {
            Want::Put(d) => core_secret::scan::first_pattern_in_stored(&d.key.key, allowed)
                .or_else(|| core_secret::scan::first_pattern_in_stored(&d.body, allowed)),
            Want::Delete(key) => core_secret::scan::first_pattern_in_stored(&key.key, allowed),
            Want::Owe { key, .. } => core_secret::scan::first_pattern_in_stored(key, allowed),
        };
        if let Some(pattern) = hit {
            return Some(pattern);
        }
    }
    None
}

fn expectations_hold(view: &dyn View, batch: &Batch) -> bool {
    batch.expects.iter().all(|exp| match exp.is {
        Expected::Absent => view.get(&exp.key).is_none(),
        Expected::Present => view.get(&exp.key).is_some(),
        Expected::Version(ver) => view.get(&exp.key).is_some_and(|row| row.version() == ver),
    })
}

fn batch_written_keys(batch: &Batch) -> impl Iterator<Item = &RowKey> {
    batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) => Some(&d.key),
        Want::Delete(key) => Some(key),
        Want::Owe { .. } => None,
    })
}

fn touches_occupied(batch: &Batch, occupied: &BTreeSet<RowKey>) -> bool {
    batch_written_keys(batch)
        .chain(batch.expects.iter().map(|e| &e.key))
        .any(|key| occupied.contains(key))
}

fn validate_one_proposal(
    cx: &ProposalContext<'_>,
    proposal: HookProposal,
    occupied: &BTreeSet<RowKey>,
) -> Result<Batch, String> {
    if !proposal.batch.uses.is_empty() {
        return Err("a hook's proposal binds no large bytes".into());
    }
    // Re-check owning pack power on the fresh write-time ReadState (GA-2).
    if !reaches(cx.read, cx.judged, &proposal.pack) {
        return Err("its pack's own Grant does not reach this act".into());
    }
    if let Some(active) = cx.active_cut {
        if active.is_dispatch_seat_fill(cx.flight) {
            return Err("a bound seat fill writes no rows".into());
        }
        super::run_cut::check_write_places(&cx.read.snapshot, active, &proposal.batch)
            .map_err(|r| r.why)?;
    }
    if let Some(pattern) = first_secret_pattern_of_proposal(&proposal.batch, cx.allowed_pattern) {
        return Err(format!("its row holds a value of the pattern {pattern}"));
    }
    if touches_occupied(&proposal.batch, occupied) {
        return Err("it touches a key already written by this act".into());
    }
    if !expectations_hold(&cx.read.snapshot, &proposal.batch) {
        return Err("an expectation of the proposed batch does not match the current store".into());
    }
    let read_at: Vec<Place> = std::iter::once(cx.judged.input.place)
        .chain(proposal.served_places.iter().copied())
        .collect();
    let within = match &cx.judged.power.reach {
        core_grant::Reach::Vault => crate::commit::Within::Read(&read_at),
        core_grant::Reach::At(judged_at) => crate::commit::Within::Judged(judged_at),
    };
    let own_act = match &cx.judged.actor {
        crate::judge::ProvedActor::Pack(pack) => *pack == proposal.pack,
        crate::judge::ProvedActor::Carried { chain, .. } => {
            let own = core_decls::grant::pack_holder(&proposal.pack);
            !chain.is_empty() && chain.iter().all(|h| *h == own)
        }
        _ => false,
    };
    crate::commit::check_side_rows_over(
        &cx.read.snapshot,
        within,
        &proposal.pack,
        &cx.judged.verb,
        &proposal.batch,
        &cx.read.tables,
        &|key| proposal.served.contains(key),
        &MadeByMemory::default(),
        cx.times.recording,
        &cx.judged.readers,
        own_act,
    )
    .map_err(|r| r.why)?;
    let kept_act = crate::commit::KeptAct {
        place: cx.judged.input.place,
        destination: match cx.judged.verb.shows_to {
            core_pack_api::ShownTo::Caller => None,
            core_pack_api::ShownTo::Input { .. } => {
                Some((&cx.judged.audience.destination, &cx.judged.audience.readers))
            }
        },
        people: Some(&cx.read.folded.people),
    };
    let all_shown: Vec<Shown> = cx
        .body_shown
        .iter()
        .cloned()
        .chain(proposal.shown.iter().cloned())
        .collect();
    let all_served: Vec<&RowKey> = cx
        .body_served
        .iter()
        .chain(proposal.served.iter())
        .collect();
    let all_sources = match (cx.body_sources, &proposal.sources) {
        (Sources::Proved(body), Sources::Proved(hook)) => {
            let mut combined = Vec::with_capacity(body.len() + hook.len());
            combined.extend(body.iter().cloned());
            combined.extend(hook.iter().cloned());
            Sources::Proved(combined)
        }
        _ => Sources::Unproved,
    };
    crate::commit::check_kept_rows_over(
        &cx.read.snapshot,
        &kept_act,
        &proposal.batch,
        &all_shown,
        &all_sources,
        &all_served,
    )
    .and_then(|()| {
        super::hands::refuse_body_drafts_naming_readers(
            cx.flight,
            &cx.read.snapshot,
            &proposal.batch,
        )
    })
    .map_err(|r| r.why)?;
    let effective_floor = Readers::meet_fields(cx.floor, proposal.floor.as_ref());
    let writer = cx.judged.actor.holder().person_id();
    let stamped = crate::commit::with_served_floor(
        &cx.read.snapshot,
        &cx.read.tables.kinds,
        proposal.batch,
        effective_floor.as_ref(),
        writer,
    )
    .map_err(|r| r.why)?;
    core_replica::deletes_that_travel(
        &cx.read.snapshot,
        &cx.read.tables.kinds,
        stamped,
        cx.times.recording,
    )
    .map_err(|r| r.why)
}

/// Validates each after-hook proposal under the hook's owning pack power, kind ownership, place
/// reach, scope, secrecy, and served-floor rules, returning the atomic composed batch.
/// Unauthorized proposals are dropped and recorded as notes (when no served floor suppresses
/// notes) without refusing the outer act (PK21).
pub(super) fn compose_proposals(
    cx: &ProposalContext<'_>,
    proposals: Vec<HookProposal>,
    notes: &mut Vec<HookNote>,
) -> Batch {
    if proposals.is_empty() {
        return Batch::new();
    }
    let mut occupied: BTreeSet<RowKey> = batch_written_keys(cx.body_batch).cloned().collect();
    let mut out = Batch::new();
    for proposal in proposals {
        let hook = proposal.hook.clone();
        match validate_one_proposal(cx, proposal, &occupied) {
            Ok(accepted) => {
                occupied.extend(batch_written_keys(&accepted).cloned());
                out = out.and(accepted);
            }
            Err(why) => {
                if cx.floor.is_none() {
                    notes.push(HookNote::of(
                        &hook,
                        format!("the hook's proposal was not taken: {why}"),
                    ));
                }
            }
        }
    }
    out
}

/// A call a hook after the verb enqueued (`HookOutcome::Enqueue { verb, input }`; needs G177 and BUDGET-N2), as
/// one piece of work of the hook's OWN pack: `verb` is a kind of work that pack declared (`WorkDecl`), whose
/// entry is the verb of that name, and `input` is the work's bytes. It is made in the commit of the act the hook
/// ran after: the work never lands without the act (the act may land without the work, with a note, when the
/// enqueue is not taken: `work::batch_of_hooks`); the core then runs the entry ONCE, as the
/// pack's own act at the place of that act, under the pack's own Grant, held by Check-in as its class says.
/// After a READ it is made the same way, in the read's commit (the packs' needs RANK-N1, CE1-N1): the read stays a
/// read, its answer is the body's, and the work is the pack's own act later. A hook after a read that declares
/// `OutcomeKind::Enqueue` is handed `result: None`: the read's answer never reaches the work's bytes, which keep no
/// sources an erase could follow.
/// It can NOT: name a verb that is not a kind of work of the hook's own pack; be enqueued before a verb; hand the
/// entry anything but the bytes the hook gave (`WorkTry::bytes`); refuse the act it ran after (a call that is not
/// taken is a note on that act).
pub(crate) struct HookWork {
    pub pack: Name,
    pub hook: Name,
    pub piece: core_pack_api::EnqueueWork,
}

/// Maps each [`HostMoment`] to its canonical verb name (ARCH-0080 section 5).
pub fn host_moment_verb(moment: HostMoment) -> Name {
    match moment {
        HostMoment::TurnGenerate => Name::new("host.turn.generate"),
        HostMoment::SessionOpen => Name::new("host.session.open"),
        HostMoment::SessionClose => Name::new("host.session.close"),
        HostMoment::Compact => Name::new("host.compact"),
        HostMoment::Wake => Name::new("host.wake"),
        HostMoment::BudgetHit => Name::new("host.budget.hit"),
    }
}

/// Request to fire a host lifecycle moment through the Gate.
#[derive(Clone, Debug)]
pub struct HostMomentReq {
    pub moment: HostMoment,
    pub phase: Phase,
    pub place: Place,
    pub actor: Holder,
    pub for_whom: Holder,
    pub call_tag: Vec<u8>,
    pub args: Vec<u8>,
    pub result: Option<Vec<u8>>,
}

/// Outcome of firing a host lifecycle moment through the Gate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostMomentOutcome {
    pub receipt: Option<ReceiptId>,
    pub skipped: Option<String>,
    pub notes: Vec<HookNote>,
    pub enqueued: usize,
    pub rewritten_args: Option<Vec<u8>>,
}

fn host_moment_reach(
    read: &ReadState,
    verb_decl: &core_pack_api::VerbDecl,
    verb_name: &Name,
    owner: &Name,
    place: Place,
) -> Option<crate::judge::Power> {
    if !read.verbs.runs_here(owner) {
        return None;
    }
    let actor = crate::judge::ProvedActor::Pack(owner.clone());
    let reach = core_grant::Reach::At(place);
    let run_before_power = core_pack::hooks::run_before(verb_name);
    let read_power = core_pack_api::decls::grant::powers::READ;
    crate::judge::judge_power_under(
        read,
        verb_decl,
        &run_before_power,
        reach.clone(),
        &actor,
        None,
        &place,
    )
    .or_else(|_| {
        crate::judge::judge_power_under(read, verb_decl, &read_power, reach, &actor, None, &place)
    })
    .ok()
}

impl Gate {
    /// Each host moment and phase observed by an installed hook, in first firing order.
    pub fn active_host_moments(&self) -> Vec<(HostMoment, Phase)> {
        let mut active = Vec::new();
        for hook in &self.tables.hooks {
            // The declaration tables include linked packs even before installation.
            if let HookAt::Host { moment, phase } = hook.decl.at
                && self.verbs.runs_here(&hook.owner)
                && !active.contains(&(moment, phase))
            {
                active.push((moment, phase));
            }
        }
        active
    }

    /// Proves a caller presenting a signed key for a host lifecycle moment using the Gate's
    /// standard challenge verification (`judge::prove_actor`).
    pub fn prove_host_moment_actor(
        &self,
        call: crate::types::CallId,
        verb: Name,
        place: Place,
        presented: core_people::Presented,
        asked: Times,
        times: Times,
    ) -> Result<Holder, Refusal> {
        let challenge = self.challenge_for(call, asked);
        let read = self.read_state(times);
        let req = crate::types::CallReq {
            call,
            verb,
            input: Vec::new(),
            presented,
            for_whom: None,
            place,
        };
        let proved = crate::judge::prove_actor(&read, &req, &Origin::Host, &challenge)?;
        Ok(proved.holder())
    }

    /// Fires a host lifecycle moment (`TurnGenerate`, `SessionOpen`, `SessionClose`,
    /// `Compact`, `Wake`, or `BudgetHit`) for installed compiled and sandboxed hooks.
    ///
    /// Fast no-op when zero hooks match (writes no commit). Every invoked hook must
    /// run on this machine and hold a Grant reaching `req.place`; `Compact` in
    /// `Phase::Before` can never skip (ARCH-0080 section 5).
    pub fn fire_host_moment(
        &mut self,
        req: HostMomentReq,
        times: Times,
    ) -> Result<HostMomentOutcome, Refusal> {
        let any_matching = self.tables.hooks.iter().any(|h| {
            matches!(
                h.decl.at,
                HookAt::Host { moment, phase } if moment == req.moment && phase == req.phase
            )
        });
        if !any_matching {
            return Ok(HostMomentOutcome::default());
        }
        let read = self.read_state(times);
        let class = match req
            .actor
            .as_person()
            .and_then(|p| read.folded.people.kind(&p))
        {
            Some(PersonKind::Human) => ActorClass::Human,
            Some(PersonKind::Agent) => ActorClass::Agent,
            None => ActorClass::System,
        };
        let hooks: Vec<HookEntry> = read
            .tables
            .hooks
            .iter()
            .filter(|h| {
                matches!(
                    h.decl.at,
                    HookAt::Host { moment, phase } if moment == req.moment && phase == req.phase
                ) && fires_for(&h.decl, class)
            })
            .cloned()
            .collect();
        if hooks.is_empty() {
            return Ok(HostMomentOutcome::default());
        }

        let verb_name = host_moment_verb(req.moment);
        let phase_tag = match req.phase {
            Phase::Before => b":before".as_slice(),
            Phase::After => b":after".as_slice(),
        };
        let subject = [req.call_tag.as_slice(), phase_tag].concat();
        let call_id = crate::tick::core_call(&verb_name, &subject, times.recording);
        let moment_verb_decl = core_pack_api::VerbDecl::read(
            verb_name.clone(),
            Name::new("core.bytes"),
            Name::new("core.bytes"),
        );

        let mut current_args = req.args;
        let mut rewritten_args = None;
        let mut skipped = None;
        let mut notes = Vec::new();
        let mut work = Vec::new();

        for hook in &hooks {
            let Some(power) =
                host_moment_reach(&read, &moment_verb_decl, &verb_name, &hook.owner, req.place)
            else {
                notes.push(not_reached(hook));
                continue;
            };
            let Some(body) = hook_body_here(self, &read, &hook.owner) else {
                notes.push(HookNote::of(
                    &hook.decl.name,
                    "the hook could not start".into(),
                ));
                continue;
            };
            let scope = ScopeValue::nothing(req.actor.id, read.times.authority);
            let settings = match crate::judge::settings_in_force(
                &read,
                &hook.owner,
                &power.chain,
                req.for_whom.person_id(),
            ) {
                Ok(settings) => settings,
                Err(refusal) => {
                    if req.phase == Phase::Before && blocks(&hook.decl) {
                        notes.push(HookNote::of(
                            &hook.decl.name,
                            format!("the blocking hook failed: {}", refusal.why),
                        ));
                        if req.moment != HostMoment::Compact {
                            skipped = Some(refusal.why);
                        }
                        break;
                    }
                    notes.push(HookNote::of(
                        &hook.decl.name,
                        "the hook failed; it declares no outcome that stops, so the moment goes on"
                            .into(),
                    ));
                    continue;
                }
            };
            let cx = core_pack_api::ActContext {
                actor: req.actor,
                for_whom: req.for_whom,
                place: req.place,
                settings,
                at: times.recording,
                act: call_id.0,
                scope: scope.clone(),
            };
            let point = HookPoint {
                verb: verb_name.clone(),
                phase: req.phase,
                args: current_args.clone(),
                result: req.result.clone(),
            };
            let run = match body {
                HookBody::Compiled(body) => {
                    let view = NarrowedView::new(
                        &read,
                        BodyOf::Pack(hook.owner.clone()),
                        Reader::Value(scope),
                        Vec::new(),
                    );
                    body.hook(&hook.decl.name, &cx, &view, &point)
                        .and_then(|outcomes| {
                            if view.served_floor().is_some() {
                                return Err(Refusal::new(
                                    crate::words::NOT_AVAILABLE_HERE,
                                    "a host moment hook may not serve scoped rows",
                                ));
                            }
                            core_pack_api::check_outcomes(&hook.decl, &outcomes)?;
                            Ok(outcomes)
                        })
                }
                HookBody::Sandboxed(code) => super::nested::sandboxed::run_sandboxed_hook(
                    self, &read, hook, code, &cx, &point,
                ),
            };
            let outcomes = match run {
                Ok(outcomes) => outcomes,
                Err(refusal) => {
                    if req.phase == Phase::Before && blocks(&hook.decl) {
                        notes.push(HookNote::of(
                            &hook.decl.name,
                            format!("the blocking hook failed: {}", refusal.why),
                        ));
                        if req.moment != HostMoment::Compact {
                            skipped = Some(refusal.why);
                        }
                        break;
                    }
                    notes.push(HookNote::of(
                        &hook.decl.name,
                        "the hook failed; it declares no outcome that stops, so the moment goes on"
                            .into(),
                    ));
                    continue;
                }
            };

            match req.phase {
                Phase::Before => {
                    let mut stop_chain = false;
                    for outcome in outcomes {
                        match outcome {
                            HookOutcome::Continue => {}
                            HookOutcome::AddNote(text) => {
                                notes.push(HookNote::of(&hook.decl.name, text));
                            }
                            HookOutcome::Rewrite(bytes) => {
                                current_args = bytes.clone();
                                rewritten_args = Some(bytes);
                            }
                            HookOutcome::Skip { reason } => {
                                if req.moment == HostMoment::Compact {
                                    notes.push(HookNote::of(
                                        &hook.decl.name,
                                        "a hook before compaction may not skip it; skip ignored"
                                            .into(),
                                    ));
                                } else if blocks(&hook.decl) {
                                    skipped = Some(reason);
                                    stop_chain = true;
                                    break;
                                }
                            }
                            HookOutcome::Ask { question } => {
                                notes.push(HookNote::of(&hook.decl.name, question.clone()));
                                if req.moment != HostMoment::Compact && blocks(&hook.decl) {
                                    skipped = Some(question);
                                    stop_chain = true;
                                    break;
                                }
                            }
                            HookOutcome::Annotate(_)
                            | HookOutcome::Redact { .. }
                            | HookOutcome::Propose(_)
                            | HookOutcome::Enqueue { .. } => {}
                        }
                    }
                    if stop_chain {
                        break;
                    }
                }
                Phase::After => {
                    for outcome in outcomes {
                        match outcome {
                            HookOutcome::Continue => {}
                            HookOutcome::AddNote(text) | HookOutcome::Annotate(text) => {
                                notes.push(HookNote::of(&hook.decl.name, text));
                            }
                            HookOutcome::Redact { fields } => {
                                notes.push(HookNote::of(
                                    &hook.decl.name,
                                    format!("redacted: {}", fields.join(", ")),
                                ));
                            }
                            HookOutcome::Enqueue { verb, input } => {
                                let key = [
                                    call_id.0.to_stored().as_slice(),
                                    hook.decl.name.as_str().as_bytes(),
                                    &(work.len() as u32).to_be_bytes(),
                                ]
                                .concat();
                                work.push(HookWork {
                                    pack: hook.owner.clone(),
                                    hook: hook.decl.name.clone(),
                                    piece: core_pack_api::EnqueueWork {
                                        kind: verb,
                                        key,
                                        bytes: input,
                                    },
                                });
                            }
                            HookOutcome::Propose(_)
                            | HookOutcome::Rewrite(_)
                            | HookOutcome::Skip { .. }
                            | HookOutcome::Ask { .. } => {
                                notes.push(HookNote::of(
                                    &hook.decl.name,
                                    "unsupported host moment outcome".into(),
                                ));
                            }
                        }
                    }
                }
            }
        }

        let allowed = super::pattern_scan_allows(&read);
        let mut work_batch = Batch::new();
        let mut enqueued = 0usize;
        if !work.is_empty() {
            for item in &work {
                let source = super::work::HookSource {
                    place: req.place,
                    act: call_id.0,
                    actor: req.actor,
                };
                let made = super::work::batch_of_hooks(
                    self,
                    &read,
                    source,
                    std::slice::from_ref(item),
                    allowed.as_ref(),
                    times,
                    &mut notes,
                );
                if !made.is_empty() {
                    enqueued += 1;
                    work_batch = work_batch.and(made);
                }
            }
        }
        let scanned_notes: Vec<HookNote> =
            notes.iter().map(|n| n.scanned(allowed.as_ref())).collect();
        let mut commit = crate::tick::CoreCommit::new(self, verb_name.clone(), &subject);
        commit.place = req.place;
        commit.actor = req.actor;
        let mut batch = work_batch;
        if !scanned_notes.is_empty() {
            let measurement = super::measurement::Measurement {
                call: call_id,
                verb: verb_name,
                hooks: scanned_notes.clone(),
                served: Vec::new(),
            };
            batch = batch.put(core_rows::store::Draft::of(
                super::measurement::measurement_key(&call_id),
                crate::kinds::KIND_MEASUREMENT,
                req.place,
                &measurement,
            ));
        }
        commit = commit.batch(batch);
        let done = crate::tick::land(self, commit, times)?;
        Ok(HostMomentOutcome {
            receipt: Some(done.receipt.id),
            skipped,
            notes: scanned_notes,
            enqueued,
            rewritten_args,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::measurement::read_measurement;
    use crate::call::tests::{
        MEMO, NOTES_WRITE, ann, at, bench_on, done, give, id, record, req, text_frame, world,
    };
    use crate::call::{admit, judge_flight};
    use crate::core_body::part_a::memory::PutRecordInput;
    use crate::judge::{FirstProof, pack_holder};
    use crate::tick::CoreCommit;
    use crate::walk::verbs::verbs;
    use core_memory::{Lineage, SourceMark, lineage_draft};
    use core_pack_api::HostMoment::{Compact, SessionClose, SessionOpen, TurnGenerate, Wake};
    use core_pack_api::OutcomeKind::{
        AddNote, Annotate, Continue, Enqueue, Propose, Rewrite, Skip,
    };
    use core_pack_api::Phase::{After, Before};
    use core_pack_api::{
        ActInput, Answer, BodyForm, Declaration, HookAt, HookDecl, HookOutcome, OutcomeKind,
        VerbPattern, VerbSelector, Version,
    };
    use core_rows::conversation::{
        ConversationBody, ConversationId, PORT_CONVERSATION_KEEPER, TABLE_CONVERSATION,
        conversation_key,
    };
    use core_rows::memory::TABLE_RECORD;
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Draft, Expected, KindDecl, ReaderRule, Shape};
    use core_scope::reader::Source as ReaderSource;
    use core_store::Store;

    fn host(
        name: Name,
        moment: HostMoment,
        phase: Phase,
        priority: i32,
        kinds: &[OutcomeKind],
    ) -> HookDecl {
        HookDecl {
            name,
            at: HookAt::Host { moment, phase },
            actors: Vec::new(),
            priority,
            outcomes: std::iter::once(Continue)
                .chain(kinds.iter().cloned())
                .collect(),
        }
    }

    fn after_write(pack: Name, hook: Name, kind: KindDecl) -> Declaration {
        let mut decl = Declaration::new(pack, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        decl.kinds = vec![kind];
        decl.grant_asked.powers.insert(NOTES_WRITE);
        decl.hooks = vec![HookDecl {
            name: hook,
            at: HookAt::After(VerbSelector {
                verbs: vec![VerbPattern::Exact(NOTES_WRITE)],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![Continue, Propose],
        }];
        decl
    }

    fn proposals(gate: &mut Gate, text: &str) -> (ReadState, Flight, Judged, Vec<HookProposal>) {
        let input = req("check-hooks", NOTES_WRITE, text_frame(text), None);
        let flight = admit(gate, input, Origin::Host, FirstProof::default(), at(30))
            .unwrap_or_else(|a| panic!("{a:?}"));
        let read = gate.read_state(at(30));
        let judged = judge_flight(gate, &read, &flight, true).expect("judged");
        let (_, _, proposals) = after(
            gate,
            &judged,
            &flight.input,
            b"written".to_vec(),
            false,
            None,
            &mut Vec::new(),
            &mut None,
        );
        (read, flight, judged, proposals)
    }

    fn conv_batch(tag: &str, stamped_level: u8, place: Place) -> (RowKey, Batch) {
        let cid = ConversationId::of(&[tag.as_bytes()]);
        let key = conversation_key(cid);
        let body = ConversationBody {
            person: ann().0,
            at: Moment(1),
            level: stamped_level,
            within: None,
            kept: Vec::new(),
        };
        let draft = Draft::in_form(key.clone(), TABLE_CONVERSATION, place, &body)
            .expect("conversation draft encodes");
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(draft);
        (key, batch)
    }

    fn hook_text_arg(args: &[u8]) -> String {
        let frame: ActInput = postcard::from_bytes(args).expect("frame decodes");
        postcard::from_bytes(&frame.args).expect("text decodes")
    }

    #[test]
    fn hold_b286501b_after_hook_sources_enforced_when_body_sources_empty() {
        let pack = Name::new("keeper");
        let src_kind = Name::new("keeper.src");
        let hook_name = Name::new("keeper.after_write");
        let kind = KindDecl::new(src_kind.clone(), src_kind.clone(), Shape::Table);
        let decl = after_write(pack.clone(), hook_name.clone(), kind);
        let src_key = RowKey::new(src_kind.clone(), b"unproved".to_vec());
        let conv_tag = "hook-unproved-kept";
        let source = src_key.clone();
        let body = Arc::new(verbs(decl.pin(), |_| Ok(Answer::default())).with_hook(
            move |_, cx, view, _| {
                assert!(view.get(&source).is_some());
                Ok(vec![HookOutcome::Propose(
                    conv_batch(conv_tag, level::PRIVATE, cx.place).1,
                )])
            },
        ));
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(&mut gate, "give-keeper", pack_holder(&pack), &[NOTES_WRITE]);

        // Plant a row whose lineage names an Unknown source so view.sources() is Sources::Unproved.
        let mut lineage = Lineage::default();
        lineage.sources.insert(
            RowKey::new(src_kind.clone(), b"missing-origin".to_vec()),
            SourceMark::Unknown,
        );
        let setup = Batch::new()
            .put(Draft::of(
                src_key.clone(),
                src_kind,
                world(),
                &"derived".to_string(),
            ))
            .put(lineage_draft(&src_key, world(), &lineage));
        let setup_commit =
            CoreCommit::new(&gate, Name::new("test.setup"), b"keeper-src").batch(setup);
        crate::tick::land(&mut gate, setup_commit, at(25)).expect("setup batch applies");

        let (read, flight, judged, proposed) = proposals(&mut gate, "direct");
        assert_eq!(proposed.len(), 1);
        assert_eq!(proposed[0].sources, Sources::Unproved);

        // Isolate the keeper's sources from any sources known to the body.
        let empty_body_batch = Batch::new();
        let empty_sources = Sources::Proved(Vec::new());
        let cx = ProposalContext {
            read: &read,
            flight: &flight,
            judged: &judged,
            body_batch: &empty_body_batch,
            body_shown: &[],
            body_sources: &empty_sources,
            body_served: &[],
            floor: None,
            allowed_pattern: None,
            active_cut: None,
            times: at(30),
        };
        let restricted_sources = Sources::Proved(vec![ReaderSource {
            shown: Shown {
                row: id("restricted-src"),
                place: world(),
                written: Moment(1),
                level: level::RESTRICTED,
            },
            to: None,
        }]);
        for (sources, level, reason) in [
            (Sources::Unproved, level::PRIVATE, Some("unproved")),
            (Sources::Unproved, level::SEALED, None),
            (restricted_sources, level::PRIVATE, Some("below band")),
        ] {
            let proposal = HookProposal {
                pack: pack.clone(),
                hook: hook_name.clone(),
                batch: conv_batch("proposal", level, world()).1,
                served: Vec::new(),
                served_places: Vec::new(),
                shown: Vec::new(),
                sources,
                floor: None,
            };
            let result = validate_one_proposal(&cx, proposal, &BTreeSet::new());
            match reason {
                None => {
                    result.expect("permitted seal");
                }
                Some(why) => assert!(result.expect_err("disallowed disclosure").contains(why)),
            }
        }

        let (_, rec) = done(gate.call(
            req("hook-src-e2e", NOTES_WRITE, text_frame("e2e-ok"), None),
            at(40),
        ));
        let conv_key = conversation_key(ConversationId::of(&[conv_tag.as_bytes()]));
        assert!(
            gate.store.snapshot().get(&conv_key).is_none(),
            "unproved-source after-hook kept proposal must not commit"
        );
        let m = read_measurement(&gate.store.snapshot(), &rec.call)
            .expect("dropped proposal must be noted");
        assert!(
            m.hooks
                .iter()
                .any(|n| n.hook == hook_name && n.note.contains("proposal was not taken")),
            "expected drop note: {m:?}"
        );
    }

    #[test]
    fn hold_b286501b_multi_propose_hook_keeps_view_snapshot_for_all_proposals() {
        let pack = Name::new("multi");
        let item_kind = Name::new("multi.item");
        let hook_name = Name::new("multi.after_write");
        let kind = KindDecl::new(item_kind.clone(), item_kind.clone(), Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace);
        let mut decl = after_write(pack.clone(), hook_name, kind);
        decl.grant_asked
            .powers
            .insert(core_decls::grant::powers::READ);
        let key = |name: &str| RowKey::new(item_kind.clone(), name.as_bytes().to_vec());
        let [item1, item2, out1, out2, ok_first] =
            ["item1", "item2", "out1", "out2", "ok_first"].map(key);
        let rec_key = RowKey::by_id(TABLE_RECORD, core_memory::record_id(&MEMO, b"restricted").0);
        let bad_conv_tag = "multi-second-bad-conv";
        let keys = [(item1.clone(), out1.clone()), (item2.clone(), out2.clone())];
        let restricted = rec_key.clone();
        let first = ok_first.clone();
        let kind = item_kind.clone();
        let body = Arc::new(verbs(decl.pin(), |_| Ok(Answer::default())).with_hook(
            move |_, cx, view, point| {
                let draft = |key: &RowKey, text: String| {
                    Draft::of(key.clone(), kind.clone(), cx.place, &text)
                };
                if hook_text_arg(&point.args) == "both-update" {
                    return Ok(keys
                        .iter()
                        .enumerate()
                        .map(|(i, (item, out))| {
                            assert!(view.get(item).is_some());
                            HookOutcome::Propose(
                                Batch::new()
                                    .put(draft(item, format!("updated-{}", i + 1)))
                                    .put(draft(out, format!("new-{}", i + 1))),
                            )
                        })
                        .collect());
                }
                assert!(view.get(&restricted).is_some());
                Ok(vec![
                    HookOutcome::Propose(Batch::new().put(draft(&first, "first-ok".into()))),
                    HookOutcome::Propose(conv_batch(bad_conv_tag, level::PRIVATE, cx.place).1),
                ])
            },
        ));
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(
            &mut gate,
            "give-multi",
            pack_holder(&pack),
            &[NOTES_WRITE, core_decls::grant::powers::READ],
        );

        let owner_readers = Readers::named([ann().0]);
        let setup = Batch::new()
            .put(
                Draft::of(
                    item1.clone(),
                    item_kind.clone(),
                    world(),
                    &"init-1".to_string(),
                )
                .with_readers(Some(owner_readers.clone())),
            )
            .put(
                Draft::of(item2.clone(), item_kind, world(), &"init-2".to_string())
                    .with_readers(Some(owner_readers.clone())),
            );
        let setup_commit =
            CoreCommit::new(&gate, Name::new("test.setup"), b"multi-items").batch(setup);
        crate::tick::land(&mut gate, setup_commit, at(25)).expect("setup batch applies");
        let put_restricted = PutRecordInput {
            kind: MEMO,
            level: level::RESTRICTED,
            ..record("restricted secret", b"restricted")
        };
        let put_frame = proofs_host::openings::at(world(), &put_restricted).encode();
        done(gate.call(
            req(
                "put-restricted-record",
                Name::new("memory.put_record"),
                put_frame,
                None,
            ),
            at(26),
        ));
        assert!(gate.store.snapshot().get(&rec_key).is_some());

        let (_, _, _, proposed) = proposals(&mut gate, "both-update");
        let [first, second] = proposed.as_slice() else {
            panic!("expected two proposals")
        };
        assert!(first.served.contains(&item1) && first.served.contains(&item2));
        assert_eq!(first.served, second.served);
        assert_eq!(first.served_places, second.served_places);
        assert_eq!(first.shown, second.shown);
        assert_eq!(first.sources, second.sources);
        assert_eq!(first.floor, Some(owner_readers.clone()));
        assert_eq!(first.floor, second.floor);

        let write = |gate: &mut Gate, text: &str, ms| {
            done(gate.call(req(text, NOTES_WRITE, text_frame(text), None), at(ms)));
            gate.store.snapshot()
        };
        let snap = write(&mut gate, "both-update", 40);
        for (item, out, number) in [(item1, out1, 1), (item2, out2, 2)] {
            assert_eq!(
                snap.get(&item).and_then(|r| r.read::<String>()),
                Some(format!("updated-{number}"))
            );
            let row = snap.get(&out).expect("created output");
            assert_eq!(row.read::<String>(), Some(format!("new-{number}")));
            assert_eq!(row.readers, Some(owner_readers.clone()));
        }
        let snap = write(&mut gate, "second-kept-violation", 50);
        assert_eq!(
            snap.get(&ok_first).and_then(|r| r.read::<String>()),
            Some("first-ok".into())
        );
        let bad_conv_key = conversation_key(ConversationId::of(&[bad_conv_tag.as_bytes()]));
        assert!(
            snap.get(&bad_conv_key).is_none(),
            "second proposal must still enforce shown/sources and refuse PRIVATE kept row after reading RESTRICTED"
        );
    }

    #[test]
    fn b8_host_moments_active_list_empty_by_default_and_tracks_installed_hooks() {
        let plain = bench_on(Store::open_in_memory(), None);
        assert!(plain.active_host_moments().is_empty());

        let mut decl = Declaration::new(Name::new("observer"), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.hooks = vec![
            host(Name::new("observer.open"), SessionOpen, Before, 4, &[]),
            host(Name::new("observer.wake"), Wake, After, 3, &[]),
            host(Name::new("observer.again"), SessionOpen, Before, 2, &[]),
            host(Name::new("observer.opened"), SessionOpen, After, 1, &[]),
        ];
        let body = Arc::new(
            verbs(decl.pin(), |_| panic!("observer has no verbs"))
                .with_hook(|_, _, _, _| Ok(vec![HookOutcome::Continue])),
        );
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        Arc::make_mut(&mut gate.tables)
            .hooks
            .push(core_pack::HookEntry {
                owner: Name::new("uninstalled"),
                decl: host(Name::new("observer.gone"), Wake, Before, 0, &[]),
                tie: core_pack_api::ContentHash::of(b"observer"),
            });
        assert_eq!(
            gate.read_view().active_host_moments(),
            gate.active_host_moments()
        );
        assert_eq!(
            gate.active_host_moments(),
            [
                (HostMoment::SessionOpen, Phase::Before),
                (HostMoment::Wake, Phase::After),
                (HostMoment::SessionOpen, Phase::After),
            ]
        );
    }

    #[test]
    fn b8_host_moments_fire_compiled_hooks_with_grant_check_receipt_and_enqueue() {
        use crate::call::tests::args_frame;
        use crate::tick::TickBudget;
        use core_decls::grant::{Give, GrantKind, Reach, powers};
        use core_pack_api::{Callers, EffectDecl, Undo, VerbDecl, WorkDecl};
        use std::sync::Mutex;

        let granted_pack = Name::new("moments");
        let work_verb = Name::new("moments.followup");
        let work_form = Name::new("moments.form");
        let open_hi = Name::new("moments.open_hi");
        let open_lo = Name::new("moments.open_lo");
        let close_h = Name::new("moments.close");
        let wake_before = Name::new("moments.wake_before");
        let turn_gen = Name::new("moments.turn_gen");
        let compact_before = Name::new("moments.compact_before");

        let work_effect = Name::new("moments.work");
        let mut decl = Declaration::new(granted_pack.clone(), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.effects = vec![EffectDecl {
            name: work_effect.clone(),
            guarded: false,
        }];
        decl.verbs = vec![VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                work_verb.clone(),
                work_form.clone(),
                work_form,
                core_decls::checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
                &[work_effect],
            )
        }];
        decl.work = vec![WorkDecl::new(work_verb.clone())];
        decl.grant_asked.powers.insert(powers::READ);
        decl.grant_asked.powers.insert(work_verb.clone());
        decl.hooks = vec![
            host(open_lo.clone(), SessionOpen, After, 5, &[AddNote]),
            host(open_hi.clone(), SessionOpen, After, 20, &[AddNote, Enqueue]),
            host(close_h.clone(), SessionClose, After, 0, &[Annotate]),
            host(wake_before.clone(), Wake, Before, 10, &[Skip, AddNote]),
            host(
                turn_gen.clone(),
                TurnGenerate,
                Before,
                0,
                &[Rewrite, AddNote],
            ),
            host(compact_before.clone(), Compact, Before, 0, &[AddNote]),
        ];

        let order = Arc::new(Mutex::new(Vec::new()));
        let observed = order.clone();
        let followup = work_verb.clone();
        let (hi, lo) = (open_hi.clone(), open_lo.clone());
        let body = Arc::new(verbs(decl.pin(), |_| Ok(Answer::default())).with_hook(
            move |hook, _, _, _| {
                observed.lock().unwrap().push(hook.clone());
                Ok(if *hook == hi {
                    vec![
                        HookOutcome::AddNote("hi-first".into()),
                        HookOutcome::Enqueue {
                            verb: followup.clone(),
                            input: br#"{"from":"session_open"}"#.to_vec(),
                        },
                    ]
                } else if *hook == lo {
                    vec![HookOutcome::AddNote("lo-second".into())]
                } else if *hook == close_h {
                    vec![HookOutcome::Annotate("closed-cleanly".into())]
                } else if *hook == wake_before {
                    vec![
                        HookOutcome::AddNote("wake-checked".into()),
                        HookOutcome::Skip {
                            reason: "quiet-hours".into(),
                        },
                    ]
                } else if *hook == turn_gen {
                    vec![
                        HookOutcome::AddNote("turn-rewritten".into()),
                        HookOutcome::Rewrite(br#"{"prompt":"rewritten"}"#.to_vec()),
                    ]
                } else if *hook == compact_before {
                    vec![HookOutcome::Skip {
                        reason: "must-not-skip-compact".into(),
                    }]
                } else {
                    vec![HookOutcome::Continue]
                })
            },
        ));
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));

        let blocked = Arc::new(Mutex::new(Vec::new()));
        for (name, hook, priority, ms) in [
            ("ungranted", "ungranted.open", 100, 10),
            ("elsewhere", "elsewhere.open", 90, 11),
        ] {
            let mut other = Declaration::new(Name::new(name), Version::new(1, 0, 0));
            other.body = BodyForm::Compiled;
            other.hooks = vec![host(
                Name::new(hook),
                SessionOpen,
                After,
                priority,
                &[AddNote],
            )];
            let hits = blocked.clone();
            let ungranted =
                verbs(other.pin(), |_| Ok(Answer::default())).with_hook(move |hook, _, _, _| {
                    hits.lock().unwrap().push(hook.clone());
                    Ok(vec![HookOutcome::AddNote("should-not-run".into())])
                });
            gate.bodies.push(Arc::new(ungranted));
            let input = ActInput {
                args: other.encode(),
                ..ActInput::default()
            }
            .encode();
            gate.compiled.push(other);
            let mut install = req(name, core_pack::verbs::INSTALL, input, None);
            install.place = crate::open::vault_place();
            done(gate.call(install, at(ms)));
        }
        for ms in [12, 13] {
            gate.tick(at(ms), TickBudget::default());
        }
        give(
            &mut gate,
            "give-moments",
            pack_holder(&granted_pack),
            &[powers::READ, work_verb],
        );
        let elsewhere = Give::new(
            pack_holder(&Name::new("elsewhere")),
            None,
            [powers::READ].into(),
            Reach::At(Place::whole_world(id("other-world"))),
            GrantKind::Ordinary,
        );
        done(gate.call(
            req(
                "give-elsewhere",
                Name::new("grant.give"),
                args_frame(&elsewhere),
                None,
            ),
            at(21),
        ));

        let actor = Holder::person(ann());
        let mk_req = |moment, phase, tag: &[u8]| HostMomentReq {
            moment,
            phase,
            place: world(),
            actor,
            for_whom: actor,
            call_tag: tag.to_vec(),
            args: br#"{"session":"s1"}"#.to_vec(),
            result: None,
        };

        for (moment, phase, ms) in [
            (SessionOpen, After, 30u64),
            (SessionClose, After, 31),
            (Wake, Before, 32),
            (TurnGenerate, Before, 33),
            (Compact, Before, 34),
        ] {
            let request = mk_req(moment, phase, &ms.to_le_bytes());
            let out = gate.fire_host_moment(request, at(ms)).expect("host moment");
            let snap = gate.store.snapshot();
            let receipt =
                crate::commit::read_receipt(&snap, &out.receipt.expect("receipt")).expect("stored");
            assert_eq!(receipt.verb, host_moment_verb(moment));
            match moment {
                SessionOpen => {
                    assert_eq!(out.enqueued, 1);
                    assert_eq!(out.skipped, None);
                    assert!(blocked.lock().unwrap().is_empty());
                    assert_eq!(*order.lock().unwrap(), [open_hi.clone(), open_lo.clone()]);
                    let measured =
                        read_measurement(&snap, &receipt.call).expect("stored hook notes");
                    for (hook, text) in [(&open_hi, "hi-first"), (&open_lo, "lo-second")] {
                        assert!(
                            measured
                                .hooks
                                .iter()
                                .any(|n| n.hook == *hook && n.note == text)
                        );
                    }
                    for hook in [Name::new("ungranted.open"), Name::new("elsewhere.open")] {
                        assert!(
                            measured
                                .hooks
                                .iter()
                                .any(|n| n.hook == hook && n.note.contains("Grant"))
                        );
                    }
                }
                SessionClose => assert!(out.notes.iter().any(|n| n.note == "closed-cleanly")),
                Wake => assert_eq!(out.skipped.as_deref(), Some("quiet-hours")),
                TurnGenerate => assert_eq!(
                    out.rewritten_args.as_deref(),
                    Some(br#"{"prompt":"rewritten"}"#.as_slice())
                ),
                Compact => {
                    assert_eq!(out.skipped, None);
                    assert!(!out.notes.is_empty());
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn b8_host_moments_zero_hooks_is_noop_and_non_blocking_fails_open() {
        use core_decls::grant::powers;

        let mut plain_gate = bench_on(Store::open_in_memory(), None);
        let seq_before = plain_gate.seq();
        let actor = Holder::person(ann());
        let noop = plain_gate
            .fire_host_moment(
                HostMomentReq {
                    moment: HostMoment::SessionOpen,
                    phase: Phase::After,
                    place: world(),
                    actor,
                    for_whom: actor,
                    call_tag: b"noop".to_vec(),
                    args: b"{}".to_vec(),
                    result: None,
                },
                at(30),
            )
            .expect("zero hooks succeeds");
        assert_eq!(noop.receipt, None);
        assert!(noop.notes.is_empty());
        assert_eq!(plain_gate.seq(), seq_before, "zero hooks writes no commit");

        let pack = Name::new("resilient");
        let failing_hook = Name::new("resilient.fail_first");
        let second_hook = Name::new("resilient.run_second");
        let mut decl = Declaration::new(pack.clone(), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers.insert(powers::READ);
        decl.hooks = vec![
            host(failing_hook.clone(), TurnGenerate, Before, 20, &[AddNote]),
            host(second_hook.clone(), TurnGenerate, Before, 5, &[AddNote]),
        ];
        let failing = failing_hook.clone();
        let second = second_hook.clone();
        let body = Arc::new(verbs(decl.pin(), |_| Ok(Answer::default())).with_hook(
            move |hook, _, _, _| {
                if *hook == failing {
                    Err(Refusal::new(
                        crate::words::NOT_AVAILABLE_HERE,
                        "transient non-blocking failure",
                    ))
                } else if *hook == second {
                    Ok(vec![HookOutcome::AddNote("second-hook-ran".into())])
                } else {
                    Ok(vec![HookOutcome::Continue])
                }
            },
        ));
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(
            &mut gate,
            "give-resilient",
            pack_holder(&pack),
            &[powers::READ],
        );

        let out = gate
            .fire_host_moment(
                HostMomentReq {
                    moment: HostMoment::TurnGenerate,
                    phase: Phase::Before,
                    place: world(),
                    actor,
                    for_whom: actor,
                    call_tag: b"fail-open".to_vec(),
                    args: b"{}".to_vec(),
                    result: None,
                },
                at(35),
            )
            .expect("non-blocking failure fails open");
        assert!(out.receipt.is_some());
        assert_eq!(out.skipped, None);
        assert!(
            out.notes
                .iter()
                .any(|n| n.hook == failing_hook && n.note.contains("failed")),
            "failing non-blocking hook leaves a note: {:?}",
            out.notes
        );
        assert!(
            out.notes
                .iter()
                .any(|n| n.hook == second_hook && n.note == "second-hook-ran"),
            "later hook must still run after non-blocking failure: {:?}",
            out.notes
        );
    }
}
