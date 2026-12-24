//! Step 4's pilot: one proof on the core's Store (step 3, 1.19, the row "pilot, first in time").
//!
//! The tool, one model: call-sequence fuzzing against a reference model, with `proptest` and
//! `proptest-state-machine`. The system under test is the REAL Store on disk in a temporary
//! folder (`core_store::Store::open_on`, or `Store::open_lmdb_on` with the feature `lmdb` and
//! `STORE_PILOT_ENGINE=lmdb`), over the Store's files value for proofs, `core_store::StepFiles`, which
//! stops a commit or a compaction after any named step. After every call the Store is
//! compared with the model: every row (raw and shown), every marker and its token, the feed kept,
//! each reader's cursor and what it may read next, what each reader holds when it applies what it
//! was told (on every key), the table of kinds, the large bytes, and every snapshot still held.
//! A crash after any of the seven steps of a commit must leave the change whole or absent, and
//! give no proof of commit; a crash after any of the seven steps of a compaction must leave the
//! same moment, the old log whole or the new image, and no file left over. The model then follows
//! what the Store kept. The move of a large file (`WriteHandle::move_large`, objective 52) is a
//! call too, whole and stopped after any of its seven steps: a blob a row uses reads whole after
//! every call and every open, and after an open or a scrub no file of the folder holds the bytes
//! of a blob no row uses.
//!
//! What is proved, by step 3's ids (part 1.3): ST-1 (a second open is refused, and a refused
//! open does not free the first one's lock), ST-2 (commits and compactions), ST-3, ST-8 (with
//! the mend of PF-1, store-20); ST-5 and ST-7 as far as the same calls reach them; ST-4 only as
//! "another build's stamp is refused"; Secret's SE-7 as far as the Store's proof of commit goes;
//! schedule-8's bounded scan. See `PILOT.md`.
//!
//! - `model`: the reference model (maps, a token counter, the feed as a list, cursors, kinds).
//! - `calls`: the transitions and their weights (the reference state machine of the tool).
//! - `pilot`: the real Store beside the model, and the comparison.
//!
//! Everything is test code: the crate has no library surface.

#[cfg(test)]
mod calls;
#[cfg(test)]
mod model;
#[cfg(test)]
mod pilot;
#[cfg(test)]
mod runs;
#[cfg(test)]
mod tests;
