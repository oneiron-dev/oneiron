//! The rules of a forked text alone, over whatever a vault keeps: which words are in force, what a file that comes into
//! force owes a branch, and how long a staged change says what its accept does. No row is read here.

use super::*;
use core_pack_api::Version as Release;
use core_pack_api::shipped_texts;
use core_rows::memory::EntityId;
use proptest::prelude::*;

const PLAN: Name = Name::new("garden.text");
const PATH: &str = "plan.md";

fn op(n: u8) -> OpId {
    OpId::of(&[&[n]])
}

fn line(fork: Option<u8>) -> DocumentId {
    DocumentId {
        entity: EntityId(Id::of(OpId::PURPOSE, &[b"the text's entity"])),
        fork: fork.map(op),
    }
}

fn file(words: &str) -> FileDecl {
    FileDecl::of(PATH, words.as_bytes())
}

fn rests(on: &str) -> RestsOn {
    let mut decl = Declaration::new(Name::new("garden"), Release::new(1, 0, 0));
    decl.files = vec![file(on)];
    RestsOn {
        pin: decl.pin(),
        file: file(on),
        line: line(None),
        text: Version::of([op(0)]),
    }
}

/// The change to `new` staged beside the branch `target`, which rested on `over`.
fn staged(target: u8, over: &str, new: &str) -> Staged {
    Staged {
        target: line(Some(target)),
        over: file(over).hash,
        brings: rests(new),
        base: Version::of([op(0)]),
        at: DocumentCut {
            text: Version::of([op(1)]),
            layout: Some(Version::of([op(2)])),
        },
        staged_at: Moment(7),
        machine: Id::of(OpId::PURPOSE, &[b"machine"]),
        asked: false,
    }
}

/// A release's words, out of a few, so that two of them are often the same.
fn words_of_a_release() -> impl Strategy<Value = String> {
    "[abc]".prop_map(|name| format!("plan {name}"))
}

proptest! {
    /// A change is staged once for a branch and a file: it is owed while the branch rests on another file, and never
    /// again once it was staged, whatever was staged beside it, for another branch or of another file.
    #[test]
    fn a_change_is_owed_until_it_is_staged_and_only_for_its_own_branch_and_file(
        on in words_of_a_release(),
        new in words_of_a_release(),
        others in prop::collection::vec((0u8..3, words_of_a_release()), 0..6),
    ) {
        let target = line(Some(1));
        let mut kept = Vec::new();
        for (target, new) in &others {
            kept.push(staged(*target, &on, new));
        }
        let already = others.iter().any(|(of, brought)| *of == 1 && *brought == new);
        let owed = owes_update(target, &rests(&on), &kept, &file(&new));
        prop_assert_eq!(owed, on != new && !already);
        kept.push(staged(1, &on, &new));
        prop_assert!(!owes_update(target, &rests(&on), &kept, &file(&new)));
    }

    /// A staged change is the one to settle while its file is the one in force and its branch rests on the file it was
    /// made over: a later file, and an accept that moved the branch, each end it.
    #[test]
    fn a_staged_change_is_current_until_another_file_comes_or_its_branch_moves(
        over in words_of_a_release(),
        new in words_of_a_release(),
        rests_on in words_of_a_release(),
        in_force in words_of_a_release(),
    ) {
        let current = is_current(&staged(1, &over, &new), &rests(&rests_on), &file(&in_force));
        prop_assert_eq!(current, new == in_force && over == rests_on);
    }

    /// The branch's words win over every file, also where they are empty, and only where there is no branch does the
    /// file speak; with neither there is no text, which is not an empty one.
    #[test]
    fn a_branch_wins_over_the_file_and_only_absence_falls_through(
        shipped in prop::option::of("[ -~]{0,40}"),
        branch in prop::option::of("[ -~]{0,40}"),
    ) {
        let cut = DocumentCut { text: Version::of([op(1)]), layout: Some(Version::of([op(2)])) };
        let of_file = shipped.as_deref().map(|words| (line(None), words));
        let of_branch = branch.as_deref().map(|words| (line(Some(1)), &cut, words));
        let found = words_in_force(&PLAN, of_file, of_branch).expect("one text block resolves");
        prop_assert_eq!(found, branch.or(shipped));
    }

    /// A non-Owner bringing a declaration may only change an Owner-only text's bytes (and only when a fork is in
    /// force); dropping it, renaming its kind, or clearing `owner_only` is always refused.
    #[test]
    fn non_owner_bring_refuses_drop_kind_rename_or_cleared_owner_only(
        kept_owner_only in any::<bool>(),
        kept_words in words_of_a_release(),
        incoming in prop::option::of((any::<bool>(), any::<bool>(), words_of_a_release())),
    ) {
        let other_kind = Name::new("garden.other_text");
        let kept = ShippedFile {
            kind: PLAN,
            file: file(&kept_words),
            owner_only: kept_owner_only,
        };
        let brought: Vec<ShippedFile> = incoming
            .iter()
            .map(|(same_kind, owner_only, words)| ShippedFile {
                kind: if *same_kind { PLAN } else { other_kind.clone() },
                file: file(words),
                owner_only: *owner_only,
            })
            .collect();
        let got = judge_non_owner_bring(&kept, &brought);
        let expected = if !kept_owner_only {
            OwnerBring::Allowed
        } else {
            match &incoming {
                Some((true, true, words)) if words == &kept_words => OwnerBring::Allowed,
                Some((true, true, _)) => OwnerBring::NeedsActiveFork,
                _ => OwnerBring::Refused,
            }
        };
        prop_assert_eq!(got, expected);
    }
}

