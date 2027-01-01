use super::laboratory::*;
use pack_notes::forms::{ListArgs, Status};
use pack_notes::note_lifecycle::*;
use pack_notes::{verbs, words};
use proptest::prelude::*;

proptest! {
    #[test]
    fn a_granted_seal_freezes_the_head_and_requires_approval_to_archive(
        original in any::<u8>(),
        changes in prop::collection::vec(any::<(u8, bool, bool, bool)>(), 1..40),
    ) {
        let mut seal = None;
        for (text, approved, owner, archived) in changes {
            if approved {
                seal = Some(seal_once(seal, original));
            }
            let action = edit_action(seal.is_some(), seal.is_some());
            if let Some(frozen) = seal {
                prop_assert_eq!(action, EditAction::ForkDraft);
                prop_assert_eq!(seal_once(seal, text), original);
                prop_assert_eq!(frozen, original);
                prop_assert_eq!(archive_or_restore_allowed(true, owner), owner);
            } else {
                prop_assert_eq!(action, EditAction::InPlace);
                prop_assert!(archive_or_restore_allowed(false, owner));
            }
            let state = note_status(archived, false, seal.is_some());
            prop_assert_eq!(state == NoteStatus::Sealed, seal.is_some() && !archived);
        }
    }
}

#[test]
fn a_member_editing_between_approval_requests_keeps_only_the_first_request() {
    use core_gate::core_body::part_b::opening_request::words::OPENING_REQUEST_WAITS;
    use core_gate::types::CallAnswer;

    let mut n = Notes::open();
    let bea = Some(n.member("Bea"));
    let id = n.write(None, &note("conduct", "Rule", "v0"));
    let ask = n.answer(bea, verbs::APPROVE, &named(id));
    assert!(matches!(ask, CallAnswer::Held { .. }), "{ask:?}");
    let pending = |n: &mut Notes| {
        let [request] = &n.v.open_asks()[..] else {
            panic!("one approval request")
        };
        assert_eq!(request.opening.as_ref().unwrap().key, verbs::APPROVE);
        request.ask
    };
    let original = pending(&mut n);
    for _ in 0..2 {
        assert_eq!(n.edit(bea, id, "v0").note, id);
    }
    assert_eq!(n.no(bea, verbs::APPROVE, &named(id)), OPENING_REQUEST_WAITS);
    assert_eq!(pending(&mut n), original);
    n.v.deny_power_ask(original);
    n.v.tick_after(1);
    assert!(n.v.open_asks().is_empty());
    assert!(!n.view(None, id).note.approved);
}

#[test]
fn approving_sibling_drafts_retires_each_predecessor() {
    let mut n = Notes::open();
    let bea = Some(n.member("Bea"));
    let root = n.write(None, &note("conduct", "Rule", "v0"));
    assert_eq!(n.status(None, verbs::APPROVE, root), Status::Sealed);
    let sealed = n.view(None, root);
    let [same, first, second] = [(bea, "v0"), (bea, "v1"), (None, "v2")].map(|(who, text)| {
        let edit = n.edit(who, root, text);
        let after = n.view(None, edit.note);
        assert_eq!(after.text, text);
        if text != "v0" {
            assert_eq!(after.note.fork_of, Some(root));
            assert!(!after.note.approved);
        }
        assert_eq!(n.view(None, root), sealed);
        edit.note
    });
    assert_eq!(same, root);
    assert_ne!(first, second);
    for (old, next) in [(root, first), (first, second)] {
        assert_eq!(
            n.no(bea, verbs::ARCHIVE, &named(old)),
            words::APPROVAL_REQUIRED
        );
        assert_eq!(n.status(None, verbs::ARCHIVE, old), Status::Archived);
        assert_eq!(
            n.no(bea, verbs::RESTORE, &named(old)),
            words::APPROVAL_REQUIRED
        );
        if old == root {
            assert_eq!(n.status(None, verbs::RESTORE, old), Status::Sealed);
        }
        assert_eq!(n.status(None, verbs::APPROVE, next), Status::Sealed);
        let live = n.list(None, &ListArgs::default());
        assert_eq!(live.len(), if next == first { 2 } else { 1 });
        assert!(!live.iter().any(|row| row.note == old));
        assert!(
            live.iter()
                .filter(|row| row.approved)
                .map(|row| row.note)
                .eq([next])
        );
        assert_eq!(
            n.no(None, verbs::RESTORE, &named(old)),
            words::REFUSED_BY_RULE
        );
    }
    assert_eq!(n.listed(None), [second]);
}
