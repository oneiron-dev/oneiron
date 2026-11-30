//! Hooks before and after the verb (DESIGN.md 4.2 item 5; ARCH-0080): the declared hooks of
//! installed packs whose body is here, in the order of `Tables::hooks` (priority, then the content
//! hash). A hook never grants: its outcomes are checked against its declaration
//! (`core_pack_api::check_outcomes`), and a rewrite of the arguments is judged again as if the caller
//! had sent it.
//!
//! Built: before the verb, continue, rewrite, skip and add a note; after it, every end is taken at
//! Pack's point (`core_pack::hooks::AtPoint::take`), which never changes the result and never
//! refuses the act. Left to build before the verb (each refuses with `gate.not_built`): a hook's
//! ask (it needs an `AskPlan`, which only Check-in's `decide` makes), a proposal and an enqueued call.

use core_grant::HolderPerson;
use super::measurement::HookNote;
use super::{Flight, judge_flight};
use crate::judge::Judged;
use crate::types::ReadState;
use crate::view::{BodyOf, NarrowedView, Reader};
use crate::Gate;
use core_pack_api::{ActorClass, CompiledBody, HookDecl, HookOutcome, HookPoint, Phase};
use core_pack::HookEntry;
use core_people::PersonKind;
use core_base::register::{Name, Refusal};
use core_scope::ScopeValue;
use std::sync::Arc;

fn not_built(what: &str) -> Refusal {
    Refusal::new(crate::words::NOT_BUILT, format!("{what} is not built in the trial"))
}

/// The class of the actor a hook's declaration may name.
fn actor_class(read: &ReadState, judged: &Judged) -> ActorClass {
    match judged.actor.holder().as_person().and_then(|p| read.folded.people.kind(&p)) {
        Some(PersonKind::Human) => ActorClass::Human,
        Some(PersonKind::Agent) => ActorClass::Agent,
        None => ActorClass::System,
    }
}

fn fires_for(decl: &HookDecl, class: ActorClass) -> bool {
    decl.actors.is_empty() || decl.actors.contains(&class)
}

/// The body of the hook's pack, when it is here and is the pin in force (PK-4). A hook whose body
/// is not here could not start; it did not fail, and the act goes on (step 2, D5).
fn body_here(gate: &Gate, read: &ReadState, owner: &Name) -> Option<Arc<dyn CompiledBody + Send + Sync>> {
    if !read.verbs.runs_here(owner) {
        return None;
    }
    gate.bodies.iter().find(|b| {
        let pin = b.pin();
        &pin.name == owner && read.tables.pins.contains(&pin)
    }).cloned()
}

/// The hook's view: narrowed to the act's readers, for the hook's own pack.
fn view_for(read: &ReadState, judged: &Judged, owner: &Name) -> NarrowedView {
    let mut readers = judged.readers.iter().cloned();
    let caller = readers.next().unwrap_or_else(|| Reader::Value(ScopeValue::nothing(judged.actor.holder().id, judged.times.authority)));
    let mut others: Vec<Reader> = readers.collect();
    others.extend(judged.audience.readers.iter().cloned());
    NarrowedView::new(read, BodyOf::Pack(owner.clone()), caller, others)
}

fn outcomes_of(gate: &Gate, read: &ReadState, judged: &Judged, hook: &HookEntry, point: &HookPoint) -> Result<Option<Vec<HookOutcome>>, Refusal> {
    let Some(body) = body_here(gate, read, &hook.owner) else { return Ok(None) };
    let view = view_for(read, judged, &hook.owner);
    let outcomes = body.hook(&hook.decl.name, &judged.context(), &view, point)?;
    core_pack_api::check_outcomes(&hook.decl, &outcomes)?;
    Ok(Some(outcomes))
}

