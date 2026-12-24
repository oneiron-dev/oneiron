//! The recipe `train-language-model` taken from its folder at run time (Objective 58 row 3, need
//! (k)): this pack's tests are green where a box shows the folder empty, and one line says that the
//! recipe's own proofs did not run there. The read handed to the pack is this file's, over the
//! disk; the temporary folders are `proofs-host`'s.

use core_pack_api::FileDecl;
use pack_model_training::recipe_folder::{self, Held, NotTaken, RecipeFile};
use proofs_host::Machine;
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
    const TEXT: &[u8] = b"# A recipe\n";
    const PROGRAM: &[u8] = b"print('a run')\n";
    let machine = Machine::new();
    let folder = machine.folder().join("skills").join(RECIPE);
    std::fs::create_dir_all(folder.join("scripts")).expect("the recipe's folders");
    std::fs::write(folder.join("scripts/train.py"), PROGRAM).expect("its program");
    std::fs::write(folder.join("SKILL.md"), TEXT).expect("its text");
    let files = recipe_folder::files_of(on_disk, machine.folder(), RECIPE);
    let whole = |path: &str, bytes: &[u8]| RecipeFile {
        record: FileDecl::of(path, bytes),
        bytes: bytes.to_vec(),
    };
    let text = whole("skills/train-language-model/SKILL.md", TEXT);
    let program = whole("skills/train-language-model/scripts/train.py", PROGRAM);
    assert_eq!(files, Ok(vec![text, program]));
}

/// The recipe at the pack's own place. Its proofs are its folder's (`tests/test_recipe.py`, run by
/// `python3`): where a box shows the folder empty they did not run, and the one line printed here
/// says so, so that a green run of this pack is not read there as a proof of the recipe.
#[test]
fn the_recipe_at_the_packs_own_place_is_whole_or_is_said_to_be_absent() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    match recipe_folder::files_of(on_disk, pack, RECIPE) {
        Ok(files) => {
            let held = |inside: &str| {
                let path = format!("skills/{RECIPE}/{inside}");
                files.iter().any(|file| file.record.path == path)
            };
            assert!(held("SKILL.md"), "the folder stands without its SKILL.md");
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
