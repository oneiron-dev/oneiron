//! The judge pack in a real, rooted vault through the base host (`proofs-host`): open, install, call, tick. One
//! binary. The sentences of the gate's second half are NOT PASSED (needs G1, G9, G176, G15; `NOTES.md`). Of the four
//! every pack owes, one is proved here (installed and used with no step by hand); the other three are NOT PASSED and
//! have no test: each needs a fit row that exists, and through the Gate the job is shown no label row yet (need
//! JUDGE-N1, and the label rows of `standing-questions`). The fit on rows that exist is proved as values in
//! `src/tests.rs`. ONE test here is red on purpose and kept on the lead's word (`labels_of_another_pack`): it shows
//! that the 60 label rows of a fixture pack are not given to the fit job, and turns green when the core gives them.

mod installed;
mod label_fixture;
mod labels_of_another_pack;
