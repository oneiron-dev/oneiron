//! The types that cross the seams between the Gate's modules. The lead's file: a builder adds
//! types in its own module; if a type here is wrong for the lower crates as built, say so in
//! your notes and wrap it, do not edit it.

use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_pack_api::VerbDecl;
use core_pack::Tables;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Marker, Op, View};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

core_base::typed_id!(
    /// The id of one act: one call of a verb. The host makes it; a repeat of the same act uses
    /// the same id (GA-3). An outside effect is sent under it (GA-5).
    pub CallId, "gate.call"
);
core_base::typed_id!(
    /// The id of a held act.
    pub HeldId, "gate.held"
);
core_base::typed_id!(
    /// The id of a receipt.
    pub ReceiptId, "gate.receipt"
);

/// The two clocks, read by the host and handed in (DESIGN.md 3.10, "two clocks").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
    /// A row's stamp.
    pub recording: Moment,
    /// A lifetime, a wait, a lease.
    pub authority: Moment,
}

/// One call as a host hands it in.
#[derive(Clone, Debug)]
pub struct CallReq {
    pub call: CallId,
    pub verb: Name,
    /// The input bytes: the frame `core_pack_api::ActInput` around the verb's own form.
    pub input: Vec<u8>,
    /// What the caller presents to be proved (People's own type).
    pub presented: core_people::Presented,
    /// Who the act is for, when it is not the caller itself.
    pub for_whom: Option<Holder>,
    /// The place the call is made at.
    pub place: Place,
}

/// The port call an inner act answers as the filler's entry (need G1). Only the Gate's port call makes it, and a
/// held fill keeps it, so the door of a fresh port call is passed again before held work resumes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fill {
    /// The operation, as a declared line: it names no filler (the filler is the pack whose entry runs).
    pub line: core_pack_api::PortCall,
    /// The pack whose body called the port, and its verb that lists the operation.
    pub by_pack: Name,
    pub by_verb: Name,
    /// How many fills deep this one is: one, or one more than the fill whose body called the port. It travels with
    /// a held fill, so the bound on calls inside calls also holds for a chain of fills that is held at each hop.
    pub depth: u8,
    /// Who was asked, and for what, when the port was first called on this way.
    pub on_the_way: OnTheWay,
}

/// The holders the act that called a port was judged under, with the power and the level it was judged at (for a
/// fill inside a fill: those of the first act on the way that was no fill). They are asked for that power again at
/// EVERY judgement of the fill, at the call, at the write and when a held fill resumes, so the limits of the first
/// caller and of every pack on the way travel with the fill (the design's A16), also across a hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnTheWay {
    pub asked: Vec<Holder>,
    pub power: Name,
    pub reach: core_grant::Reach,
}

