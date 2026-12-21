//! The sentences of the gate (brief section 6) as far as the core as it is reaches them, each named as its part.

use crate::*;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use pack_git_bridge::forms::{LfsBytes, LfsGetArgs, LfsVerified, LfsVerifyArgs};

/// Sentence 9, its second half: after `git.origin.move` a push that expects the old number is refused and moves
/// nothing; one that expects the new number passes the origin's check and meets the next rule (its commit's objects
/// are not here: G3, G32).
#[test]
fn sentence_9_after_git_origin_move_a_push_that_expects_the_old_number_is_refused_git_not_origin_here() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let moved: OriginMoved = owner(&mut vault, verbs::ORIGIN_MOVE, &OriginMoveArgs { repository, machine: id("the second machine") });
    assert_eq!(moved.number, 2);
    let stale = push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(1))]);
    assert_eq!(refused_word(&stale), "git.not_origin_here");
    let fresh = push(&mut vault, repository, 2, vec![update("refs/heads/main", None, Some(1))]);
    assert_eq!(refused_word(&fresh), "git.ref_refused", "the new number passes the origin's check");
    assert!(refs(&mut vault, repository).is_empty(), "no refused push moved a ref");
}

/// Sentence 9: a repository with no origin set takes no ref write.
#[test]
fn sentence_9_a_ref_write_where_no_origin_is_set_answers_git_not_origin_here() {
    let mut vault = vault();
    let named: RepositoryNamed = owner(&mut vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a repository".into(), kept: Kept::InVault, came_from: String::new() });
    let answer = push(&mut vault, named.repository, 0, vec![update("refs/heads/main", None, Some(1))]);
    assert_eq!(refused_word(&answer), "git.not_origin_here");
}

/// Sentence 5, its first half: a caller without `git.refs` for the repository gets no ref. First the member who
/// holds the power at the repository's project reads the repository's origin (the read answers at all; no ref can
/// stand in this build: G3, G32); a member of another world who holds it there is told the repository is not there;
/// without the power the Gate refuses.
#[test]
fn sentence_5_a_caller_without_git_refs_for_the_repository_gets_no_ref() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::REFS, &RefsArgs { repository }, home()), CallAnswer::Refused { .. }), "no role preset holds git.refs");
    vault.give(Holder::person(member.person), None, &[verbs::REFS], Reach::At(home()));
    let seen: RefsSeen = done_as(call(&mut vault, Some(&member.key), verbs::REFS, &RefsArgs { repository }, home()));
    assert_eq!(seen.origin.map(|origin| origin.number), Some(1), "the member given git.refs at home reads the origin");
    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    vault.give(Holder::person(outsider.person), None, &[verbs::REFS], Reach::At(elsewhere()));
    assert_eq!(refused_word(&call(&mut vault, Some(&outsider.key), verbs::REFS, &RefsArgs { repository }, elsewhere())), "git.not_there");
    assert!(matches!(call(&mut vault, Some(&outsider.key), verbs::REFS, &RefsArgs { repository }, home()), CallAnswer::Refused { .. }));
}

/// Sentence 4, the part of it the core reaches today: a push lands whole or not at all at the Gate. Of two creates,
/// one names a commit whose objects are not here: neither lands. The race of two pushes on one ref is the pure
/// rules' property (no ref can stand through the base host in this build: G3, G32); the stop of a process between
/// steps of a push with a pack is NOT tested here (G3, G32).
#[test]
fn sentence_4_part_a_push_with_a_move_whose_objects_are_not_here_lands_no_move() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let missing = push(&mut vault, repository, 1, vec![update("refs/heads/next", None, Some(2)), update("refs/heads/far", None, Some(9))]);
    assert_eq!(refused_word(&missing), "git.ref_refused");
    assert!(refs(&mut vault, repository).is_empty(), "no move of a refused push landed");
}

/// Sentence 3, through the verbs (the git-lfs HTTP paths wait for G16, a host's staging of a large body for G3): a
/// body that does not match its SHA-256, or its size, answers `git.lfs_digest_differs` and stores nothing; a true one
/// comes back down whole and in stretches; the same bytes in two repositories are one copy in the Store.
#[test]
fn sentence_3_a_large_file_up_and_down_a_body_that_does_not_match_its_sha256_answers_git_lfs_digest_differs_and_the_bytes_are_one_copy() {
    let mut vault = vault();
    let first = repository(&mut vault);
    let second = repository(&mut vault);
    let bytes = b"large-file-marker-wren: the bytes of one large file".to_vec();
    let other = lfs_oid(b"other bytes");
    assert_eq!(refused_word(&lfs_put(&mut vault, first, other, bytes.len() as u64, &bytes)), "git.lfs_digest_differs");
    assert_eq!(refused_word(&lfs_put(&mut vault, first, lfs_oid(&bytes), bytes.len() as u64 + 1, &bytes)), "git.lfs_digest_differs");
    assert!(vault.large_bytes_holding(b"large-file-marker-wren").is_empty(), "a refused body leaves no byte");
    vault.reopen();
    assert!(lfs_put_true(&mut vault, first, &bytes));
    assert!(!lfs_put_true(&mut vault, first, &bytes), "a second put of the same file writes nothing");
    let down: LfsBytes = owner(&mut vault, verbs::LFS_GET, &LfsGetArgs { repository: first, oid: lfs_oid(&bytes), from: 0, len: u64::MAX });
    assert_eq!(down, LfsBytes { size: bytes.len() as u64, bytes: bytes.clone() });
    let stretch: LfsBytes = owner(&mut vault, verbs::LFS_GET, &LfsGetArgs { repository: first, oid: lfs_oid(&bytes), from: 5, len: 4 });
    assert_eq!(stretch.bytes, bytes[5..9].to_vec());
    let verified: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: first, oid: lfs_oid(&bytes), size: bytes.len() as u64 });
    assert!(verified.present);
    let wrong_size: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: first, oid: lfs_oid(&bytes), size: 1 });
    assert!(!wrong_size.present);
    let elsewhere_first: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: second, oid: lfs_oid(&bytes), size: bytes.len() as u64 });
    assert!(!elsewhere_first.present, "a file of one repository is not here for another");
    assert!(lfs_put_true(&mut vault, second, &bytes));
    assert_eq!(vault.large_bytes_holding(b"large-file-marker-wren").len(), 1, "the bytes of two repositories' rows are one copy");
}