/// The hooks before the verb. A rewrite replaces the input and judges the act again (the digest of
/// the request as called stays: GA-3 is about what the caller sent).
pub(super) fn before(gate: &Gate, read: &ReadState, f: &mut Flight, judged: &mut Judged, notes: &mut Vec<HookNote>) -> Result<(), Refusal> {
    let verb = judged.verb.name.clone();
    let hooks: Vec<HookEntry> = read.tables.hooks_on(&verb, Phase::Before).cloned().collect();
    let class = actor_class(read, judged);
    for hook in hooks.iter().filter(|h| fires_for(&h.decl, class)) {
        let point = HookPoint { verb: verb.clone(), phase: Phase::Before, args: f.input.clone(), result: None };
        let Some(outcomes) = outcomes_of(gate, read, judged, hook, &point)? else { continue };
        for outcome in outcomes {
            match outcome {
                HookOutcome::Continue => {}
                HookOutcome::AddNote(note) => notes.push(HookNote::of(&hook.decl.name, note)),
                HookOutcome::Rewrite(input) => {
                    f.input = input;
                    *judged = judge_flight(gate, read, f, true)?;
                }
                HookOutcome::Skip { reason } => return Err(Refusal::new(super::words::SKIPPED_BY_HOOK, reason)),
                HookOutcome::Ask { .. } => return Err(not_built("a hook's ask")),
                HookOutcome::Propose(_) | HookOutcome::Enqueue { .. } => return Err(not_built("a hook's proposal or enqueued call")),
                HookOutcome::Annotate(_) | HookOutcome::Redact { .. } => {}
            }
        }
    }
    Ok(())
}

/// The hooks after the verb, before the commit, each end taken at Pack's point
/// (`core_pack::hooks::AtPoint::take`; PK21): they read the result and never change it. A hook that
/// fails, returns what it may not, or could not start refuses nothing and drops nothing: the act's
/// result is the body's, whole, and what the hooks said is kept apart from it as notes on the act's
/// measurement row (a failure by the hook's name only). Work a hook asks for is not composed yet.
// TRIAL[join-hook-owed]: a proposal and an enqueued call of a hook after the verb are owed work the Gate composes into its own batch (`AtPoint::owed`); nothing composes them yet, so each is noted as not taken and the act goes on.
pub(super) fn after(gate: &Gate, judged: &Judged, input: &[u8], output: Vec<u8>, notes: &mut Vec<HookNote>) -> Vec<u8> {
    use core_pack::hooks::{AtPoint, Notice, Owed};
    use core_pack_api::HookEnd;
    let verb = judged.verb.name.clone();
    let read = gate.read_state(judged.times);
    let hooks: Vec<HookEntry> = read.tables.hooks_on(&verb, Phase::After).cloned().collect();
    let class = actor_class(&read, judged);
    let mut point = AtPoint::after(output);
    for hook in hooks.iter().filter(|h| fires_for(&h.decl, class)) {
        let end = match body_here(gate, &read, &hook.owner) {
            None => HookEnd::CouldNotStart { why: "the hook's body is not on this machine".into() },
            Some(body) => {
                let seen = HookPoint { verb: verb.clone(), phase: Phase::After, args: input.to_vec(), result: Some(point.bytes.clone()) };
                match body.hook(&hook.decl.name, &judged.context(), &view_for(&read, judged, &hook.owner), &seen) {
                    Ok(outcomes) => HookEnd::Returned(outcomes),
                    Err(refusal) => HookEnd::Failed { why: refusal.to_string() },
                }
            }
        };
        point.take(hook, end);
    }
    for notice in point.notices {
        notes.push(match notice {
            Notice::Note { hook, text } | Notice::Annotation { hook, text } => HookNote::of(&hook, text),
            Notice::Redaction { hook, fields } => HookNote::of(&hook, format!("redacted for this caller: {}", fields.join(", "))),
            Notice::Failed { hook } => HookNote::of(&hook, "the hook failed; the act's result stands".into()),
            Notice::CouldNotStart { hook } => HookNote::of(&hook, "the hook could not start".into()),
        });
    }
    for owed in point.owed {
        let (Owed::Propose { hook, .. } | Owed::Enqueue { hook, .. }) = owed;
        notes.push(HookNote::of(&hook, "the hook asked for work after the verb, which is not taken yet".into()));
    }
    point.bytes
}