/// Where a piece of work at the Gate came from. A host can make only `Host`.
#[derive(Clone, Debug)]
pub enum Origin {
    Host,
    /// A held act whose ask has settled with a go (picked up at `tick` from the marker).
    HeldResume(HeldId),
    /// A due job, claimed by a Run at `tick`, under the pack's own Grant.
    Job { pack: Name, job: Name, work: Id },
    /// A body calling another pack's verb from inside `call`; the outer act is named. `fills`: the call is the
    /// body's call of this port operation (need G1), and the verb is the entry of the pack it named as the filler;
    /// only the Gate's port call makes it.
    /// `in_fill`: for a verb a body called, how many fills deep the act stands whose body called it (0: none on
    /// the way); a fill that verb's body starts is one deeper, so the bound on fills inside fills also holds with
    /// a verb between two fills. Not read for a fill, whose own depth is `Fill::depth`.
    /// `audience`: the people and contacts of the audience of the act whose body made the call, with those that
    /// act carried from further out, as ids. Their readers are made again at EVERY judgement of the inner act
    /// (`judge::readers_of`) and narrow its view as they narrowed the caller's: at the call, when a held inner act
    /// resumes with no act waiting on it, when one that waited is run again, and when one that is done is found again.
    /// `bound`: the rows the act is bound to, each with the version it was admitted at: the row of its own fill
    /// when the body that called the port handed an envelope (`core_pack_api::BoundEnvelope`), after the rows of
    /// the act whose body started it. So every act started under a bound fill, at any depth, carries that fill's
    /// row: held, it does not resume once one of them is gone or changed, and a row's erase takes what the Gate
    /// kept of the act with it.
    /// `read`: the rows the request of this act may have been made from, whatever its caller's body named (the
    /// packs' need TAG-N8): every row the view of the act whose body started it had served when it made the call,
    /// every row the acts inside that act had read by then, and the rows that act carries itself, each with the
    /// version served. Held or waiting, at any depth, the act ends refused once one of them is erased, or was
    /// redacted since, and what the Gate kept of the act leaves with that row. A change of another kind ends nothing.
    /// `carried` (need G34): the FORWARD MARK. `Some` on the act a bridge's step forwarded over a carry session
    /// (`core_pack_api::CoreCalls::forward`) and on every act nested under it, at any depth: the act is judged for
    /// the person the session's row binds (`judge::prove_forwarded`), never with owner grade, and a direct-only
    /// verb is refused at this ONE door for nested calls (`gate.direct_only`). A forward is this origin with the
    /// mark on: it takes its call id, its hold and its kept answer from the nested machinery, under the session.
    // CHOICE[G34-origin]: the design's `Origin::Forwarded { session, step }` is `Origin::Nested { carried: Some(_) }`, so the mark travels down the one door for nested calls (DESIGN-READING line 1).
    Nested { outer: CallId, chain: Vec<Holder>, fills: Option<Fill>, in_fill: u8, audience: Vec<core_pack_api::Audience>, bound: Vec<(core_rows::store::RowKey, core_base::fingerprint::Id)>, read: Vec<(core_rows::store::RowKey, core_base::fingerprint::Id)>, carried: Option<CarriedBy>, ordinal: u32 },
    /// The core telling a pack the outcome of one of its effects outside (card T12): an act of the
    /// pack's own, under its own Grant, at the entry its verb declared. Only `tick` makes it.
    Outcome { pack: Name },
    /// One try of a piece of work of a pack's own declared kind (need G4), claimed by a Run at `tick`: an act of
    /// the pack's own, under its own Grant, at the kind's entry. Only `tick` makes it.
    Work { pack: Name, work: Id },
    /// The core asking the filler of one of its own ports (`store.tier_of`, `checkin.notifier`): an act of the pack's
    /// own, under its own Grant, at the entry that fills `line`, which names no filler. Only the core's asker makes
    /// it, and it is never held: a read answers as today, and a write goes where `standing_grant_covers` holds and is
    /// otherwise refused.
    Asked { pack: Name, line: core_pack_api::PortCall },
    FirstCommit,
    Rooting,
}

/// The carriage of a forwarded act (need G34): the session it went over, the bridge and its pin at the session's
/// opening, and the step that forwarded it. On a receipt it names the bridge beside the caller, so the receipt chain
/// is whole without a second row.
/// It can NOT name the caller (the receipt's actor is the caller, from the session's row) or give any power.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CarriedBy {
    pub session: core_pack_api::CarrySessionId,
    pub bridge: Name,
    pub pin: core_pack_api::Pin,
    /// The call id of the bridge's step that forwarded.
    pub step: CallId,
    /// The work whose run the session lives with (`core_run::WorkId`).
    pub work: core_base::fingerprint::Id,
}

/// A signed act that a core verb wants appended. The Gate signs it with the acting key, appends
/// it in the frame, folds it and rewrites the views, all in the act's one commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActDraft {
    pub kind: Name,
    pub payload: Vec<u8>,
}

/// What one of the core's own verbs answers with: like a pack's `core_pack_api::Answer`, plus the
/// signed acts it wants appended. A pack's body can never ask for a signed act.
#[derive(Clone, Debug, Default)]
pub struct CoreAnswer {
    pub output: Vec<u8>,
    pub batch: Batch,
    pub acts: Vec<ActDraft>,
}



