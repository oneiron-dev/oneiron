use super::*;
use crate::code_weave::git_object::{MODE_EXEC, MODE_FILE, MODE_LINK};
use crate::code_weave::weave::*;
use proptest::prelude::*;

const ONE: &str = "fn one() {\n    1\n}\n\nfn two() {\n    2\n}\n";

fn text(weave: &CodeWeave, path: &str) -> String {
    weave
        .read(weave.file_at(path).expect("a document"), None)
        .unwrap()
        .text
}

#[test]
fn code_weave_a_rename_keeps_the_document_its_operations_and_a_cursor_on_it() {
    let mut weave = vault();
    weave
        .write_file(
            "src/old.rs",
            MODE_FILE,
            ONE.as_bytes(),
            &agent("ada", "start", 1),
        )
        .unwrap();
    let file = weave.file_at("src/old.rs").unwrap();
    let read = weave.read(file, None).unwrap();
    let at_two = read.cursor(ONE.find("fn two").unwrap());
    let ops = weave.provenance(file).unwrap();

    weave
        .rename("src/old.rs", "src/new.rs", &agent("bo", "a better name", 2))
        .unwrap();
    assert_eq!(weave.file_at("src/new.rs"), Some(file), "the same document");
    assert_eq!(weave.file_at("src/old.rs"), None);
    assert_eq!(
        weave.meta(file).unwrap().unwrap().path,
        "src/new.rs",
        "meta[\"path\"] moved"
    );
    assert_eq!(
        weave.provenance(file).unwrap(),
        ops,
        "a rename writes no text operation"
    );
    let renamed = weave.meta_ops(file).unwrap().pop().unwrap();
    assert_eq!(
        renamed.change,
        MetaChange::Renamed(RenameOp {
            from: "src/old.rs".into(),
            to: "src/new.rs".into()
        })
    );
    assert_eq!(
        (renamed.by.actor.as_str(), renamed.cause.len()),
        ("bo", 1),
        "attributed, and made on the opening"
    );

    let edited = format!("// a head\n{ONE}");
    weave
        .write_file(
            "src/new.rs",
            MODE_FILE,
            edited.as_bytes(),
            &agent("ada", "a head", 3),
        )
        .unwrap();
    assert_eq!(
        weave.cursor_offset(file, None, &at_two),
        edited.find("fn two")
    );
}

#[test]
fn code_weave_every_operation_says_who_with_what_why_in_which_session_and_on_what() {
    let mut weave = vault();
    weave
        .write_file(
            "a.rs",
            MODE_FILE,
            ONE.as_bytes(),
            &person("olga", "first text", 1),
        )
        .unwrap();
    let file = weave.file_at("a.rs").unwrap();
    let before = weave.read(file, None).unwrap().version;
    let edited = ONE.replace("    2\n", "    22\n");
    weave
        .write_file(
            "a.rs",
            MODE_FILE,
            edited.as_bytes(),
            &agent("ada", "two is twenty-two", 2),
        )
        .unwrap();
    let blame = weave.blame(file, None).unwrap();
    let by_ada: Vec<&BlameRun> = blame
        .iter()
        .filter(|run| run.op.by.actor == "ada")
        .collect();
    assert_eq!(by_ada.len(), 1);
    let (run, op) = (by_ada[0], &by_ada[0].op);
    assert!(
        run.to - run.from <= 2,
        "the edit alone is hers, not the line's neighbours: {run:?}"
    );
    assert_eq!(
        (op.by.model.as_deref(), op.by.effort.as_deref()),
        (Some("opus-5.6"), Some("high"))
    );
    assert_eq!(
        (op.by.intent.as_str(), op.by.session_id.as_str()),
        ("two is twenty-two", "session-of-ada")
    );
    assert_eq!(op.cause, before, "the frontier she read");

    let mut nameless = agent("ada", "no model", 3);
    nameless.by.model = None;
    assert!(matches!(
        weave.write_file("a.rs", MODE_FILE, b"x", &nameless),
        Err(WeaveError::Provenance(_))
    ));
    assert_eq!(text(&weave, "a.rs"), edited, "a refused act wrote nothing");
}

