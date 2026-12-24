//! A recipe taken from its folder AT RUN TIME (Objective 58 row 3, Design's need (k) of 24 Dec).
//!
//! `train-decision` is packed into the build (`declaration.rs`). A recipe whose folder may leave
//! the tree is not: no source names a file of it, and the tree builds and tests where the folder
//! is absent or shown empty. [`files_of`] takes such a folder from the place it is given and hands
//! it back as `skills.save` takes a skill ([`Taken`]): the whole `SKILL.md`, and the files beside
//! it. The pack's folder and the recipe's name are arguments, so a fork's folder is read by the
//! same call under its own name.
//!
//! The pack opens no file itself: the disk is the Store's and the Secret's
//! (`tools/lint_boundaries.py`, rule c). Whoever calls hands in the read of a folder: a host its
//! own, a test one over a temporary folder. NOT YET: no verb saves from it, and no host hands the
//! read in. The recipe's name is taken as it is given, as one folder's name under `skills/`.

use crate::forms::skills::{FilePart, SKILL_FILE};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// What a read of a folder gives: every file under it, each by its path inside the folder (`/`
/// between its parts) with its bytes.
pub type Held = Vec<(String, Vec<u8>)>;

/// A recipe as `skills.save` takes one: the two fields are the fields of the same names of that
/// verb's arguments, and are handed on as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// The whole `SKILL.md`.
    pub file: String,
    /// The files beside it, each by its path inside the recipe's folder (`scripts/train.py`), in
    /// the byte order of the paths.
    pub files: Vec<FilePart>,
}

/// Why a recipe was not taken from its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// The folder is absent, or holds no file.
    NotThere { recipe: String, looked_at: PathBuf },
    /// The folder stands and is not read as a recipe: the read of it failed, or it holds no
    /// `SKILL.md` that is text.
    Unread {
        recipe: String,
        looked_at: PathBuf,
        why: String,
    },
    /// The name is not ONE folder's name under `skills/`: it is empty, or it holds a path
    /// separator (`/` or `\`) or a parent step (`..`). It is refused before any read.
    NotAFolderName { recipe: String, why: &'static str },
}

impl fmt::Display for NotTaken {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotTaken::NotThere { recipe, looked_at } => {
                let path = looked_at.display();
                write!(
                    to,
                    "the recipe {recipe} is not there: {path} is absent or empty"
                )
            }
            NotTaken::Unread {
                recipe,
                looked_at,
                why,
            } => {
                let path = looked_at.display();
                write!(to, "the recipe {recipe} was not read: {path}: {why}")
            }
            NotTaken::NotAFolderName { recipe, why } => {
                write!(
                    to,
                    "the recipe's name \"{recipe}\" is not a folder name: {why}"
                )
            }
        }
    }
}

impl std::error::Error for NotTaken {}

/// The recipe `recipe` of the pack whose folder is `pack_folder`, taken with `read` from
/// `<pack_folder>/skills/<recipe>`: its `SKILL.md` whole, and every other file by its path inside
/// that folder, in the byte order of the paths. A folder that is absent, or that holds no file, is
/// answered in plain words ([`NotTaken::NotThere`]); so is one with no `SKILL.md` that is text
/// ([`NotTaken::Unread`]).
pub fn files_of(
    read: impl Fn(&Path) -> io::Result<Held>,
    pack_folder: &Path,
    recipe: &str,
) -> Result<Taken, NotTaken> {
    let separator = ['/', '\\'];
    let why = if recipe.is_empty() {
        Some("it is empty")
    } else if recipe.split(separator).any(|step| step == "..") {
        Some("it holds a parent step (..)")
    } else if recipe.contains(separator) {
        Some("it holds a path separator (/ or \\)")
    } else {
        None
    };
    if let Some(why) = why {
        let recipe = recipe.to_string();
        return Err(NotTaken::NotAFolderName { recipe, why });
    }
    let looked_at = pack_folder.join("skills").join(recipe);
    let recipe = recipe.to_string();
    let held = match read(&looked_at) {
        Ok(held) => held,
        Err(absent) if absent.kind() == io::ErrorKind::NotFound => Held::new(),
        Err(why) => {
            let why = why.to_string();
            return Err(NotTaken::Unread {
                recipe,
                looked_at,
                why,
            });
        }
    };
    if held.is_empty() {
        return Err(NotTaken::NotThere { recipe, looked_at });
    }
    let is_text = |(path, _): &(String, Vec<u8>)| path == SKILL_FILE;
    let (texts, beside): (Held, Held) = held.into_iter().partition(is_text);
    let text = texts.into_iter().next().map(|(_, bytes)| bytes);
    let Some(Ok(file)) = text.map(String::from_utf8) else {
        let why = format!("it holds no {SKILL_FILE} that is UTF-8 text");
        return Err(NotTaken::Unread {
            recipe,
            looked_at,
            why,
        });
    };
    let part = |(path, bytes): (String, Vec<u8>)| FilePart { path, bytes };
    let mut files: Vec<FilePart> = beside.into_iter().map(part).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Taken { file, files })
}