/// The values a core verb is handed besides its context and its view (step 2, 4.1 rule 2).
pub struct CoreFacts<'a> {
    pub folded: &'a crate::folded::Folded,
    pub tables: &'a Tables,
    /// This machine's id (the storage id of this copy while the vault has no root).
    pub machine: Id,
    pub copy: core_rows::replica::CopyState,
    pub times: Times,
    /// The public key the Gate will sign this act's drafts with, if it holds one for the actor.
    pub signer: Option<core_secret::PublicKey>,
    /// The large bytes a row uses at the act's moment, as hashes (the Store's `blobs_of_row`): for the statement of
    /// an erase, which names what goes. It reads no byte.
    pub large_bytes_of: &'a dyn Fn(&core_rows::store::RowKey) -> Vec<core_rows::store::BlobHash>,
    /// The pack whose body called this act through `CoreCalls::call_verb` while it ran, when one did: the act then
    /// runs for a verb of that pack. `None` for a call through the Gate's door, a job's firing and a held act resumed.
    pub called_by: Option<&'a Name>,
    /// Need TASK-DEL: each entity kind whose pack names its parent in a field (`Declaration::parent_fields`), with
    /// that field, kept only where the declaring pack holds the kind in force.
    pub parent_fields: &'a [(Name, String)],
    /// Need TASK-DEL: the entities of the parent's kind that name `key` in `field`, over the WHOLE vault (Memory's
    /// `children_of` on the act's snapshot), so a child the act's view does not give still makes the entity a parent.
    /// Keys only: it can NOT read a child's body, and a pack's body is never handed it.
    pub children_in_vault: &'a dyn Fn(&core_rows::store::RowKey, &str) -> Vec<core_rows::store::RowKey>,
    /// The held declarations of a pack's catalogue row with live rows of their kinds over the WHOLE vault
    /// (`core_pack::catalogue::live_held` on the act's snapshot before narrowing, PK1). Declaration content
    /// hashes only: it hands no row, key, body or readers field, so pack catalogue moves judge liveness
    /// without serving held rows into the act's narrowed view. A pack's body is never handed `CoreFacts`.
    pub live_held_of: &'a dyn Fn(
        &core_pack::CatalogueRow,
    ) -> Result<
        std::collections::BTreeSet<core_pack::ContentHash>,
        core_base::register::Refusal,
    >,
    /// The single chosen Grant basis decided before execution (`Owner`, `Role`, `Explicit`,
    /// `LegacyOpening`, `Once`, or `None`). Read-only fact: no second authority decision, no
    /// tracker, and no `SettingOpen`.
    pub grant_basis: core_decls::grant::GrantBasis,
    /// Need ROOM-N3 (Design 12:33 + 14:01): when this core verb (`scope.read_roster`) is called
    /// nested directly from an entry that hears rows, the kept rows of the stretch handed to THAT
    /// entry act. `None` for every other act.
    pub heard_rows: Option<&'a [HeardRow]>,
    /// Narrow display-label + alias lookup for a single proved member of a room/private-thread
    /// roster, read from the act's snapshot before narrowing so vault-root `TABLE_PEOPLE` rows
    /// do not enter `InnerRead.sources` and trigger `scope.audience_wider` against scoped room
    /// seats. Returns ONLY `(Option<String>, Vec<String>)` (non-empty shown label + aliases),
    /// never private/contact/face/binding fields and never raw Row/RowKey/Place. Returns `None`
    /// for missing, corrupt, erased, archived, or sealed rows. A pack's body is never handed
    /// `CoreFacts`.
    pub person_labels_of:
        &'a dyn Fn(&core_people::PersonId) -> Option<(Option<String>, Vec<String>)>,
}

/// Narrow display-label + alias lookup for a single person from a pre-narrowing snapshot view.
///
/// Returns `None` when the person's entity row is missing, corrupt (fails `EntityBody` or
/// `PersonRow` decode), deleted, erased, archived, sealed (by `EntityBody::level == level::SEALED`
/// or by `Lineage::sealed`), restricted by a `readers` field, or carries an unreadable lineage or
/// mark row. Returns ONLY `(Option<String>, Vec<String>)` (non-empty shown label + aliases), never
/// private/contact/face/binding fields and never raw `Row`/`RowKey`/`Place`.
pub fn person_labels_of(
    view: &dyn View,
    person: &core_people::PersonId,
) -> Option<(Option<String>, Vec<String>)> {
    let key = core_rows::store::RowKey::by_id(core_rows::memory::TABLE_ENTITY, person.0);
    let row = view.get(&key)?;
    if view.get(&core_memory::marks::mark_key_of(&key)).is_some() {
        return None;
    }
    if core_memory::marks::is_archived(view, &key) {
        return None;
    }
    match core_memory::lineage::lineage_held(view, &key) {
        core_memory::lineage::Held::Ground => {}
        core_memory::lineage::Held::Lineage(l) if l.sealed.is_none() => {}
        core_memory::lineage::Held::Lineage(_) | core_memory::lineage::Held::Unreadable => {
            return None;
        }
    }
    if row.readers.is_some() {
        return None;
    }
    let body = row.read::<core_rows::memory::EntityBody>()?;
    if body.level >= core_rows::scope::level::SEALED {
        return None;
    }
    let (person_row, aliases) = core_people::person::read_person_with_aliases(view, person)?;
    Some((
        (!person_row.label.is_empty()).then_some(person_row.label),
        aliases,
    ))
}

