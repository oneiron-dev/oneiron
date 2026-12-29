//! Need G34 (ruling G34-DECIDED-B; the design "Carried calls", parts b, c and e): the carry session's row and the
//! ONE judgement of a forward. A session is opened by the Gate alone, in the commit of a PERSON's direct call of a
//! bridge's declared carry entry that starts a run (`core-gate` `call/work.rs`); a forward is an act of
//! `Origin::Nested { carried: Some(_) }` and is proved here, for the person the session's row binds and for no one
//! else: never the step's own proved actor (a step is proved as the pack), never a body's input.

use crate::judge::ProvedActor;
use crate::types::{CallId, CarriedBy, ReadState};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{CarrySessionId, Pin, VerbPattern};
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use core_run::WorkId;
use serde::{Deserialize, Serialize};

/// The Gate's table of carry sessions: one row per run of a bridge's work, written only by the Gate.
pub const TABLE_CARRY_SESSION: Name = Name::new("gate.carry_session");
pub const KIND_CARRY_SESSION: Name = Name::new("gate.carry_session");
const PURPOSE_SESSION: Purpose = Purpose::new("gate.carry_session");

pub mod words {
    use core_base::register::Name;
    pub use core_pack_api::words::NOT_A_CARRY_ENTRY;
    /// The run the session bound ended, was stopped, or another run of the same work stands; or the bridge's pin
    /// changed since the session opened.
    pub const CARRY_SESSION_ENDED: Name = Name::new("gate.carry_session_ended");
    /// The verb is not among the session's targets, or outside what the step narrowed it to.
    pub const CARRY_NOT_THIS_TARGET: Name = Name::new("gate.carry_not_this_target");
    /// The place the forward acts at does not lie inside the session's place (also after a hook's rewrite).
    pub const CARRY_OUTSIDE_PLACE: Name = Name::new("gate.carry_outside_place");
    /// The verb is direct-only: the caller calls it themselves, not through a bridge (at any depth of a forward).
    pub const DIRECT_ONLY: Name = Name::new("gate.direct_only");
    /// A `reads_only` carry reached a verb that writes.
    pub const CARRY_NOT_A_READ: Name = Name::new("gate.carry_not_a_read");
    /// The forward's frame names a payer line or an amount: a forward pays from no line the session does not bind.
    pub const CARRY_PAYER_NOT_BOUND: Name = Name::new("gate.carry_payer_not_bound");
    /// The forward, or an act under it, would be held for an ask: refused until held forwards are built (run 2).
    pub const CARRY_WOULD_HOLD: Name = Name::new("gate.carry_would_hold");
    /// The step read a forward's answer and its batch writes a row: the bridge keeps nothing of a carried answer
    /// until the answer's way back is built (run 3).
    pub const CARRY_ANSWER_NOT_KEPT: Name = Name::new("gate.carry_answer_not_kept");
    /// The target refused the forward once its body began (its own word, or a refusal of an act nested in it, or of
    /// its batch): the step that forwarded is handed this word and [`super::TARGET_REFUSED_WHY`] alone, and holds a
    /// carried answer from then on. The target's own word stands on the caller's receipt of the forward.
    pub const CARRY_TARGET_REFUSED: Name = Name::new("gate.carry_target_refused");
    /// An act, place, write, or post-launch right lies outside the active narrowed run.
    pub const RUN_NARROWED: Name = Name::new("gate.run_narrowed");
    pub fn words() -> Vec<Name> {
        vec![
            NOT_A_CARRY_ENTRY,
            CARRY_SESSION_ENDED,
            CARRY_NOT_THIS_TARGET,
            CARRY_OUTSIDE_PLACE,
            DIRECT_ONLY,
            CARRY_NOT_A_READ,
            CARRY_PAYER_NOT_BOUND,
            CARRY_WOULD_HOLD,
            CARRY_ANSWER_NOT_KEPT,
            CARRY_TARGET_REFUSED,
            RUN_NARROWED,
        ]
    }
}

/// The one text a step is handed with [`words::CARRY_TARGET_REFUSED`]: the Gate's, the same for every target and
/// every refusal, so neither the target's word nor its text reaches the bridge.
pub const TARGET_REFUSED_WHY: &str =
    "the target refused the forward; its word stands on the caller's receipt";

/// Generic refusal text for [`words::RUN_NARROWED`]: never discloses hidden verbs, places, rows,
/// or post-launch rights.
pub const RUN_NARROWED_WHY: &str = "this act is outside the narrowed run";