/// Sentence 8, its ask (the reading's HIGH line), as the Owner's ruling has it: the Owner's own plain push of a
/// delete is neither refused for a forcing verb nor held: it reaches the landing rules at once (no ref can stand in
/// this build, so it finds the branch absent: `git.ref_moved`). A member's plain push of it is refused and names the
/// forcing verb; `git.push.force` is HELD for the Owner's one confirm. Nothing lands before the yes; after it the
/// act runs once and finds the branch absent: `git.ref_moved`.
#[test]
fn sentence_8_a_members_force_of_the_protected_branch_is_held_for_an_ask_and_lands_nothing_until_the_yes() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let delete = PushArgs { repository, expect_origin: 1, moves: vec![update("refs/heads/main", Some(1), None)] };
    let owners = call(&mut vault, None, verbs::PUSH, &delete, home());
    assert_eq!(refused_word(&owners), "git.ref_moved", "the Owner's plain push is taken as it is: {owners:?}");
    let member = vault.let_in("a member", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::PUSH, verbs::PUSH_FORCE], Reach::At(home()));
    let plain = match call(&mut vault, Some(&member.key), verbs::PUSH, &delete, home()) {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            let refusals = vault.ticks_and_refusals(8).1;
            assert!(refusals.iter().any(|r| r.word.as_str() == "git.needs_push_force" && r.why.contains("git.push.force")), "the refusal names the forcing verb: {refusals:?}");
            None
        }
        other => Some(other),
    };
    if let Some(plain) = plain {
        assert_eq!(refused_word(&plain), "git.needs_push_force");
        assert!(refusal_text(&plain).contains("git.push.force"), "the refusal names the forcing verb");
    }
    for who in [Some(&member.key)] {
        let asked = call(&mut vault, who, verbs::PUSH_FORCE, &delete, home());
        let CallAnswer::Held { held, receipt } = asked else { panic!("a forcing push is held for an ask: {asked:?}") };
        assert!(vault.ticks(8).iter().all(|r| r.call != receipt.call), "the held push does not run before the yes");
        assert!(refs(&mut vault, repository).is_empty());
        vault.answer_the_ask_of(held);
        let (_, refusals) = vault.ticks_and_refusals(8);
        assert_eq!(refusals.iter().filter(|r| r.word.as_str() == "git.ref_moved").count(), 1, "after the yes the push ran once and found no branch to delete: {refusals:?}");
    }
}

/// The reading's MED line on `git.origin.move`: a member who holds the verb is held for an ask (the Gate's), and
/// after the Owner's yes the body still refuses: the origin moves only by the Owner's own call.
#[test]
fn git_origin_move_by_a_member_who_holds_the_verb_is_refused_and_the_origin_stays() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::ORIGIN_MOVE], Reach::At(home()));
    let moved = call(&mut vault, Some(&member.key), verbs::ORIGIN_MOVE, &OriginMoveArgs { repository, machine: id("a machine the member names") }, home());
    let refusals = match moved {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks_and_refusals(8).1.into_iter().map(|r| r.word.to_string()).collect()
        }
        other => vec![refused_word(&other)],
    };
    assert_eq!(refusals, vec!["gate.opening_required".to_owned()]);
    assert_eq!(seen(&mut vault, repository).origin.map(|origin| (origin.machine, origin.number)), Some((id("the first machine"), 1)));
}

/// Sentence 9 and the reading's LOW line on the stale number: the refusal names no origin number, so a holder of
/// `git.push` who was not given `git.refs` does not learn it.
#[test]
fn sentence_9_a_push_refused_for_a_stale_origin_names_no_origin_number() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    for machine in ["the second machine", "the third machine"] {
        let _: OriginMoved = owner(&mut vault, verbs::ORIGIN_MOVE, &OriginMoveArgs { repository, machine: id(machine) });
    }
    let stale = push(&mut vault, repository, 1, vec![update("refs/heads/main", None, Some(1))]);
    assert_eq!(refused_word(&stale), "git.not_origin_here");
    let why = refusal_text(&stale);
    assert!(!why.chars().any(|c| c.is_ascii_digit()), "the refusal names no number: {why}");
}