/// Need ROOM-N3 (Design 12:33 + 14:01): the room or private-thread roster a heard kept row
/// belongs to, proven by the Gate from the row and the folded rosters when the stretch was built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeardRoster {
    /// A kept row standing in a room (not covered by any private thread): grants `scope.read_roster`
    /// only for this room.
    Room(Id),
    /// A kept row standing in a private thread: grants `scope.read_roster` only for the covering
    /// private thread(s), never for the wider room roster. `room` records the room id named on the
    /// conversation (e.g. real `pack-talk` private-thread posts) so a call asking `of: room` at the
    /// thread's place resolves to these thread(s) alone.
    Threads {
        room: Option<Id>,
        threads: Vec<Id>,
        place: Place,
    },
}

/// Need ROOM-N3 (Design 12:33 + 14:01): one kept row handed to a hearing entry's stretch, carrying
/// its writer strictly from `row.stamp.who` (never from an argument or row body), its exact revision
/// `row.stamp.basis`, and the room or private-thread roster it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeardRow {
    pub key: core_rows::store::RowKey,
    pub basis: Id,
    pub writer: Id,
    pub writer_reader: crate::view::Reader,
    pub roster: HeardRoster,
}

impl HeardRow {
    /// Constructs a [`HeardRow`] for `key`/`row` when `key` is a kept row belonging to a folded room
    /// or private-thread roster (absence never opens: unrostered rows return `None`). Writer
    /// provenance is taken strictly from `row.stamp.who`.
    pub fn of_kept(read: &ReadState, key: &core_rows::store::RowKey, row: &core_rows::store::Row) -> Option<HeardRow> {
        Self::of_kept_parts(&read.snapshot, &read.folded, key, row)
    }

    /// [`Self::of_kept`] over a view and folded state directly (for Gate-body benches and tests).
    pub fn of_kept_parts(
        view: &dyn View,
        folded: &crate::folded::Folded,
        key: &core_rows::store::RowKey,
        row: &core_rows::store::Row,
    ) -> Option<HeardRow> {
        if !core_rows::conversation::KEPT_TABLES.contains(&key.table) {
            return None;
        }
        if core_memory::kept_readers::given_to_the_owner_alone(view, key) {
            return None;
        }
        let roster = heard_roster_of(view, key, row)?;
        let writer = row.stamp.who;
        let is_owner = core_grant::is_owner(
            core_people::PersonId(writer),
            &folded.grant,
            &folded.people,
        );
        let writer_reader = if is_owner {
            crate::view::Reader::Everything {
                reader: writer,
                at: row.stamp.when,
            }
        } else {
            crate::view::Reader::Value(core_scope::ScopeValue::nothing(writer, row.stamp.when))
        };
        Some(HeardRow {
            key: key.clone(),
            basis: row.stamp.basis,
            writer,
            writer_reader,
            roster,
        })
    }
}

