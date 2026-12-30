//! The first commit (step 2, 4.5 "The first commit: the same in all three"; step 3, 1.4 "an
//! empty folder -> the first commit -> made, not rooted"). One commit, not signed, on this
//! machine, receipt number one with the basis "first commit" (`ReceiptEnd::FirstCommit`, no Grant
//! under it). Each line is the notion's own function; the Gate only joins the batches.
//!
//! | Line of step 2 | Made by |
//! |---|---|
//! | Store: a storage id of this copy | `core_rows::store::storage_id_draft` |
//! | Pack: the core's own catalogue row | `core_pack::first_commit` |
//! | Setting: one row per key at its accepted default, the role table among them | `core_setting::first_commit` |
//! | People: the first person | `core_people::person::first_person` |
//! | Grant: the default Grants | `core_grant::rows::first_commit` |
//! | Project: the root project, its board the first person, no lead | `core_project::moves::first_commit` |
//! | Schedule: the due rows of the core's own jobs | `core_schedule::arm_jobs_in_force` |
//! | Memory: the row that says its erase marks are all found by key | `core_memory::erase_marks_by_key` |
//! | Memory: the row that says its order of entity rows by time is built | `core_memory::index::order_owed` |
//! | Gate: its local row; receipt number one | `super::local_batch`; the commit door |
//!
//! A machine that joins later writes the first line only (step 2, 4.5; Replica's copies: "a store
//! a copy comes back into must have its first commit only as far as its storage id").

use super::{LocalRow, MadeWith, OpenExtra, Start, local_batch, plan_of, vault_place};
use super::{PURPOSE_DEFAULT_GRANTS, PURPOSE_FIRST_PERSON, PURPOSE_STORAGE_ID, VERB_FIRST_COMMIT};
use crate::tables::jobs_for_schedule;
use crate::types::{CommitDone, Origin, ReceiptEnd, Times};
use crate::{CallId, Gate, commit};
use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_grant::fold::DefaultLine;
use core_pack_api::Declaration;
use core_people::{PeoplePart, PersonId};
use core_base::register::Refusal;
use core_rows::store::{Batch, Expected};

/// The engine's default Grants of a bare node, as lines (ARCH-0093 1.5: "whatever is 'on by
/// default' is a line of the vault-creation batch").
// TRIAL[gate-g6-5]: no notion and no design part lists the engine's default Grants of a bare node (Grant takes them as an argument); built: none, so the first commit's Grants are the first person's Owner Grant alone.
pub(crate) fn default_grants() -> Vec<DefaultLine> {
    Vec::new()
}

/// The digest of the build's table of default Grants, by which a reader proves them
/// (`FirstGrants::build_table`).
pub(crate) fn default_grants_digest(lines: &[DefaultLine]) -> [u8; 32] {
    let bytes = postcard::to_allocvec(lines).expect("default lines hold ids, names and sets, which always encode");
    *Id::of(PURPOSE_DEFAULT_GRANTS, &[&bytes]).as_bytes()
}