/// One carry session, as stored (a form with names). It binds the PROVED person who called the entry, how the
/// proof stood (a sign-in alone stays one on every forward), the bridge and its pin at opening, the run (its work
/// and the act that started it), the place the opening act was judged at, and the targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrySession {
    pub id: CarrySessionId,
    pub caller: Holder,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sign_in_alone: bool,
    pub bridge: Name,
    pub pin: Pin,
    pub work: Id,
    /// The call id of the person's call of the entry that started the run.
    pub opened_by: Id,
    pub place: Place,
    pub targets: Vec<VerbPattern>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads_only: bool,
    /// Seat pack and pin authorized to forward over a dispatch-opened session (`None` for ordinary
    /// G34 `CarryDecl` sessions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<Pin>,
    pub opened: Moment,
}

/// The key of the session row of a run of `work`: one per work; a new run of it opened by a person's call writes
/// over the ended one.
pub fn session_key(work: WorkId) -> RowKey {
    RowKey::new(TABLE_CARRY_SESSION, work.0.to_stored().to_vec())
}

/// The id of the session a person's call `opened_by` opens for the run of `work`: minted from both, never taken
/// from a body or an input.
pub fn session_id(work: WorkId, opened_by: CallId) -> CarrySessionId {
    CarrySessionId(Id::of(
        PURPOSE_SESSION,
        &[&work.0.to_stored(), &opened_by.0.to_stored()],
    ))
}

/// The session the step of `work` forwards over, read in the act's own snapshot: `Err(not_a_carry_entry)` when
/// no person's call of a carry entry ever opened one for this work; `Err(carry_session_ended)` when the run it
/// bound is no longer the work's open run (it ended, was stopped, or another run of the same work stands: one a
/// hook or a body enqueued opens none) or the bridge's pin in force is not the one bound.
pub fn live_session(read: &ReadState, work: WorkId) -> Result<CarrySession, Refusal> {
    live_session_in(&read.snapshot, &read.tables.pins, work)
}

/// [`live_session`] in `view`, with `pins` the pins in force.
pub fn live_session_in(
    view: &dyn View,
    pins: &[Pin],
    work: WorkId,
) -> Result<CarrySession, Refusal> {
    let Some(session) = view
        .get(&session_key(work))
        .and_then(|row| row.read_in_form::<CarrySession>().ok())
    else {
        return Err(Refusal::new(
            words::NOT_A_CARRY_ENTRY,
            "no person's call of a carry entry opened a session for this run",
        ));
    };
    let run = core_run::read_work(view, work);
    let live = run.as_ref().is_some_and(|run| {
        run.started_under().act == session.opened_by
            && !matches!(
                run.outcome(),
                Some(core_run::WorkOutcome::Done | core_run::WorkOutcome::Cancelled)
            )
            && run.open_try().is_some()
    });
    if !live {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            format!(
                "the run of {} that the session bound has ended or was stopped",
                session.bridge
            ),
        ));
    }
    if !pins.contains(&session.pin) {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            format!(
                "the pin of {} changed since the session opened (upgrade, switch-off or removal)",
                session.bridge
            ),
        ));
    }
    if let Some(seat_pin) = &session.seat
        && !pins.contains(seat_pin)
    {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            format!(
                "the pin of seat {} changed since the session opened (upgrade, switch-off or removal)",
                seat_pin.name
            ),
        ));
    }
    Ok(session)
}

fn live_bound_agent(read: &ReadState, caller: &Holder) -> bool {
    caller.person_id().is_some_and(|id| {
        let person = core_people::PersonId(id);
        read.folded.people.is_in(&person)
            && read.folded.people.kind(&person) == Some(core_people::PersonKind::Agent)
    })
}