fn heard_roster_of(
    view: &dyn View,
    key: &core_rows::store::RowKey,
    row: &core_rows::store::Row,
) -> Option<HeardRoster> {
    use core_rows::conversation::{ConversationBody, Within, conversation_of};
    let conv_key = conversation_of(key)?;
    let conv_row = view.get(&conv_key)?;
    let conv: ConversationBody = conv_row.read_in_form().ok()?;
    match conv.within? {
        Within::Thread(thread_id) => {
            let thread_row = view.get(&core_rows::store::RowKey::by_id(
                core_scope::TABLE_THREAD,
                thread_id,
            ))?;
            let thread =
                core_scope::thread::PrivateThread::of_thread(&thread_id, &thread_row.body).ok()?;
            if !row.place.is_inside(thread.place()) {
                return None;
            }
            let mut threads = vec![thread_id];
            for (_, trow) in crate::judge::covering_thread_rows(view, &row.place) {
                let other = core_scope::thread::PrivateThread::from_bytes(&trow.body).ok()?;
                if row.place.is_inside(other.place()) && !threads.contains(&other.thread()) {
                    threads.push(other.thread());
                }
            }
            Some(HeardRoster::Threads {
                room: Some(thread.room()),
                threads,
                place: row.place,
            })
        }
        Within::Room(room_id) => {
            let room_row = view.get(&core_rows::store::RowKey::by_id(
                core_scope::TABLE_ROOM,
                room_id,
            ))?;
            let room = core_scope::room::RoomRoster::from_bytes(&room_row.body).ok()?;
            let covering = crate::judge::covering_thread_rows(view, &row.place);
            if !covering.is_empty() {
                let mut threads = Vec::with_capacity(covering.len());
                for (_, trow) in covering {
                    let thread = core_scope::thread::PrivateThread::from_bytes(&trow.body).ok()?;
                    if !row.place.is_inside(thread.place()) || thread.room() != room_id {
                        return None;
                    }
                    threads.push(thread.thread());
                }
                return Some(HeardRoster::Threads {
                    room: Some(room_id),
                    threads,
                    place: row.place,
                });
            }
            row.place
                .is_inside(room.place())
                .then_some(HeardRoster::Room(room_id))
        }
    }
}

impl CoreFacts<'_> {
    /// Returns the single chosen Grant basis decided before execution.
    pub fn grant_basis(&self) -> &core_decls::grant::GrantBasis {
        &self.grant_basis
    }

    /// Active registered act-power descriptors derived from `self.tables` and `self.folded`'s
    /// in-force catalogue (only in-force declarations participate).
    pub fn active_act_power_descriptors(
        &self,
    ) -> std::vec::IntoIter<core_grant::ActPowerDescriptor> {
        self.folded.active_act_power_descriptors(self.tables)
    }

    /// Looks up the active registered act-power descriptor for `verb`, if in force.
    pub fn act_power_descriptor(&self, verb: &Name) -> Option<core_grant::ActPowerDescriptor> {
        self.folded.act_power_descriptor(self.tables, verb)
    }

    /// Unified Grant act-power judgement on `self.folded` (hand-off for switch and Gate callers).
    pub fn act_power_at(
        &self,
        query: &core_grant::ActPowerQuery<'_>,
    ) -> core_grant::ActPowerJudgement {
        match query.context {
            core_grant::ActPowerContext::Live { .. } => {
                crate::judge::judge_act_power_with_max_hops_folded(
                    self.folded,
                    &self.tables.keys,
                    query.chain,
                    query,
                )
            }
            core_grant::ActPowerContext::Historical { .. } => self.folded.act_power_at(query),
        }
    }
}

/// The body of one of the core's own verbs.
pub type CoreVerbFn =
    fn(cx: &core_pack_api::ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal>;

/// One of the core's own verbs: its declaration (the same form a pack's verb has) and its body.
#[derive(Clone)]
pub struct CoreVerb {
    pub decl: VerbDecl,
    pub run: CoreVerbFn,
}

/// One row the narrowed view gave out to a body (step 2, 5.2 R4: "the core records what the
/// view served"). The floor of a send and the readers of a derived row are taken from these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedRow {
    pub key: core_rows::store::RowKey,
    pub version: Id,
    pub place: Place,
    pub written: Moment,
    /// The part of the row's bytes that was given out, from and up to; `None`: the whole row.
    /// Only the core's view can witness a part: Run's read coverage is summed from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<(u64, u64)>,
    /// The row's readers field AT THE SERVE (the served floor, decision D4): the floor of the act is the meet of these
    /// values ([`served_floor`]), never a key looked up again at the write. `None`: the row was not held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<core_rows::readers::Readers>,
}

/// The served floor (decision D4): the meet of the readers fields of `served`, met with `more` (an inner act's floor,
/// a hook's); absent when nothing served was held.
pub fn served_floor<'a>(served: impl IntoIterator<Item = &'a ServedRow>, more: impl IntoIterator<Item = Option<&'a core_rows::readers::Readers>>) -> Option<core_rows::readers::Readers> {
    served.into_iter().map(|s| s.readers.as_ref()).chain(more).fold(None, |floor, r| core_rows::readers::Readers::meet_fields(floor.as_ref(), r))
}

