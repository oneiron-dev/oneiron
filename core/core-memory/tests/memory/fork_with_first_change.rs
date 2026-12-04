//! Need G37, the lead's line DOCED-FORK-TEXT: a fork and its first change in ONE batch. Before, a body that opened a
//! fork could not edit it in the same act: the edit read the fork's line from a view that did not hold it yet, and
//! core-memory refused it (`memory.not_shown`).

use super::body_moves::{everyone, human, page_kind};
use super::text_ops::{a_page, read, replace};
use core_memory::narrowed::{ReaderScope, ScopedMemory};
use core_memory::*;
use core_rows::memory::MemoryCalls;

#[test]
fn a_fork_opened_with_its_first_change_in_one_batch_reads_the_change_and_leaves_the_head() {
    let mut v = super::body_moves::Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the heron stands");
    let r = read(&v, doc, None);
    let door = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    let (fork_alone, _) = door.fork_at(&v.view(), &page_kind(), &human(20), doc, &r.version).expect("a fork alone");
    let refused = door.edit(&v.view(), &page_kind(), &human(20), fork_alone, &r.version, vec![replace(&r, 4, 9, "crane")], Source::UserStated, &[]);
    assert!(refused.is_err(), "the fork's line is not in the view before its batch lands");

    let (fork, version, batch) = door.fork_at_and_edit(&v.view(), &page_kind(), &human(20), doc, &r.version, vec![replace(&r, 4, 9, "crane")], Source::UserStated, &[]).expect("the fork and its first change");
    v.apply(&human(20), batch);
    let on_fork = read(&v, fork, None);
    assert_eq!(on_fork.text, "the crane stands", "the fork holds its first change");
    assert_eq!(on_fork.version, version, "the version answered is the fork's as it stands");
    assert_eq!(read(&v, doc, None).text, "the heron stands", "the head is as it was");
    let (_, batch) = import_document(&v.view(), &page_kind(), &human(30), doc, fork, &version).expect("an accept by merge");
    v.apply(&human(30), batch);
    assert_eq!(read(&v, doc, None).text, "the crane stands", "the change comes into the head by an import, as any fork's");
}