/// Writes the first commit of an empty store and moves the Gate to it.
pub(super) fn write(gate: &mut Gate, core: &Declaration, start: &Start, label: &str, extra: &OpenExtra, times: Times) -> Result<CommitDone, Refusal> {
    let place = vault_place();
    let view = gate.store.snapshot();
    // The stamp of every row of this commit names this copy: it has no profile yet.
    let storage = Id::of(PURPOSE_STORAGE_ID, &[&extra.fresh.draw(b"storage id")]);
    gate.machine = storage;
    // GA-10b: a copy that joins later has not joined until its pairing is answered and it has
    // taken the log in (`super::copy_state_here` reads it back so at every open).
    gate.copy = core_rows::replica::CopyState { storage, joined: !matches!(start, Start::Joining) };
    let call = CallId::of(&[b"first commit", &storage.to_stored()]);

    // Store: a storage id of this copy. It is not the vault's id.
    let storage_row = core_rows::store::storage_id_draft(storage, place);
    let mut batch = Batch::new().expect(storage_row.key.clone(), Expected::Absent).put(storage_row);

    let made_with = match start {
        // A machine that joins later: its own store row only. It never makes a first signed act.
        Start::Joining => {
            // The door writes no receipt for it (TRIAL[gate-j3-3]): the store holds `store.copy`
            // alone, the empty place Replica's restore needs (gate-g6-6 mended).
            let plan = plan_of(call, VERB_FIRST_COMMIT, Holder::machine(storage), Origin::FirstCommit, ReceiptEnd::FirstCommit, batch);
            return commit::commit_at(gate, plan, times);
        }
        Start::NoRootYet => MadeWith::NoRootYet,
        Start::OwnersKey => MadeWith::OwnersKey,
        Start::HostedFor { .. } => MadeWith::HostedFor,
    };
    let account = match start {
        Start::HostedFor { account } => Some(*account),
        _ => None,
    };

    // Card T26: this machine's signing key is made before the first commit. The rooting gives this key its
    // profile, so one key names the machine before a rooting and after.
    let machine_key = gate.keystore.generate();
    if !gate.keystore.is_saved() {
        gate.keystore.save()?;
    }
    let machine_pub = gate.keystore.public(&machine_key).ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "the key just made for this machine is not kept"))?;
    batch = batch.and(super::machine_key_batch(&view, &machine_pub));
    // The one name of this machine from its first commit on: the name of that key (the storage id names the copy).
    let machine = core_machine::MachineId::of_key(&machine_pub).0;
    gate.machine = machine;

    // Pack: the catalogue row of the core's own declaration (it owes `pack.rebuild_verb_table`).
    batch = batch.and(core_pack::first_commit(core, place)?);

    // Setting: one row per key with its accepted default; the role table `grant.role_scope` is
    // one of the keys (Grant's part of the declaration).
    batch = batch.and(core_setting::first_commit(&gate.tables.keys));

    // People: the first person, a human or an agent (DESIGN.md, "What a bare node can do", item
    // 1): the kind comes beside `OpenArgs` (`OpenExtra::first_person_kind`, a human by default).
    let kind = extra.first_person_kind;
    let first = PersonId(Id::of(PURPOSE_FIRST_PERSON, &[&extra.fresh.draw(b"first person")]));
    batch = batch.and(core_people::person::first_person(first, kind, label, place));

    // Grant: the first person is Owner, and the build's default Grants. Grant judges with
    // People's part as these rows make it: the first person, in (as Project's own first commit
    // makes it).
    let mut people = PeoplePart::default();
    people.admit(first, kind);
    let lines = default_grants();
    let digest = default_grants_digest(&lines);
    // TRIAL[gate-g6-8]: Grant seeds the ids of the first Grants with "the receipt id", which the commit door makes inside the commit; the first commit's call id seeds them instead.
    let (_, grants) = core_grant::rows::first_commit(first, lines, digest, &place, call.0, &people)?;
    batch = batch.and(grants);

    // Project: the root project, the vault itself; its board the first person, its lead empty.
    // OPEN[C-06]: the first person is written as the maker and made Owner by Grant's first Grants; if he rules that a vault made with no Owner named is refused, `open` refuses here instead.
    let (_, project) = core_project::moves::first_commit(&view, first, kind, place, times.recording)?;
    batch = batch.and(project);

    // Schedule: the due rows of the core's own jobs, from the values the first commit writes
    // (each key at its default). The first machine is the home machine.
    let jobs = jobs_for_schedule(&gate.tables, &gate.verbs);
    let in_force: core_schedule::InForce = gate.tables.keys.iter().map(|d| (d.name.clone(), d.default.clone())).collect();
    let arming = core_schedule::Arming { now: times.recording, place, this_copy: storage, armed_by: None };
    batch = batch.and(core_schedule::arm_jobs_in_force_with_zones(
        &view,
        &jobs,
        &in_force,
        &arming,
        true,
        &gate.known_zones,
    )?);

    // Memory: the row that says the rows beside its erase marks are all there (a new vault holds no mark), so
    // that no put of this vault scans every mark (`core_memory::erase_marks_by_key`).
    batch = batch.and(core_memory::erase_marks_by_key(&view, place.world));
    // Memory: the row that says its order of entity rows by time holds every row (a new vault holds none yet), so
    // that a later open owes nothing (row hole-list-index).
    batch = batch.and(core_memory::index::order_owed(&view, place.world));

    // Gate: its local row. Receipt number one is the door's (GA-1).
    batch = batch.and(local_batch(&view, &LocalRow { storage, made_with, account, machine: Some(machine), pairing: None }));

    let plan = plan_of(call, VERB_FIRST_COMMIT, Holder::person(first), Origin::FirstCommit, ReceiptEnd::FirstCommit, batch);
    commit::commit_at(gate, plan, times)
}