/// How an act ended, as a receipt says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReceiptEnd {
    Applied,
    Refused,
    Held,
    Dropped,
    IntentWritten,
    OutcomeRecorded,
    FirstCommit,
    Received,
    /// The short commit that records that a read outside leaves, before it leaves (card T12).
    ReadLeft,
}

/// The receipt of one act: who, when, on what basis, what changed (DESIGN.md 3.10). Written in
/// the same commit as the change, or not at all (GA-1). A row of the table `gate.receipt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: ReceiptId,
    pub call: CallId,
    pub verb: Name,
    /// The proved actor, and who the act was for.
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    pub at: Moment,
    pub machine: Id,
    /// On what basis: the ids of the Grants the act ran under; empty for the first commit and for
    /// a refusal before any Grant was found.
    pub under: Vec<Id>,
    pub end: ReceiptEnd,
    /// The declared word the act ended in: a refusal's word, or, for a done act (`end` says which), the receipt
    /// word of its own pack that the body named (`core_pack_api::Answer::ends_in`).
    pub word: Option<Name>,
    /// What changed: the keys the commit put or deleted (never a row's content).
    pub changed: Vec<core_rows::store::RowKey>,
    /// The signed acts appended in this commit.
    pub acts: Vec<core_vault::ActId>,
    /// The outer act, when a body called this one.
    pub outer: Option<CallId>,
    /// HOW the actor was proved, in People's words (card T23: `core_people::HowProved::says`): a key of their
    /// own, their kit, or the machine's word (a sign-in). A sign-in is never called a key. `None`: the actor is
    /// no person a caller proved. Left out of the bytes when `None`: a receipt is NEVER coded by position (its
    /// stored form is the form with names, `core_rows::form`); a coder by position would read a wrong row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proved: Option<String>,
    /// WHAT MADE THE WORDS of the act (need N4): the model that last answered in the try this act is a step of, the
    /// model that answer named when it was another one, and the kit the model was handed. The Gate stamps it from
    /// the try (`core_run::TryRow::made_with`); a body names a model only through `core_pack_api::Answer::served_by_model`
    /// of a verb declared for it. `None`: no model answered in the act's try so far, the act is a step of no try
    /// and no model answered it (a person's own act), or the receipt was stored before the field. Left out of the
    /// bytes when `None`, so a receipt stored before it reads, and is written again, unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_with: Option<core_rows::act::MadeWith>,
    /// Need G34: the carriage of an act a bridge forwarded for its actor (bridge, pin, session, step). `None`: no
    /// forward. Left out of the bytes when `None`, so a receipt stored before it reads, and is written again, unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedBy>,
    /// WHAT THE ACT PAID a far side (needs WEB-N2 and G21): the provider-billed actual cost (`estimated: false`), or
    /// the estimated list price (`estimated: true`) when a valid paid response omitted provider billing
    /// (`core_pack_api::Answer::cost`). The Gate writes it only for an act that made a paid
    /// read or held money on a line. `None`: the act paid nothing, nobody said how much, or the receipt was stored
    /// before the field. Left out of the bytes when `None`, so a receipt stored before it reads, and is written
    /// again, unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<core_rows::act::Cost>,
    /// True when a shallow copy answered a search offline from its local rows only because the
    /// home machine could not be reached (`oneiron-arch-0023b:518,538`), and when the act's deadline
    /// cut a read of its body (`core_pack_api::ActInput::deadline_ms`): the answer is of what the
    /// read found by then. Left out when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub partial: bool,
    /// Keys of rows given to this act that have at least one version beside visible to the caller.
    /// Filled in the answer only, never stored, and left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions_beside: Vec<core_rows::store::RowKey>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// The header of the act a commit belongs to. `commit.rs` makes the receipt and the stamp from it.
#[derive(Clone, Debug)]
pub struct ActHeader {
    pub call: CallId,
    pub verb: Name,
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    pub under: Vec<Id>,
    pub origin: Origin,
    /// HOW People proved the act's actor (card T23), when the actor is a person a caller proved: the receipt says
    /// it. `None`: a machine, a pack, a body's call of another verb, and the core's own commits.
    pub proved: Option<core_people::HowProved>,
}

