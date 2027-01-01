use super::laboratory::*;
use pack_notes::forms::*;
use pack_notes::note_lifecycle::*;
use pack_notes::{verbs, words};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Action {
    Edit,
    Approve,
    Archive,
    Restore,
}

#[derive(Default)]
struct Revision {
    text: u8,
    seal: Option<u8>,
    archived: bool,
}

proptest! {
    #[test]
    fn one_lineage_never_has_two_approved_texts(steps in prop::collection::vec((
        prop::sample::select(vec![Action::Edit, Action::Approve, Action::Archive, Action::Restore]),
        0usize..8, any::<u8>(), any::<bool>()
    ), 1..40)) {
        let mut revisions = vec![Revision::default()];
        let mut latest: Option<usize> = None;
        for (action, target, text, owner) in steps {
            let i = target % revisions.len();
            let note = &mut revisions[i];
            let sealed = note.seal.is_some();
            match action {
                Action::Edit if !note.archived => {
                    match edit_action(sealed, sealed) {
                        EditAction::InPlace => {
                            prop_assert!(!sealed);
                            note.text = text;
                        }
                        EditAction::ForkDraft => {
                            prop_assert!(sealed);
                            if text != note.text {
                                revisions.push(Revision { text, ..Revision::default() });
                            }
                        }
                        EditAction::RefuseSealed => prop_assert!(false, "a granted seal allows a draft"),
                    }
                }
                Action::Approve if owner && !note.archived => {
                    note.seal = Some(seal_once(note.seal, note.text));
                    if let Some(previous) = latest.replace(i).filter(|old| *old != i) {
                        revisions[previous].archived = true;
                    }
                }
                Action::Archive | Action::Restore if !sealed || latest == Some(i) => {
                    let permitted = archive_or_restore_allowed(sealed, owner);
                    prop_assert_eq!(permitted, !sealed || owner);
                    if permitted {
                        note.archived = matches!(action, Action::Archive);
                    }
                }
                _ => {}
            }
            for (j, revision) in revisions.iter().enumerate() {
                if let Some(original) = revision.seal {
                    prop_assert_eq!(original, revision.text);
                }
                let status = note_status(revision.archived, false, revision.seal.is_some());
                prop_assert_eq!(status == NoteStatus::Sealed, latest == Some(j) && !revision.archived);
            }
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
        let edit: Edited = n.call(
            bea,
            verbs::EDIT,
            &EditArgs {
                note: id,
                text: "v0".into(),
            },
        );
        assert_eq!(edit.note, id);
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
        let edit: Edited = n.call(
            who,
            verbs::EDIT,
            &EditArgs {
                note: root,
                text: text.into(),
            },
        );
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
