//! The recipe `train-language-model` taken from its folder at run time (Objective 58 row 3, need
//! (k)): this pack's tests are green where a box shows the folder empty, and one line says that the
//! recipe's own proofs did not run there. What comes back is what `skills.save` takes, and a fork's
//! folder is read under the fork's name (Design 12:50, (a) and (b)). The read handed to the pack is
//! this file's, over the disk; the temporary folders and the vault are `proofs-host`'s.

use crate::harness::home;
use pack_model_training::forms::skills::{FilePart, GetArgs, Got};
use pack_model_training::recipe_folder::{self, Held, NotTaken, Taken};
use pack_skills::forms::{SaveArgs, Saved};
use proofs_host::{Build, Machine, Vault};
use std::path::Path;

const RECIPE: &str = "train-language-model";

/// Every file under `folder`, each by its path inside it: the read a host hands the pack.
fn on_disk(folder: &Path) -> std::io::Result<Held> {
    let mut held = Held::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            let under = on_disk(&entry.path())?;
            let inside = |(path, bytes): (String, Vec<u8>)| (format!("{name}/{path}"), bytes);
            held.extend(under.into_iter().map(inside));
        } else {
            held.push((name, std::fs::read(entry.path())?));
        }
    }
    Ok(held)
}

#[test]
fn saving_the_recipe_where_its_folder_is_absent_says_it_is_not_there() {
    let machine = Machine::new();
    let looked_at = machine.folder().join("skills").join(RECIPE);
    let not_there = NotTaken::NotThere {
        recipe: RECIPE.into(),
        looked_at: looked_at.clone(),
    };
    let absent = recipe_folder::files_of(on_disk, machine.folder(), RECIPE);
    assert_eq!(absent, Err(not_there.clone()), "no folder of that name");
    std::fs::create_dir_all(&looked_at).expect("the empty folder");
    let empty = recipe_folder::files_of(on_disk, machine.folder(), RECIPE);
    assert_eq!(empty, Err(not_there.clone()), "a folder with no file in it");
    let words = not_there.to_string();
    let path = looked_at.display().to_string();
    assert!(words.contains(RECIPE), "{words}");
    assert!(words.contains(&path), "{words}");
    assert!(words.contains("is not there"), "{words}");
}

#[test]
fn a_recipe_name_with_a_path_separator_or_a_parent_step_is_refused_and_read_is_not_called() {
    let machine = Machine::new();
    let calls = std::cell::Cell::new(0);
    let read = |folder: &Path| {
        calls.set(calls.get() + 1);
        on_disk(folder)
    };
    let names = [
        ("a/b", "a path separator"),
        ("..", "a parent step"),
        ("../x", "a parent step"),
        ("a\\b", "a path separator"),
        ("", "is empty"),
    ];
    for (name, why) in names {
        let words = match recipe_folder::files_of(read, machine.folder(), name) {
            Err(refused @ NotTaken::NotAFolderName { .. }) => refused.to_string(),
            taken => panic!("the name {name:?} is not refused as a folder's name: {taken:?}"),
        };
        assert_eq!(calls.get(), 0, "read was called for the name {name:?}");
        assert!(words.contains(&format!("\"{name}\"")), "{words}");
        assert!(words.contains("is not a folder name"), "{words}");
        assert!(words.contains(why), "{words}");
    }
}

#[test]
fn a_plain_recipe_name_is_still_read() {
    let machine = Machine::new();
    let folder = machine.folder().join("skills").join(RECIPE);
    std::fs::create_dir_all(&folder).expect("the recipe's folder");
    std::fs::write(folder.join("SKILL.md"), b"# A recipe\n").expect("its text");
    let asked = std::cell::RefCell::new(Vec::new());
    let read = |at: &Path| {
        asked.borrow_mut().push(at.to_path_buf());
        on_disk(at)
    };
    let taken = recipe_folder::files_of(read, machine.folder(), RECIPE);
    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(
        asked.into_inner(),
        vec![folder],
        "one read, of the recipe's own folder"
    );
}