/// Everything one commit holds. `commit.rs` is the only place that applies it.
#[derive(Clone, Debug)]
pub struct CommitPlan {
    pub header: ActHeader,
    pub end: ReceiptEnd,
    /// The word of a refusal or a drop.
    pub word: Option<Name>,
    /// Rows to stamp with this act: the body's batch joined with the Gate's own rows (a held act,
    /// a spent answer, the key of the call, what a changed key's hook owes, markers).
    pub batch: Batch,
    /// Rows that arrive already stamped (from another machine, through Replica's `receive`).
    pub arrived: Vec<Op>,
    /// Signed acts to append and fold in this commit, already signed.
    pub acts: Vec<SignedAct>,
    /// Markers this commit clears (each still the one that was taken, ST-3).
    pub clear: Vec<Marker>,
    /// The answer to keep for a repeat of the same call (GA-3); `None` for a verb that says its
    /// answer is not kept, and for a refusal (a refusal is not kept as the act's answer).
    pub keep_answer: Option<Vec<u8>>,
}

/// The answer to a commit that landed.
#[derive(Clone, Debug)]
pub struct CommitDone {
    pub committed: core_rows::store::Committed,
    pub receipt: Receipt,
}

/// One read state: a snapshot and the folded state that belongs to it. A judgement never mixes
/// an old fold with a new snapshot (`folded.store_seq == snapshot.seq()`).
#[derive(Clone)]
pub struct ReadState {
    pub snapshot: core_store::Snapshot,
    pub folded: Arc<crate::folded::Folded>,
    pub tables: Arc<Tables>,
    pub verbs: Arc<crate::verbs::VerbTable>,
    pub copy: core_rows::replica::CopyState,
    pub machine: Id,
    pub times: Times,
}


#[cfg(test)]
mod person_labels_tests {
    use super::person_labels_of;
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_memory::life::PresenceState;
    use core_memory::lineage::{Lineage, SealCause, lineage_key};
    use core_memory::marks::{ArchiveMark, Mark, archive_key_of, mark_key_of};
    use core_people::person::{KIND_PERSON, PersonRow, edit_aliases, person_draft};
    use core_people::{PeoplePart, PersonId, PersonKind, Standing};
    use core_rows::memory::{
        EntityBody, EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, entity_draft,
    };
    use core_rows::readers::Readers;
    use core_rows::scope::{Moment, Place, level};
    use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
    use core_store::Store;

    fn pid(tag: &str) -> PersonId {
        PersonId(Id::of(Purpose::new("test.person_labels"), &[tag.as_bytes()]))
    }

    fn world() -> Place {
        Place::whole_world(Id::of(Purpose::new("test.person_labels"), &[b"world"]))
    }

    fn person_row(person: PersonId, label: &str) -> PersonRow {
        PersonRow {
            person,
            kind: PersonKind::Human,
            standing: Standing::In,
            label: label.into(),
            first: false,
            face: None,
        }
    }

