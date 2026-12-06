//! The sentences of the gate (brief section 6) as far as the core as it is reaches them, each named as its part.

use crate::*;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;

/// Sentence 9, its second half: after `git.origin.move` a batch that expects the old number is refused, and the
/// refs stand as they were; the push that expects the new number lands.
#[test]
fn sentence_9_after_git_origin_move_a_push_that_expects_the_old_number_is_refused_git_not_origin_here() {
    let mut vault = vault();
    let repository = repository(&mut vault, &[1, 2]);
    let _: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(1))]));
    let moved: OriginMoved = owner(&mut vault, verbs::ORIGIN_MOVE, &OriginMoveArgs { repository, machine: id("the second machine") });
    assert_eq!(moved.number, 2);
    let stale = push(&mut vault, repository, 1, vec![update("refs/heads/main", Some(1), Some(2))]);
    assert_eq!(refused_word(&stale), "git.not_origin_here");
    assert_eq!(refs(&mut vault, repository), vec![("refs/heads/main".to_owned(), oid(1))], "the refused push moved nothing");
    let _: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 2, vec![update("refs/heads/main", Some(1), Some(2))]));
    assert_eq!(refs(&mut vault, repository), vec![("refs/heads/main".to_owned(), oid(2))]);
}

/// Sentence 9: a repository with no origin set takes no ref write.
#[test]
fn sentence_9_a_ref_write_where_no_origin_is_set_answers_git_not_origin_here() {
    let mut vault = vault();
    let named: RepositoryNamed = owner(&mut vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a repository".into(), kept: Kept::InVault, came_from: String::new() });
    let answer = push(&mut vault, named.repository, 0, vec![update("refs/heads/main", None, None)]);
    assert_eq!(refused_word(&answer), "git.not_origin_here");
}

/// Sentence 5, its first half: a caller without `git.refs` for the repository gets no ref. First the member who
/// holds the power at the repository's project reads the ref (the read gives refs at all); a member of another
/// world who holds it there is told the repository is not there; without the power the Gate refuses.
#[test]
fn sentence_5_a_caller_without_git_refs_for_the_repository_gets_no_ref() {
    let mut vault = vault();
    let repository = repository(&mut vault, &[1]);
    let _: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(1))]));
    let member = vault.let_in("a member", Some(home()));
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::REFS, &RefsArgs { repository }, home()), CallAnswer::Refused { .. }), "no role preset holds git.refs");
    vault.give(Holder::person(member.person), None, &[verbs::REFS], Reach::At(home()));
    let seen: RefsSeen = done_as(call(&mut vault, Some(&member.key), verbs::REFS, &RefsArgs { repository }, home()));
    assert_eq!(seen.refs.len(), 1, "the member given git.refs at home reads the ref");
    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    vault.give(Holder::person(outsider.person), None, &[verbs::REFS], Reach::At(elsewhere()));
    assert_eq!(refused_word(&call(&mut vault, Some(&outsider.key), verbs::REFS, &RefsArgs { repository }, elsewhere())), "git.not_there");
    assert!(matches!(call(&mut vault, Some(&outsider.key), verbs::REFS, &RefsArgs { repository }, home()), CallAnswer::Refused { .. }));
}

/// Sentence 4, the part of it the core reaches today: a push lands whole or not at all at the Gate. One move of two
/// names an old id that is not the ref's now: neither lands. And a push whose new id has no objects here lands
/// nothing. The stop of a process between steps of a push with a pack is NOT tested here (G3, G32).
#[test]
fn sentence_4_part_a_refused_move_lands_no_other_move_of_its_push() {
    let mut vault = vault();
    let repository = repository(&mut vault, &[1, 2]);
    let _: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(1))]));
    let raced = push(&mut vault, repository, 1, vec![update("refs/heads/next", None, Some(2)), update("refs/heads/main", Some(2), Some(1))]);
    assert_eq!(refused_word(&raced), "git.ref_moved");
    let missing = push(&mut vault, repository, 1, vec![update("refs/heads/next", None, Some(2)), update("refs/heads/far", None, Some(9))]);
    assert_eq!(refused_word(&missing), "git.ref_refused");
    let second_create = push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(2))]);
    assert_eq!(refused_word(&second_create), "git.ref_moved", "a create of a name that stands is a raced move");
    assert_eq!(refs(&mut vault, repository), vec![("refs/heads/main".to_owned(), oid(1))], "no move of a refused push landed");
}

/// Sentence 8, its keep half: a commit the vault still needs stays under its `git.keep` row when the ref that named
/// it is deleted, and a later push names it again with no pack.
#[test]
fn sentence_8_a_commit_the_vault_still_needs_stays_under_its_git_keep_row_after_its_ref_is_deleted() {
    let mut vault = vault();
    let repository = repository(&mut vault, &[1]);
    let _: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/topic", None, Some(1))]));
    let deleted: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/topic", Some(1), None)]));
    assert_eq!(deleted.moved, 1);
    assert!(refs(&mut vault, repository).is_empty());
    let again: pack_git_bridge::forms::Pushed = done_as(push(&mut vault, repository, 1, vec![update("refs/heads/topic", None, Some(1))]));
    assert_eq!(again.moved, 1, "the kept commit is still here after its only ref was deleted");
}
