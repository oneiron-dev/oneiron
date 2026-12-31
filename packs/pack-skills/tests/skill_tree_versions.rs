//! A version's pinned files through the Gate: read back whole, and forked with a changed program
//! under a second name, whose earlier version is in use again once the fork is reverted.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_skills::forms::{
    CallArgs, FilePart, ForkArgs, GetArgs, Got, ListArgs, Moved, Resolved, SaveArgs, Saved,
    SkillSeen, SkillState, VersionArgs,
};
use pack_skills::{body, content_hash, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};

const ADD: &str = "return skillArgs.a + skillArgs.b;\n";
const SUM: &str = "return skillArgs.b + skillArgs.a;\n";
const CHANGED: &str = "return skillArgs.a - -skillArgs.b;\n";

fn place() -> Place {
    let world = Id::of(Purpose::new("pack_skills.tests"), &[b"pinned files"]);
    Place::whole_world(world)
}

fn callable(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Adds two numbers.\nversion: 1.0.0\nrole: callable\n\
         call:\n  reference: run.js\n  arguments: {{\"a\":\"number\",\"b\":\"number\"}}\n  \
         returns: \"number\"\n---\nCall it with a and b.\n"
    )
}

/// The files beside `SKILL.md` in the byte order of their paths, which is neither the order of a
/// dictionary nor the order of folders. One file is empty and one is no text.
fn tree(program: &str) -> Vec<FilePart> {
    let files: [(&str, &[u8]); 5] = [
        ("Zoo.txt", b"zebra"),
        ("lib-notes.txt", b""),
        ("lib/round.js", b"round"),
        ("run.js", program.as_bytes()),
        ("é.bin", &[0xff, 0, 0xfe]),
    ];
    let part = |(path, bytes): (&str, &[u8])| FilePart {
        path: path.into(),
        bytes: bytes.to_vec(),
    };
    files.map(part).to_vec()
}

fn save(v: &mut Vault, name: &str, program: &str) -> Saved {
    let args = SaveArgs {
        file: callable(name),
        files: tree(program).into_iter().rev().collect(),
        ..SaveArgs::default()
    };
    let saved: Saved = v.owner(verbs::SAVE, &args, place());
    assert_eq!(saved.state, SkillState::InUse);
    saved
}

fn fork(parent: Id, name: &str, file: Option<&str>, files: Option<Vec<FilePart>>) -> ForkArgs {
    ForkArgs {
        parent,
        name: name.into(),
        version: "2.0.0".into(),
        file: file.map(Into::into),
        files,
        also: None,
    }
}

/// The whole read of a version: its `SKILL.md` and its files make the hash it is pinned by.
fn whole(v: &mut Vault, skill: Id) -> (String, Vec<FilePart>, SkillSeen) {
    let got: Got = v.owner(verbs::GET, &GetArgs { skill, text: true }, place());
    let text = got.text.expect("a whole read gives SKILL.md");
    assert_eq!(content_hash(&text, &got.files), got.seen.hash);
    (text, got.files, got.seen)
}

fn standing(v: &mut Vault, name: &str, state: SkillState) -> Vec<Id> {
    let args = ListArgs {
        name: Some(name.into()),
        states: vec![state],
        count: None,
    };
    let seen: Vec<SkillSeen> = v.owner(verbs::LIST, &args, place());
    seen.iter().map(|version| version.skill).collect()
}

#[test]
fn skill_tree_versions() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let scout = v.let_in_agent("Scout", Some(place()));
    let parent = save(&mut v, "add", ADD);
    let second = save(&mut v, "sum", SUM);

    // An agent reads the pinned files, changes the program and forks under the second name.
    let args = GetArgs {
        skill: parent.skill,
        text: true,
    };
    let read: Got = v.done_by(Some(scout.key), verbs::GET, &args, place());
    assert_eq!(read.files, tree(ADD), "in path-byte order, not as saved");
    let mut files = read.files;
    files[3].bytes = CHANGED.into();
    files.reverse();
    let args = fork(parent.skill, "sum", None, Some(files));
    let answer = v.call_as(&scout.key, verbs::FORK, &args, place());
    v.done_or_confirmed(answer, &verbs::FORK);

    let candidates = standing(&mut v, "sum", SkillState::Candidate);
    let [forked] = candidates[..] else {
        panic!("the agent's fork is the one candidate: {candidates:?}")
    };
    let (text, files, seen) = whole(&mut v, forked);
    assert_eq!(files, tree(CHANGED), "the changed program in its place");
    assert!(text.contains("name: \"sum\"\n"), "{text}");
    assert!(text.ends_with("\n---\nCall it with a and b.\n"), "{text}");
    assert_eq!(seen.parent, Some(parent.skill));
    assert_eq!(seen.writer, Id::from(scout.person));
    assert_eq!(whole(&mut v, parent.skill).1, tree(ADD));

    // The fork comes into use with its own program; its revert brings the earlier version back.
    let moved = |state| Moved {
        skill: forked,
        state,
        other: Some(second.skill),
    };
    let version = VersionArgs {
        skill: forked,
        replaced_by: None,
    };
    assert_eq!(standing(&mut v, "sum", SkillState::InUse), [second.skill]);
    let admitted: Moved = v.owner(verbs::ADMIT, &version, place());
    assert_eq!(admitted, moved(SkillState::InUse));
    assert_eq!(standing(&mut v, "sum", SkillState::InUse), [forked]);
    let call = CallArgs {
        skill: forked,
        hash: seen.hash,
        arguments: "{\"a\":1,\"b\":2}".into(),
    };
    let resolved: Resolved = v.owner(verbs::CALL, &call, place());
    assert!(resolved.script.ends_with(CHANGED), "{}", resolved.script);
    let reverted: Moved = v.owner(verbs::REVERT, &version, place());
    assert_eq!(reverted, moved(SkillState::Candidate));
    assert_eq!(standing(&mut v, "sum", SkillState::InUse), [second.skill]);
    assert_eq!(whole(&mut v, second.skill).1, tree(SUM));

    // Files left out are the parent's, also by a caller whose form still ends at `file`.
    let earlier = (parent.skill, "copy", "2.0.0", None::<&str>);
    let copy: Saved = v.owner(verbs::FORK, &earlier, place());
    assert_eq!(whole(&mut v, copy.skill).1, tree(ADD));
    let by_hand = "---\nname: any\ndescription: Adds two numbers.\n---\nAdd them by hand.\n";
    let args = fork(parent.skill, "by-hand", Some(by_hand), None);
    let by_hand: Saved = v.owner(verbs::FORK, &args, place());
    assert_eq!(whole(&mut v, by_hand.skill).1, tree(ADD));

    // Files handed in replace the whole tree, an empty one too, and a cut one is no omission.
    let args = fork(by_hand.skill, "bare", None, Some(Vec::new()));
    let bare: Saved = v.owner(verbs::FORK, &args, place());
    assert!(whole(&mut v, bare.skill).1.is_empty());
    let args = fork(parent.skill, "no-program", None, Some(Vec::new()));
    let refusal = refused(v.owner_answer(verbs::FORK, &args, place()));
    assert_eq!(refusal.word, words::FILE_UNREADABLE);
    let args = fork(parent.skill, "cut", None, Some(tree(ADD)));
    let bytes = postcard::to_allocvec(&args).unwrap();
    assert_eq!(postcard::from_bytes(&bytes), Ok(args));
    assert!(postcard::from_bytes::<ForkArgs>(&bytes[..bytes.len() - 1]).is_err());

    // A read without the text gives no file; a tree that lost one is not given as the version.
    let args = |text| GetArgs {
        skill: copy.skill,
        text,
    };
    let rows = v.stored_rows();
    v.reopen();
    let of_copy = copy.skill.to_stored();
    let (lost, _) = rows
        .iter()
        .find(|(key, _)| key.table == kinds::FILE && key.key.starts_with(&of_copy))
        .expect("a row of each file");
    v.erase(lost, place());
    let line: Got = v.owner(verbs::GET, &args(false), place());
    assert_eq!((line.text, line.files.len()), (None, 0));
    let refusal = refused(v.owner_answer(verbs::GET, &args(true), place()));
    assert_eq!(refusal.word, words::HASH_MOVED);
}