/// What the cells of a text's head say reads back as it was kept, and a cell that does not read refuses.
#[test]
fn what_a_vault_keeps_of_a_text_reads_back_from_its_cells() {
    let kept = [staged(1, "old", "new"), staged(2, "old", "new")];
    let mut cells: BTreeMap<String, CellValue> = BTreeMap::new();
    cells.insert(CELL_ACTIVE.into(), to_cell(&op(1)).expect("a cell"));
    for staged in &kept {
        cells.insert(staged.cell(), to_cell(staged).expect("a cell"));
    }
    let read = Kept::read(&cells).expect("the cells read");
    assert_eq!(read.active, Some(op(1)));
    assert_eq!(read.staged.len(), 2, "one cell for each branch and file");
    assert!(kept.iter().all(|staged| read.staged.contains(staged)));
    cells.insert(CELL_ACTIVE.into(), CellValue::Value("not a branch".into()));
    let refusal = Kept::read(&cells).expect_err("nobody guesses which branch is in force");
    assert_eq!(refusal.word, words::TEXT_UNREADABLE);
}

/// A file is a text a vault may fork where a definition of one text block names it, and the Owners' alone where any
/// says so.
#[test]
fn a_declared_text_is_the_stricter_of_what_its_definitions_say_of_it() {
    let mut decl = Declaration::new(Name::new("garden"), Release::new(1, 0, 0));
    decl.files = vec![
        file("words"),
        FileDecl::of("notes.md", b"no text of a vault's"),
    ];
    let (kind, definition) = shipped_texts(PLAN, &[PATH]);
    (decl.kinds, decl.definitions) = (vec![kind], vec![definition.clone()]);
    let open = ShippedFile {
        kind: PLAN,
        file: file("words"),
        owner_only: false,
    };
    assert_eq!(shipped_files(&decl), [open.clone()]);
    decl.definitions = vec![definition.for_owners(Name::new("garden.policy.plan"), PATH)];
    let kept = ShippedFile {
        owner_only: true,
        ..open
    };
    assert_eq!(shipped_files(&decl), [kept]);
    assert_eq!(shipped_file(&decl, "notes.md"), None);
}