#[test]
fn the_recipe_is_handed_back_file_by_file_with_its_bytes_where_its_folder_stands() {
    const TEXT: &str = "# A recipe\n";
    const PROGRAM: &[u8] = b"print('a run')\n";
    let machine = Machine::new();
    let folder = machine.folder().join("skills").join(RECIPE);
    std::fs::create_dir_all(folder.join("scripts")).expect("the recipe's folders");
    std::fs::write(folder.join("scripts/train.py"), PROGRAM).expect("its program");
    std::fs::write(folder.join("SKILL.md"), TEXT).expect("its text");
    let files = recipe_folder::files_of(on_disk, machine.folder(), RECIPE);
    let program = FilePart {
        path: "scripts/train.py".into(),
        bytes: PROGRAM.to_vec(),
    };
    let whole = Taken {
        file: TEXT.into(),
        files: vec![program],
    };
    assert_eq!(files, Ok(whole));
}

/// The recipe at the pack's own place. Its proofs are its folder's (`tests/test_recipe.py`, run by
/// `python3`): where a box shows the folder empty they did not run, and the one line printed here
/// says so, so that a green run of this pack is not read there as a proof of the recipe. A folder
/// that stands without its `SKILL.md` is not taken, and fails here with the reader's words.
#[test]
fn the_recipe_at_the_packs_own_place_is_whole_or_is_said_to_be_absent() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    match recipe_folder::files_of(on_disk, pack, RECIPE) {
        Ok(taken) => {
            let held = |inside: &str| taken.files.iter().any(|file| file.path == inside);
            assert!(
                held("tests/test_recipe.py"),
                "the folder stands without its proofs"
            );
        }
        Err(NotTaken::NotThere { .. }) => {
            println!("{RECIPE}: the recipe's folder is absent here; its own proofs did not run");
        }
        Err(unread) => panic!("{unread}"),
    }
}

/// Design 12:50 (a). The recipe at the pack's own place goes to `skills.save` as it came back: its
/// two fields become the two fields of the verb's arguments, and the version the vault then holds
/// is that text with those files. Where a box shows the folder empty there is nothing to save, and
/// one line says so.
#[test]
fn the_recipe_is_handed_back_as_skills_save_takes_it_and_saved_with_no_reshaping() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    let Taken { file, files } = match recipe_folder::files_of(on_disk, pack, RECIPE) {
        Ok(taken) => taken,
        Err(NotTaken::NotThere { .. }) => {
            println!("{RECIPE}: the recipe's folder is absent here; it was not saved");
            return;
        }
        Err(unread) => panic!("{unread}"),
    };
    let (skills, body) = (pack_skills::declaration(), pack_skills::body());
    let mut vault = Vault::open(Build::default().with_pack(skills.clone(), body));
    vault.install(&skills);
    let args = SaveArgs {
        file,
        files,
        ..SaveArgs::default()
    };
    let saved: Saved = vault.owner(pack_skills::verbs::SAVE, &args, home());
    assert!(saved.wrote, "the recipe is new to this vault");
    assert_eq!(
        saved.hash,
        pack_skills::content_hash(&args.file, &args.files)
    );
    let whole = GetArgs {
        skill: saved.skill,
        text: true,
    };
    let got: Got = vault.owner(pack_skills::verbs::GET, &whole, home());
    assert_eq!(got.seen.name, RECIPE);
    assert_eq!((got.text, got.files), (Some(args.file), args.files));
}

/// Design 12:50 (b). The reader names no recipe: a fork that stands beside the recipe is read by
/// the same call under the fork's name, and what comes back is the fork's own.
#[test]
fn a_fork_of_the_recipe_is_read_by_the_same_function_under_its_own_name() {
    const FORK: &str = "my-language-model";
    const PROGRAM: &[u8] = b"print('a run')\n";
    const CHANGED: &[u8] = b"print('a run of the fork')\n";
    let machine = Machine::new();
    for (name, program) in [(RECIPE, PROGRAM), (FORK, CHANGED)] {
        let folder = machine.folder().join("skills").join(name);
        std::fs::create_dir_all(folder.join("scripts")).expect("the folders");
        std::fs::write(folder.join("scripts/train.py"), program).expect("a program");
        std::fs::write(folder.join("SKILL.md"), format!("# {name}\n")).expect("a text");
    }
    let fork = recipe_folder::files_of(on_disk, machine.folder(), FORK);
    let program = FilePart {
        path: "scripts/train.py".into(),
        bytes: CHANGED.to_vec(),
    };
    let whole = Taken {
        file: format!("# {FORK}\n"),
        files: vec![program],
    };
    assert_eq!(fork, Ok(whole));
}

