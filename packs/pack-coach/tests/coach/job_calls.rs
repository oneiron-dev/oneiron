//! THE COACH'S JOBS IN J4'S FORM, THROUGH THE BASE HOST, AGAINST A TEST PACK IN `agent-dispatch`'S PLACE.
//!
//! `dispatch.wake` is a verb of `agent-dispatch`, which is not in this build: a small test pack offers it with the
//! published form (`WakeArgs`, spelt from agent-dispatch's names page) and answers as the page says on the one rule
//! these doors lean on: a second wake for the same agent and cause answers the first and writes no second row. The
//! jobs are the crate's own ([`with_jobs_calling`]: period, switch, lapse, power, Grant asked); only the call's
//! sources are the test's, with a LITERAL AGENT IN G30'S PLACE (no agent can be brought yet). What these doors count
//! is the core's: one occurrence, one act; a late job fires once and counts on from now; a switch off fires nothing;
//! `coach.tune` lapses when later than one period. "Wakes the Coach" is PASSED UP TO THE CALL only.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{KindDecl, RowKey, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use pack_coach::declaration::{RECIPE_TABLE};
use pack_coach::{CoachJob, verbs};
use serde::{Deserialize, Serialize};

const DAY_MS: u64 = 86_400_000;
const DISPATCH: Name = Name::new("dispatch");
const WAKES: Name = Name::new("dispatch.wake_seen");
/// The test's own record of every call received, by its act: the job its cause names (not a row of agent-dispatch's).
const CALLS: Name = Name::new("dispatch.call_received");
const FORM: Name = Name::new("dispatch.form.any");

/// `Cause`, `MessageClass`, `JobWake` and `WakeArgs` as agent-dispatch's names page spells them (postcard, fields in
/// this order).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Cause {
    kind: Name,
    row: RowKey,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum MessageClass {
    Interrupt,
    Steer,
    FollowUp,
    Digest,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct JobWake {
    recipe: RowKey,
    wrap_at: Moment,
    planned_share: u32,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct WakeArgs {
    agent: Id,
    cause: Cause,
    line: Option<RowKey>,
    class: Option<MessageClass>,
    job: Option<JobWake>,
    from: Option<RowKey>,
}

fn dispatch() -> Declaration {
    let mut d = Declaration::new(DISPATCH, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(WAKES, WAKES, Shape::Table), KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl { name: WAKES, guarded: false }];
    d.verbs = vec![VerbDecl::write(verbs::DISPATCH_WAKE, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[WAKES])];
    d
}

/// The agent in G30's place: a literal no person or agent holds.
fn agent_in_g30s_place() -> Id {
    Id::of(Purpose::new("coach.tests"), &[b"an agent in G30's place"])
}

/// The test's sources for `job`: `agent`, `cause`, `line`, `class` and the head of `job` as one literal (the cause
/// names the job, the same for every occurrence: no source gives an occurrence's row, DREAM-WAKE-CAUSE), then the
/// recipe's PIN from the core (`ArgSource::FilePin`: its stored bytes are `RowKey.key`), then `wrap_at`,
/// `planned_share` and `from` as a literal.
fn sources(job: &CoachJob) -> Vec<ArgSource> {
    let cause = Cause { kind: job.name.clone(), row: RowKey::new(job.name.clone(), Vec::new()) };
    let mut head = postcard::to_allocvec(&(agent_in_g30s_place(), cause, None::<RowKey>, None::<MessageClass>)).expect("plain data");
    head.push(1); // `job: Some(..)`
    head.extend(postcard::to_allocvec(&RECIPE_TABLE).expect("a name"));
    let tail = postcard::to_allocvec(&(Moment(0), 0u32, None::<RowKey>)).expect("plain data");
    vec![ArgSource::Literal(head), ArgSource::FilePin(job.recipe.to_string()), ArgSource::Literal(tail)]
}