    #[test]
    fn person_labels_of_returns_only_shown_unsealed_label_and_aliases() {
        let (store, mut handle) = Store::open_in_memory();
        let stamp = Stamp {
            who: pid("owner").0,
            when: Moment(10),
            basis: Id::of(Purpose::new("test.person_labels"), &[b"act"]),
            machine: Id::of(Purpose::new("test.person_labels"), &[b"machine"]),
        };
        let apply = |handle: &mut core_store::WriteHandle, batch: Batch| {
            handle.apply(Change::from_batch(batch, &stamp)).unwrap();
        };

        let live = pid("live");
        let empty_label = pid("empty_label");
        let missing = pid("missing");
        let corrupt_bytes = pid("corrupt_bytes");
        let wrong_kind = pid("wrong_kind");
        let deleted = pid("deleted");
        let erased = pid("erased");
        let archived = pid("archived");
        let sealed_level = pid("sealed_level");
        let sealed_lineage = pid("sealed_lineage");
        let bad_lineage = pid("bad_lineage");
        let held_readers = pid("held_readers");

        let mut part = PeoplePart::default();
        for p in [
            live,
            empty_label,
            deleted,
            erased,
            archived,
            sealed_level,
            sealed_lineage,
            bad_lineage,
            held_readers,
        ] {
            part.admit(p, PersonKind::Human);
        }

        let mut batch = Batch::new()
            .put(person_draft(&person_row(live, "Ariadne"), world()))
            .put(person_draft(&person_row(empty_label, ""), world()))
            .put(Draft::new(
                RowKey::by_id(TABLE_ENTITY, corrupt_bytes.0),
                KIND_PERSON,
                world(),
                b"not-an-entity".to_vec(),
            ))
            .put(entity_draft(
                EntityId(wrong_kind.0),
                world(),
                &EntityBody::new(Name::new("test.other"), "WrongKind"),
            ))
            .put(person_draft(&person_row(deleted, "Deleted"), world()))
            .put(person_draft(&person_row(erased, "Erased"), world()))
            .put(person_draft(&person_row(archived, "Archived"), world()))
            .put(person_draft(
                &person_row(sealed_lineage, "LineageSealed"),
                world(),
            ))
            .put(person_draft(&person_row(bad_lineage, "BadLineage"), world()));

        // Sealed by EntityBody::level == level::SEALED.
        let mut sealed_body = EntityBody::new(KIND_PERSON, "SealedLevel")
            .with("kind", "human")
            .with("standing", "in");
        sealed_body.level = level::SEALED;
        batch = batch.put(entity_draft(EntityId(sealed_level.0), world(), &sealed_body));

        // Restricted by a `readers` field.
        batch = batch.put(
            person_draft(&person_row(held_readers, "Held"), world())
                .with_readers(Some(Readers::named([live.0]))),
        );

        // Marks, archive, sealed lineage, and unreadable lineage.
        let deleted_key = RowKey::by_id(TABLE_ENTITY, deleted.0);
        let erased_key = RowKey::by_id(TABLE_ENTITY, erased.0);
        let archived_key = RowKey::by_id(TABLE_ENTITY, archived.0);
        let sealed_lineage_key = RowKey::by_id(TABLE_ENTITY, sealed_lineage.0);
        let bad_lineage_key = RowKey::by_id(TABLE_ENTITY, bad_lineage.0);

        let sealed_lin = Lineage {
            sealed: Some(SealCause::SourceRedacted),
            ..Lineage::default()
        };

        batch = batch
            .put(core_memory::stored::draft(
                mark_key_of(&deleted_key),
                core_memory::shapes::KIND_DELETE_MARK,
                world(),
                &Mark::Deleted {
                    at: Moment(11),
                    by_retention: false,
                    parts: Vec::new(),
                    kind: Some(KIND_PERSON),
                },
            ))
            .put(core_memory::stored::draft(
                mark_key_of(&erased_key),
                core_memory::shapes::KIND_ERASE_MARK,
                world(),
                &Mark::Erased {
                    at: Moment(11),
                    case: erased_key.clone(),
                    stage: PresenceState::EraseBegun,
                    detail: None,
                    kind: Some(KIND_PERSON),
                },
            ))
            .put(core_memory::stored::draft(
                archive_key_of(&archived_key),
                KIND_ARCHIVE_MARK,
                world(),
                &ArchiveMark { at: Moment(11) },
            ))
            .put(core_memory::stored::draft(
                lineage_key(&sealed_lineage_key),
                KIND_LINEAGE,
                world(),
                &sealed_lin,
            ))
            .put(Draft::new(
                lineage_key(&bad_lineage_key),
                KIND_LINEAGE,
                world(),
                b"corrupt-lineage".to_vec(),
            ));

        apply(&mut handle, batch);

        let snap = store.snapshot();
        let add_live_alias =
            edit_aliases(&snap, &part, live, &["Ari".into()], &[], world()).unwrap();
        let add_empty_alias =
            edit_aliases(&snap, &part, empty_label, &["Blank".into()], &[], world()).unwrap();
        apply(&mut handle, add_live_alias);
        apply(&mut handle, add_empty_alias);

        let snap = store.snapshot();
        assert_eq!(
            person_labels_of(&snap, &live),
            Some((Some("Ariadne".to_string()), vec!["Ari".to_string()]))
        );
        assert_eq!(
            person_labels_of(&snap, &empty_label),
            Some((None, vec!["Blank".to_string()]))
        );
        for rejected in [
            missing,
            corrupt_bytes,
            wrong_kind,
            deleted,
            erased,
            archived,
            sealed_level,
            sealed_lineage,
            bad_lineage,
            held_readers,
        ] {
            assert_eq!(
                person_labels_of(&snap, &rejected),
                None,
                "expected None for rejected person row {rejected:?}"
            );
        }
    }
}
