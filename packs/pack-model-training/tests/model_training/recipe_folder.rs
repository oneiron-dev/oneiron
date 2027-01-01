use crate::harness::home;
use pack_model_training::forms::skills::{FilePart, GetArgs, Got};
use pack_model_training::recipe_folder::{Held, NotTaken, Taken, files_of};
use pack_skills::{
    forms::{SaveArgs, Saved},
    verbs,
};
use proofs_host::{Build, Machine, Vault};
use std::{cell::Cell, fs, io, path::Path};

const LANGUAGE: &str = "train-language-model";
const RUST: &str = "train-language-model-by-a-rust-step";

fn on_disk(folder: &Path) -> io::Result<Held> {
    let mut files = Held::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            for (path, bytes) in on_disk(&entry.path())? {
                files.push((format!("{name}/{path}"), bytes));
            }
        } else {
            files.push((name, fs::read(entry.path())?));
        }
    }
    Ok(files)
}

#[test]
fn invalid_names_are_refused_before_disk_access() {
    let never = |_: &Path| panic!("unexpected disk read");
    for (name, why) in [
        ("a/b", "it holds a path separator (/ or \\)"),
        ("a\\b", "it holds a path separator (/ or \\)"),
        ("..", "it holds a parent step (..)"),
        ("../x", "it holds a parent step (..)"),
        ("", "it is empty"),
    ] {
        let err = files_of(never, Path::new("."), name).unwrap_err();
        assert_eq!(err, NotTaken::NotAFolderName { recipe: name.into(), why });
        assert_eq!(err.to_string(), format!("the recipe's name \"{name}\" is not a folder name: {why}"));
    }
}

#[test]
fn a_fork_reads_only_its_own_folder_and_needs_utf8_skill_text() {
    let machine = Machine::new();
    let root = machine.folder();
    for name in [LANGUAGE, RUST, "my-language-model"] {
        let folder = root.join("skills").join(name);
        let missing = NotTaken::NotThere { recipe: name.into(), looked_at: folder.clone() };
        let load = || files_of(on_disk, root, name);
        assert_eq!(load(), Err(missing.clone()));
        fs::create_dir_all(folder.join("scripts")).unwrap();
        assert_eq!(load(), Err(missing.clone()));
        assert_eq!(
            missing.to_string(),
            format!("the recipe {name} is not there: {} is absent or empty", folder.display())
        );

        let path = "scripts/train.py";
        let bytes = format!("print({name:?})").into_bytes();
        fs::write(folder.join(path), &bytes).unwrap();
        let text = folder.join("SKILL.md");
        for invalid in [None, Some([0xff])] {
            if let Some(bytes) = invalid {
                fs::write(&text, bytes).unwrap()
            }
            assert_eq!(
                load().unwrap_err(),
                NotTaken::Unread {
                    recipe: name.into(),
                    looked_at: folder.clone(),
                    why: "it holds no SKILL.md that is UTF-8 text".into()
                }
            );
        }
        let file = format!("# {name}\n");
        fs::write(text, &file).unwrap();
        fs::remove_file(folder.join(path)).unwrap();
        assert_eq!(load(), Ok(Taken { file: file.clone(), files: vec![] }));
        fs::write(folder.join(path), &bytes).unwrap();
        let called = Cell::new(false);
        let read = |at: &Path| {
            assert!(!called.replace(true));
            assert_eq!(at, folder);
            on_disk(at)
        };
        let files = vec![FilePart { path: path.into(), bytes }];
        assert_eq!(files_of(read, root, name), Ok(Taken { file, files }));
        assert!(called.get());
    }
}

#[test]
fn shipped_recipes_round_trip_through_skills() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    let skills = pack_skills::declaration();
    let mut vault = Vault::open(Build::default().with_pack(skills.clone(), pack_skills::body()));
    vault.install(&skills);
    for name in [LANGUAGE, "train-drafter"] {
        let Taken { file, files } = match files_of(on_disk, pack, name) {
            Ok(taken) => taken,
            Err(NotTaken::NotThere { .. }) if name == LANGUAGE => {
                println!("{name}: absent here, its own proofs did not run");
                continue;
            }
            Err(error) => panic!("{error}"),
        };
        assert!(!file.is_empty());
        let has = |path| files.iter().any(|f| f.path == path);
        assert!(has("tests/test_recipe.py"));
        if name == "train-drafter" {
            assert!(has("scripts/train.py") && has("scripts/evaluate.py"));
        }
        let hash = pack_skills::content_hash(&file, &files);
        let save = SaveArgs { file, files, ..Default::default() };
        let saved: Saved = vault.owner(verbs::SAVE, &save, home());
        assert!(saved.wrote);
        assert_eq!(saved.hash, hash);
        let get = GetArgs { skill: saved.skill, text: true };
        let got: Got = vault.owner(verbs::GET, &get, home());
        assert_eq!(got.seen.name, name);
        assert_eq!(got.seen.hash, hash);
        assert_eq!((got.text, got.files), (Some(save.file), save.files));
    }
}

#[test]
fn the_rust_recipe_is_an_optional_standalone_workspace() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(pack.join("Cargo.toml")).unwrap();
    for name in [RUST, "rust-step", "leaf-cuda", "cuda-kernels"] {
        assert!(!manifest.contains(name), "{name}");
    }
    assert!(!pack.join("build.rs").exists());
    let folder = pack.join("skills").join(RUST);
    if !fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
        println!("{RUST}: absent here, its own proofs did not run");
        return;
    }
    for file in [
        "SKILL.md",
        "rust/Cargo.lock",
        "rust/tests/step_on_the_cpu.rs",
        "proof/on_a_card.sh",
        "proof/reference_run.sh",
    ] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    let manifest = fs::read_to_string(folder.join("rust/Cargo.toml")).unwrap();
    assert!(manifest.lines().any(|line| line.trim() == "[workspace]"));
}
