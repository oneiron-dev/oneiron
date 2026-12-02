//! The code verification pack in a real, rooted vault through the base host and the Gate (`proofs-host`). ONE test
//! binary: the four tests every pack owes, the three task verbs against the landed `tasks` pack, and the filler's
//! entry asked by the landed queue's own step (`queue_reads`).

// The queue's own stand-in of `code-history` (not built), read in place: one stand-in for both packs' tests.
#[allow(dead_code)]
#[path = "../../../pack-merge-queue/tests/queue/code_stand_in.rs"]
mod code_stand_in;
mod owed;
mod queue_reads;