#[test]
fn code_weave_two_writers_on_one_version_both_keep_their_words() {
    let mut weave = vault();
    weave
        .write_file("a.rs", MODE_FILE, ONE.as_bytes(), &agent("ada", "start", 1))
        .unwrap();
    let file = weave.file_at("a.rs").unwrap();
    let seen = weave.read(file, None).unwrap().version;
    let mine = weave
        .edit_seen(
            "a.rs",
            &seen,
            &ONE.replace("    1\n", "    11\n"),
            &agent("ada", "one", 2),
        )
        .unwrap();
    weave
        .edit_seen(
            "a.rs",
            &seen,
            &ONE.replace("    2\n", "    22\n"),
            &agent("bo", "two", 2),
        )
        .unwrap();
    assert_eq!(
        text(&weave, "a.rs"),
        ONE.replace("    1\n", "    11\n")
            .replace("    2\n", "    22\n")
    );
    assert_eq!(
        weave.read(file, Some(&mine)).unwrap().text,
        ONE.replace("    1\n", "    11\n"),
        "a pin never takes in a concurrent edit"
    );
}

#[test]
fn code_weave_only_edited_text_opens_a_document_and_everything_else_is_exact_bytes() {
    let mut weave = vault();
    let odd: [(&str, u32, &[u8]); 5] = [
        ("bin", MODE_FILE, b"\x00\xff\x01"),
        ("bom.txt", MODE_FILE, b"\xef\xbb\xbfhello\n"),
        ("latin.txt", MODE_FILE, b"caf\xe9\n"),
        ("link", MODE_LINK, b"bin"),
        ("plain.txt", MODE_EXEC, b"nobody edits me\r\n"),
    ];
    weave
        .bring_in(odd.iter().copied(), &person("olga", "import", 1))
        .unwrap();
    for (path, mode, bytes) in &odd {
        let Some(Live::Bytes {
            hash, mode: kept, ..
        }) = weave.live().get(*path)
        else {
            panic!("{path} is bytes")
        };
        assert_eq!(
            (weave.blob(hash).unwrap().as_slice(), kept),
            (*bytes, mode),
            "{path}"
        );
    }
    // A writer's edit opens the document, with the text it had under whoever brought it in.
    weave
        .write_file(
            "plain.txt",
            MODE_EXEC,
            b"nobody edited me\r\n",
            &agent("ada", "tense", 2),
        )
        .unwrap();
    let file = weave.file_at("plain.txt").unwrap();
    let who: std::collections::BTreeSet<String> = weave
        .blame(file, None)
        .unwrap()
        .into_iter()
        .map(|run| run.op.by.actor)
        .collect();
    assert_eq!(who, ["ada".to_owned(), "olga".to_owned()].into());
    assert_eq!(text(&weave, "plain.txt"), "nobody edited me\r\n");
    // Written with a byte order mark, the file is bytes again; the document and its history stay.
    weave
        .write_file(
            "plain.txt",
            MODE_FILE,
            b"\xef\xbb\xbfx",
            &agent("ada", "a mark", 3),
        )
        .unwrap();
    assert!(matches!(weave.live()["plain.txt"], Live::Bytes { .. }));
    assert!(weave.read(file, None).is_some());
}