/// THE ONE JUDGEMENT OF A FORWARD (design part c), called by `judge::prove_actor` for an act that carries the
/// forward mark and nowhere else: the session must live; the verb must be a target of it and not direct-only; the
/// actor is the session's CALLER alone (the chain is the caller: the bridge adds no power and its Grant is never
/// read), never with owner grade, a sign-in alone staying one.
pub fn prove_forwarded(
    read: &ReadState,
    carried: &CarriedBy,
    outer: CallId,
    verb: &Name,
    work: WorkId,
) -> Result<ProvedActor, Refusal> {
    let session = live_session(read, work)?;
    let pin_matches = match &session.seat {
        Some(seat_pin) => carried.bridge == seat_pin.name && carried.pin == *seat_pin,
        None => session.bridge == carried.bridge && session.pin == carried.pin,
    };
    if session.id != carried.session || !pin_matches {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            "the forward names a session that is not the live one of its run",
        ));
    }
    if session.seat.is_some() && !live_bound_agent(read, &session.caller) {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            "the agent bound to this dispatch session is no longer a live agent",
        ));
    }
    target_admitted(read, &session, verb)?;
    Ok(ProvedActor::Carried {
        outer,
        first: session.caller,
        chain: vec![session.caller],
        owner_grade: false,
        sign_in_alone: session.sign_in_alone,
    })
}

/// The verb is one of the session's targets, is not direct-only, and is a read when the carry carries reads only.
/// Asked at every forward: an upgrade after admission cannot slip a direct-only verb in.
pub fn target_admitted(
    read: &ReadState,
    session: &CarrySession,
    verb: &Name,
) -> Result<(), Refusal> {
    let bridge = session
        .seat
        .as_ref()
        .map_or(&session.bridge, |seat_pin| &seat_pin.name);
    direct_only_refused(read, verb, bridge)?;
    if let Some(seat_pin) = &session.seat {
        if verb.is_under(&seat_pin.name) || read.tables.carries.contains_key(verb) {
            return Err(Refusal::new(
                words::CARRY_NOT_THIS_TARGET,
                format!("{} carries no call of {verb}", seat_pin.name),
            ));
        }
    } else if !session.targets.iter().any(|pattern| pattern.matches(verb)) {
        return Err(Refusal::new(
            words::CARRY_NOT_THIS_TARGET,
            format!("{} carries no call of {verb}", session.bridge),
        ));
    }
    reads_only_refused(read, session, verb)
}

/// Refused `gate.carry_not_a_read` when the session carries reads only and `verb` writes: at a forward and at every
/// act nested inside one.
pub fn reads_only_refused(
    read: &ReadState,
    session: &CarrySession,
    verb: &Name,
) -> Result<(), Refusal> {
    match session.reads_only
        && read
            .verbs
            .get(verb)
            .is_some_and(|row| row.entry.decl.is_write())
    {
        true => Err(Refusal::new(
            words::CARRY_NOT_A_READ,
            format!("{} carries reads only, and {verb} writes", session.bridge),
        )),
        false => Ok(()),
    }
}

/// Refused `gate.direct_only` when `verb` is direct-only (`core_pack::VerbEntry::direct_only`): at a forward and at
/// every call nested inside one. A verb not in the table is left to the door's own refusal.
pub fn direct_only_refused(read: &ReadState, verb: &Name, bridge: &Name) -> Result<(), Refusal> {
    match read
        .verbs
        .get(verb)
        .is_some_and(|row| row.entry.direct_only)
    {
        true => Err(Refusal::new(
            words::DIRECT_ONLY,
            format!("call {verb} yourself, not through {bridge}"),
        )),
        false => Ok(()),
    }
}

/// Correction 2 of the design's reading: the place a forwarded act is judged at (the frame's, after every hook's
/// rewrite) lies inside the session's place, and the frame names no payer and no amount. THE MONEY RULE: a forward
/// pays only from the line of the session's place, at a price a Setting sets, within the caller's own maxima (the
/// caller's direct call there pays so); a payer line or an amount the bridge's frame names is refused (the line
/// Line then chooses is asked by [`line_bound`]).
/// Asked where the flight is judged, so again after a before-hook rewrote the input.
pub fn input_bound(
    read: &ReadState,
    carried: &CarriedBy,
    work: WorkId,
    input: &core_pack_api::InputRead,
) -> Result<(), Refusal> {
    let session = live_session(read, work)?;
    if session.id != carried.session {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            "the forward names a session that is not the live one of its run",
        ));
    }
    if !input.place.is_inside(&session.place) {
        return Err(Refusal::new(
            words::CARRY_OUTSIDE_PLACE,
            format!(
                "the forward acts outside the place the session of {} was opened at",
                session.bridge
            ),
        ));
    }
    if input.money.as_ref().is_some_and(|money| {
        matches!(money.line, core_pack_api::LineRead::Line(_))
            || matches!(money.amount, core_pack_api::Amount::Given(_))
    }) {
        return Err(Refusal::new(
            words::CARRY_PAYER_NOT_BOUND,
            format!(
                "a forward through {} names no payer line and no amount: it pays only from the line of the session's place, at the price a Setting sets",
                session.bridge
            ),
        ));
    }
    Ok(())
}