/// A folder that holds files and no `SKILL.md` is no skill to save: it is not taken, and the
/// words name the recipe, the folder and the file that is missing.
#[test]
fn a_folder_that_stands_without_its_skill_md_is_not_taken_as_a_recipe() {
    let machine = Machine::new();
    let folder = machine.folder().join("skills").join(RECIPE);
    std::fs::create_dir_all(folder.join("scripts")).expect("the recipe's folders");
    std::fs::write(folder.join("scripts/train.py"), b"print('a run')\n").expect("its program");
    let unread = NotTaken::Unread {
        recipe: RECIPE.into(),
        looked_at: folder,
        why: "it holds no SKILL.md that is UTF-8 text".into(),
    };
    let taken = recipe_folder::files_of(on_disk, machine.folder(), RECIPE);
    assert_eq!(taken, Err(unread));
}

/// Objective 58 row 6. The recipe that trains by a Rust step on a card stands beside row 3's and
/// may leave the tree as row 3's may (its need (k)): absent or empty it is answered as not there,
/// and the pack builds without it, because nothing the pack is built from names it. Its program is
/// a crate of its own inside its folder, with its own `[workspace]`, that the tree's build never
/// builds; its proofs are that crate's tests and its `proof/` scripts, and where a box shows the
/// folder empty one line says that they did not run.
#[test]
fn the_rust_step_recipe_absent_or_empty_is_not_there_and_the_pack_builds_without_it() {
    const RUST_STEP: &str = "train-language-model-by-a-rust-step";
    let machine = Machine::new();
    let looked_at = machine.folder().join("skills").join(RUST_STEP);
    let not_there = NotTaken::NotThere {
        recipe: RUST_STEP.into(),
        looked_at: looked_at.clone(),
    };
    let absent = recipe_folder::files_of(on_disk, machine.folder(), RUST_STEP);
    assert_eq!(absent, Err(not_there.clone()), "no folder of that name");
    std::fs::create_dir_all(&looked_at).expect("the empty folder");
    let empty = recipe_folder::files_of(on_disk, machine.folder(), RUST_STEP);
    assert_eq!(empty, Err(not_there), "a folder with no file in it");

    // The pack builds without the folder: this test is the pack, built, and what it was built
    // from names neither the recipe nor a crate of a card. Its manifest names no such crate and
    // has no build program; no source of it holds the recipe's name.
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(pack.join("Cargo.toml")).expect("the pack's manifest");
    for name in [RUST_STEP, "rust-step", "leaf-cuda", "cuda-kernels"] {
        assert!(!manifest.contains(name), "the pack's manifest names {name}");
    }
    assert!(
        !pack.join("build.rs").exists(),
        "the pack has a build program"
    );
    let sources = on_disk(&pack.join("src")).expect("the pack's sources");
    assert!(!sources.is_empty());
    for (path, bytes) in sources {
        let names_it = String::from_utf8_lossy(&bytes).contains(RUST_STEP);
        assert!(!names_it, "src/{path} names the recipe {RUST_STEP}");
    }

    // At the pack's own place the folder is whole or is said to be absent. It is looked at file
    // by file, not read whole: a build of the recipe's program may have left its output in it.
    let folder = pack.join("skills").join(RUST_STEP);
    let stands = std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some());
    if !stands {
        println!("{RUST_STEP}: the recipe's folder is absent here; its own proofs did not run");
        return;
    }
    let whole = [
        "SKILL.md",
        "rust/Cargo.toml",
        "rust/Cargo.lock",
        "rust/tests/step_on_the_cpu.rs",
        "proof/on_a_card.sh",
        "proof/reference_run.sh",
    ];
    for inside in whole {
        assert!(
            folder.join(inside).is_file(),
            "the folder stands without its {inside}"
        );
    }
    let own =
        std::fs::read_to_string(folder.join("rust/Cargo.toml")).expect("the program's manifest");
    assert!(
        own.lines().any(|line| line.trim() == "[workspace]"),
        "the recipe's program is not a workspace of its own"
    );
}