#[test]
fn code_weave_a_revert_adds_operations_and_forks_and_takes_nothing_out() {
    let mut weave = vault();
    let act = |at| agent("ada", "work", at);
    weave
        .write_file("src/a.rs", MODE_FILE, ONE.as_bytes(), &act(1))
        .unwrap();
    weave
        .write_file("src/gone.rs", MODE_FILE, b"mod gone;\n", &act(1))
        .unwrap();
    weave
        .bring_in([("bin", MODE_FILE, &b"\x00\x01"[..])], &act(1))
        .unwrap();
    let good = weave
        .commit("good", Some(id("green run")), &act(2))
        .unwrap();
    let (a, gone) = (
        weave.file_at("src/a.rs").unwrap(),
        weave.file_at("src/gone.rs").unwrap(),
    );

    weave
        .write_file(
            "src/a.rs",
            MODE_FILE,
            ONE.replace("one", "uno").as_bytes(),
            &act(3),
        )
        .unwrap();
    weave.rename("src/a.rs", "src/b.rs", &act(3)).unwrap();
    weave.set_mode("src/b.rs", MODE_EXEC, &act(3)).unwrap();
    weave.delete("src/gone.rs", &act(3)).unwrap();
    weave
        .write_file("bin", MODE_FILE, b"\x00\x02", &act(3))
        .unwrap();
    weave
        .write_file("src/new.rs", MODE_FILE, b"mod new;\n", &act(3))
        .unwrap();
    let bad = weave.commit("bad", None, &act(4)).unwrap();
    assert!(
        matches!(weave.revert(bad, &act(5)), Err(WeaveError::NotTested(_))),
        "only a tested frontier is gone back to"
    );

    let ops = weave.provenance(a).unwrap();
    let back = weave
        .revert(good, &agent("bo", "the release broke", 5))
        .unwrap();
    let manifest = |weave: &CodeWeave, at| {
        let entries = weave.frontier(at).unwrap().entries;
        entries
            .iter()
            .map(|(path, entry)| (path.clone(), entry.mode(), weave.bytes_of(entry).unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        manifest(&weave, back),
        manifest(&weave, good),
        "byte for byte"
    );
    assert_eq!(
        (weave.file_at("src/a.rs"), weave.file_at("src/gone.rs")),
        (Some(a), Some(gone)),
        "the same documents"
    );
    assert_eq!(
        text(&weave, "src/a.rs"),
        ONE,
        "the live head reads as the older version"
    );

    let now = weave.provenance(a).unwrap();
    assert!(
        now.len() > ops.len() && ops.iter().all(|op| now.contains(op)),
        "operations were added and none went"
    );
    assert!(
        manifest(&weave, bad)
            .iter()
            .any(|(path, _, bytes)| path == "src/b.rs" && bytes.starts_with(b"fn uno")),
        "what gave way still reads"
    );
    let moved = weave.head_moves().unwrap().pop().unwrap();
    assert_eq!(
        (
            moved.from,
            moved.to,
            moved.reverted_to,
            moved.by.actor.as_str()
        ),
        (Some(bad), back, Some(good), "bo")
    );
    assert_eq!(moved.forks.len(), 1, "one document read otherwise");
    assert_eq!(
        weave.read_line(moved.forks[0], None).unwrap().text,
        ONE,
        "its fork stands at the tested version"
    );
    assert!(
        weave
            .read(
                weave.frontier(bad).unwrap().entries["src/new.rs"]
                    .file()
                    .unwrap(),
                None
            )
            .is_some(),
        "a file the older tree lacks keeps its document"
    );
}

#[test]
fn code_weave_a_reopened_vault_reads_the_same_tree() {
    let mut weave = vault();
    let act = agent("ada", "work", 1);
    weave.write_file("a", MODE_FILE, b"text\n", &act).unwrap();
    weave.write_file("empty", MODE_FILE, b"", &act).unwrap();
    weave.write_file("b", MODE_FILE, b"\0", &act).unwrap();
    weave.rename("a", "c/d", &act).unwrap();
    weave.commit("x", None, &act).unwrap();
    let (live, head) = (weave.live().clone(), weave.head());
    let (store, write) = weave.close();
    let write = write.unwrap();
    let weave = CodeWeave::open(
        store,
        write,
        Place::whole_world(id("world")),
        id("machine"),
        id("repository"),
    )
    .unwrap();
    assert_eq!((weave.live(), weave.head()), (&live, head));
    assert_eq!(text(&weave, "empty"), "");
}

#[test]
fn code_weave_a_path_git_would_misread_is_refused() {
    let mut weave = vault();
    let act = agent("ada", "work", 1);
    for path in [
        "",
        "/a",
        "a//b",
        "../a",
        "a/./b",
        ".git/config",
        "a/.GIT/x",
        "a\0b",
    ] {
        assert!(
            matches!(
                weave.write_file(path, MODE_FILE, b"", &act),
                Err(WeaveError::BadPath(_))
            ),
            "{path:?}"
        );
    }
    weave.write_file("a", MODE_FILE, b"", &act).unwrap();
    weave.write_file("a/b", MODE_FILE, b"", &act).unwrap();
    assert!(
        matches!(
            weave.commit("both", None, &act),
            Err(WeaveError::PathTaken(_))
        ),
        "a file is no folder"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    /// Whatever text follows whatever text, the head reads exactly the last and each pin exactly its own.
    #[test]
    fn code_weave_every_version_reads_back_exactly(texts in prop::collection::vec("([a-c é\u{1F980}]{0,4}\r?\n?){0,8}", 1..5)) {
        let mut weave = vault();
        let mut pins = Vec::new();
        for (at, one) in texts.iter().enumerate() {
            let act = agent("ada", "next", at as u64);
            weave.write_file("f", MODE_FILE, one.as_bytes(), &act).unwrap();
            let file = weave.file_at("f").unwrap();
            pins.push((weave.read(file, None).unwrap().version, one));
        }
        let file = weave.file_at("f").unwrap();
        for (pin, one) in pins {
            prop_assert_eq!(&weave.read(file, Some(&pin)).unwrap().text, one);
        }
    }
}