/// THE MONEY RULE on the line Line chose: under the mark the hold's line IS the one `line_of_place` chooses for the
/// SESSION's place (at it, or the nearest along that place's own parents), the line the caller's direct call there
/// pays from. A line Line found along the act's own place's parents (a project's link, a parent project) or inside
/// the session's place is refused, and so is any line when the session's place has none. Asked once the money is judged.
pub fn line_bound(
    read: &ReadState,
    carried: &CarriedBy,
    work: WorkId,
    money: &crate::judge::Money,
) -> Result<(), Refusal> {
    let crate::judge::Money::Hold { line, unit, .. } = money else {
        return Ok(());
    };
    let session = live_session(read, work)?;
    if session.id != carried.session {
        return Err(Refusal::new(
            words::CARRY_SESSION_ENDED,
            "the forward names a session that is not the live one of its run",
        ));
    }
    let above = crate::judge::parent_chain_of(read, &session.place)?;
    match core_line::line_of_place(&read.snapshot, &session.place, &above.ancestors, unit)? {
        Some(bound) if bound.line == line.line => Ok(()),
        _ => Err(Refusal::new(
            words::CARRY_PAYER_NOT_BOUND,
            format!(
                "the line {} is not the line of the session's place of {}: a forward pays only from that line",
                line.line.0, session.bridge
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folded::Folded;
    use crate::types::Times;
    use crate::verbs::{VerbBody, VerbRow, VerbTable};
    use core_pack::VerbEntry;
    use core_pack_api::{ContentHash, Declaration, Undo, VerbDecl, Version};
    use core_rows::replica::CopyState;
    use core_rows::store::{Change, Draft, KindDecl, Shape, Stamp};
    use core_store::Store;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate.carry");

    fn id(text: &str) -> Id {
        Id::of(P, &[text.as_bytes()])
    }

    fn pin() -> Pin {
        Pin {
            name: Name::new("test.bridge"),
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"the bridge"),
        }
    }

    fn session(reads_only: bool) -> CarrySession {
        CarrySession {
            id: CarrySessionId(id("session")),
            caller: Holder::person(id("caller")),
            sign_in_alone: false,
            bridge: Name::new("test.bridge"),
            pin: pin(),
            work: id("work"),
            opened_by: id("opened by"),
            place: Place::whole_world(id("home")),
            targets: Vec::new(),
            reads_only,
            seat: None,
            opened: Moment(1),
        }
    }

    fn verb_row(decl: VerbDecl) -> VerbRow {
        VerbRow {
            entry: VerbEntry {
                decl,
                holds_on_silence: false,
                direct_only: false,
                direct_only_in_program: false,
                runs_caller_program: false,
                room_seat: None,
                marks: BTreeSet::new(),
            },
            owner: Name::new("test"),
            body: VerbBody::NotHere,
        }
    }

    fn read_state(
        snapshot: core_store::Snapshot,
        tables: Arc<core_pack::Tables>,
        verbs: VerbTable,
    ) -> ReadState {
        ReadState {
            snapshot,
            folded: std::sync::Arc::new(Folded::empty()),
            tables,
            verbs: Arc::new(verbs),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("machine"),
            times: Times {
                recording: Moment(100),
                authority: Moment(100),
            },
        }
    }

    // Guards against a reads-only bridge forwarding a write as the session caller.
    #[test]
    fn a_reads_only_carry_reaches_no_verb_that_writes() {
        let write = Name::new("test.write");
        let read = Name::new("test.read");
        let verbs = VerbTable::from_rows(BTreeMap::from([
            (
                write.clone(),
                verb_row(VerbDecl::write(
                    write.clone(),
                    Name::new("test.in"),
                    Name::new("test.out"),
                    Name::new("test.work"),
                    Undo::Unstated,
                    &[Name::new("test.keep")],
                )),
            ),
            (
                read.clone(),
                verb_row(VerbDecl::read(
                    read.clone(),
                    Name::new("test.in"),
                    Name::new("test.out"),
                )),
            ),
        ]));
        let (store, _write) = Store::open_in_memory();
        let tables = Arc::new(
            core_pack::put_together(
                &Declaration::new(Name::new("core"), Version::new(1, 0, 0)),
                &[],
            )
            .expect("the tables"),
        );
        let state = read_state(store.snapshot(), tables, verbs);
        assert_eq!(
            reads_only_refused(&state, &session(true), &write)
                .unwrap_err()
                .word,
            words::CARRY_NOT_A_READ,
            "a write is refused under a reads-only carry"
        );
        assert!(
            reads_only_refused(&state, &session(true), &read).is_ok(),
            "a read still passes"
        );
        assert!(
            reads_only_refused(&state, &session(false), &write).is_ok(),
            "a carry that is not reads-only is not narrowed"
        );
    }

    // Guards against a forward paying from a line other than the line of the session's place.
    #[test]
    fn a_forward_pays_only_from_the_line_of_the_sessions_place() {
        let home = Place::whole_world(id("home"));
        let unit_name = Name::new("test.credit");
        let unit = core_line::Unit::new(core_line::UnitClass::Credit, unit_name.clone());
        let machine = core_machine::MachineId(id("machine"));
        let bound = core_line::LineRow {
            line: core_line::LineId::of(&[b"the sessions line"]),
            payer: id("payer"),
            unit: unit.clone(),
            place: home,
            issuer: machine,
            generation: 1,
        };
        let other = core_line::LineRow {
            line: core_line::LineId::of(&[b"another line"]),
            place: Place::whole_world(id("inner")),
            ..bound.clone()
        };
        let work = core_run::WorkId::of(&[b"the work"]);
        let opened_by = id("opened by");
        let mut session = session(false);
        session.id = session_id(work, CallId(opened_by));
        session.work = work.0;
        session.opened_by = opened_by;
        session.place = home;
        let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        core.kinds = core_run::kinds();
        core.kinds.extend(core_line::kinds());
        core.kinds.push(KindDecl::new(
            KIND_CARRY_SESSION,
            TABLE_CARRY_SESSION,
            Shape::Table,
        ));
        let mut tables = core_pack::put_together(&core, &[]).expect("the tables");
        tables.pins.push(pin());
        let tables = Arc::new(tables);
        let (store, mut writer) = Store::open_in_memory();
        writer.set_kinds(&tables.kinds).expect("the kinds are set");
        let here = core_run::Here {
            machine,
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            now: Moment(10),
        };
        let new_work = core_run::NewWork {
            work,
            kind: core_run::WorkKind::new(Name::new("test.work")),
            place: home,
            paid: false,
            named: BTreeSet::from([machine]),
            root: None,
            started_under: core_run::StartedUnder {
                act: opened_by,
                grant: None,
            },
            parent: None,
        };
        let holder = core_run::Holder::worker(machine, id("worker"), id("boot"));
        let empty = store.snapshot();
        let (_, started) =
            core_run::enqueue_and_start(&empty, &here, new_work, holder, 60_000, true, None)
                .expect("the work is started");
        let batch = started
            .put(
                Draft::in_form(session_key(work), KIND_CARRY_SESSION, home, &session)
                    .expect("the session encodes"),
            )
            .put(Draft::of(
                core_line::line_key(&bound.line),
                core_line::KIND_LINE,
                home,
                &bound,
            ));
        let stamp = Stamp {
            who: id("gate"),
            when: Moment(10),
            basis: id("receipt"),
            machine: id("machine"),
        };
        writer
            .apply(Change::from_batch(batch, &stamp))
            .expect("the rows land");
        let read = read_state(store.snapshot(), tables, VerbTable::default());
        let carried = CarriedBy {
            session: session.id,
            bridge: session.bridge.clone(),
            pin: pin(),
            step: CallId(id("step")),
            work: work.0,
        };
        let money = |line: core_line::LineRow| crate::judge::Money::Hold {
            line,
            amount: 5,
            unit: unit_name.clone(),
            cap: core_line::Cap::Uncapped,
            person: id("caller"),
        };
        assert_eq!(
            line_bound(&read, &carried, work, &money(other))
                .unwrap_err()
                .word,
            words::CARRY_PAYER_NOT_BOUND,
            "a line other than the line of the session's place does not pay"
        );
        assert!(
            line_bound(&read, &carried, work, &money(bound)).is_ok(),
            "the line of the session's place pays"
        );
    }
}

#[cfg(test)]
mod tests_of_refusals {
    use super::*;
    use crate::folded::Folded;
    use crate::types::{CallId, Times};
    use crate::verbs::{VerbBody, VerbRow, VerbTable};
    use core_decls::grant::{Holder, HolderKind};
    use core_pack::VerbEntry;
    use core_pack_api::{Declaration, VerbDecl, Version};
    use core_rows::replica::CopyState;
    use core_rows::store::{Draft, Row, Stamp};
    use core_store::Store;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate.carry");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn n(s: &'static str) -> Name {
        Name::new(s)
    }
    fn place() -> Place {
        Place::whole_world(id("a"))
    }
    fn pin() -> Pin {
        Declaration::new(n("relay"), Version::new(1, 0, 0)).pin()
    }
    fn work() -> WorkId {
        core_run::pack_work_id(&n("relay"), &n("relay.step"), b"key")
    }
    fn session() -> CarrySession {
        let call = CallId::of(&[b"call".as_slice()]);
        CarrySession {
            id: session_id(work(), call),
            caller: Holder {
                kind: HolderKind::Person,
                id: id("caller"),
            },
            sign_in_alone: false,
            bridge: n("relay"),
            pin: pin(),
            work: work().0,
            opened_by: call.0,
            place: place(),
            targets: vec![
                VerbPattern::Exact(n("relay.erase")),
                VerbPattern::Exact(n("relay.read_note")),
            ],
            reads_only: false,
            seat: None,
            opened: Moment(1),
        }
    }
    fn verb_row(name: Name, direct_only: bool) -> VerbRow {
        VerbRow {
            entry: VerbEntry {
                decl: VerbDecl::read(name, n("relay.input"), n("relay.output")),
                holds_on_silence: false,
                direct_only,
                direct_only_in_program: false,
                runs_caller_program: false,
                room_seat: None,
                marks: BTreeSet::new(),
            },
            owner: n("relay"),
            body: VerbBody::NotHere,
        }
    }
    fn read_state() -> (Store, ReadState) {
        let (store, _write) = Store::open_in_memory();
        let mut rows = BTreeMap::new();
        rows.insert(n("relay.erase"), verb_row(n("relay.erase"), true));
        rows.insert(n("relay.read_note"), verb_row(n("relay.read_note"), false));
        let read = ReadState {
            snapshot: store.snapshot(),
            folded: std::sync::Arc::new(Folded::empty()),
            tables: Arc::new(
                core_pack::put_together(&core_pack::declaration_part(), &[]).expect("tables"),
            ),
            verbs: Arc::new(VerbTable::from_rows(rows)),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: Times {
                recording: Moment(1),
                authority: Moment(1),
            },
        };
        (store, read)
    }

    // A direct-only verb must be refused at a forward, or the bridge's step exercises the caller's power on a verb the caller must call themselves.
    #[test]
    fn a_direct_only_verb_is_refused_at_a_forward() {
        let (_store, read) = read_state();
        let session = session();
        let refusal = target_admitted(&read, &session, &n("relay.erase"))
            .expect_err("the forward is refused");
        assert_eq!(refusal.word, words::DIRECT_ONLY, "refused as direct-only");
        assert!(
            target_admitted(&read, &session, &n("relay.read_note")).is_ok(),
            "a target that is not direct-only is admitted"
        );
    }

    struct OneRowView(BTreeMap<RowKey, Row>);
    impl View for OneRowView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0
                .iter()
                .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    // A forward over a session whose bound run has ended must be refused, or acts land under a dead session the caller no longer stands behind.
    #[test]
    fn a_forward_over_a_session_whose_run_has_ended_is_refused_session_ended() {
        let session = session();
        let draft = Draft::in_form(session_key(work()), KIND_CARRY_SESSION, place(), &session)
            .expect("the session encodes");
        let stamp = Stamp {
            who: id("caller"),
            when: Moment(1),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let (key, row) = draft.stamped(&stamp);
        let view = OneRowView(BTreeMap::from([(key, row)]));
        let refusal = live_session_in(&view, &[pin()], work()).expect_err("the forward is refused");
        assert_eq!(
            refusal.word,
            words::CARRY_SESSION_ENDED,
            "refused as session ended, though the pin still stands"
        );
        let empty = OneRowView(BTreeMap::new());
        let absent = live_session_in(&empty, &[pin()], work()).expect_err("no session stands");
        assert_eq!(
            absent.word,
            words::NOT_A_CARRY_ENTRY,
            "a missing session row is another refusal entirely"
        );
    }
}
