//! A FOLDER IS A ROW (M3 piece 1): the filler of plain files (`files`, this pack's own) lays a folder's files into ONE
//! row of the table `workspace.folder`, and the holder's save writes the files that changed back into that row. A
//! seat reads a folder on its own disk and hands its files in (`workspace.folder.fill`); it changes a file there and
//! hands the folder in again (`workspace.folder.save`): the row takes the changed paths and names them. Whoever holds
//! the power `workspace.folder.read` reads one file of the row (`workspace.folder.read`). The row is read only through
//! the pack's verbs (its kind declares no reader rule: no read of another pack is given it), so the Grant of the caller
//! is what lets a read through, and no pack's Grant skips the holders term of a held row. The commit and the task's
//! try of `workspace.open` are not on this path: a folder area has its filler as its holder.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;

use crate::blueprint_values::RepoRelativePath;
use crate::forms::{ChangedPath, ChangedSince, FolderFile, Laid, PathChange};
use crate::words;

/// The filler's `lay` for plain files: each path inside the folder (the one containment grammar of a path inside a
/// repository), each once; the files in the order of their paths, and what was laid counted.
pub fn lay(files: Vec<FolderFile>) -> Result<(Vec<FolderFile>, Laid), Refusal> {
    let mut files = files;
    for file in &files {
        let path = RepoRelativePath::parse(file.path.clone()).map_err(|_| Refusal::new(words::INVALID, "a file's path is not a plain path inside the folder"))?;
        if path == RepoRelativePath::root() {
            return Err(Refusal::new(words::INVALID, "the folder itself is not a file of it"));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.windows(2).any(|pair| pair[0].path == pair[1].path) {
        return Err(Refusal::new(words::INVALID, "a folder names one path once"));
    }
    let laid = Laid { files: files.len() as u64, bytes: files.iter().map(|file| file.text.len() as u64).sum() };
    Ok((files, laid))
}

/// The filler's `changed` for plain files: which paths of `now` differ from `base` (both laid: sorted, each path
/// once). A row's files are known whole, so the answer is certain.
pub fn changed(base: &[FolderFile], now: &[FolderFile]) -> ChangedSince {
    let mut paths = Vec::new();
    for file in now {
        match base.iter().find(|old| old.path == file.path) {
            None => paths.push(ChangedPath { path: file.path.clone(), change: PathChange::Added }),
            Some(old) if old.text != file.text => paths.push(ChangedPath { path: file.path.clone(), change: PathChange::Changed }),
            Some(_) => {}
        }
    }
    for old in base {
        if !now.iter().any(|file| file.path == old.path) {
            paths.push(ChangedPath { path: old.path.clone(), change: PathChange::Removed });
        }
    }
    paths.sort();
    ChangedSince { paths, certain: true }
}

/// The filler's `read_back` for plain files: the file at `path` as the row holds it.
pub fn read_back<'a>(files: &'a [FolderFile], path: &str) -> Option<&'a FolderFile> {
    files.iter().find(|file| file.path == path)
}

/// Only the seat that filled a folder area saves it.
pub fn holder_saves(holder: Id, caller: Id) -> Result<(), Refusal> {
    if holder == caller {
        Ok(())
    } else {
        Err(Refusal::new(words::HELD_BY_ANOTHER, "a folder area is saved only by the seat that filled it"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str) -> FolderFile {
        FolderFile { path: path.into(), text: text.into() }
    }

    #[test]
    fn a_laid_folder_is_sorted_counted_and_a_changed_file_is_named_once() {
        let (base, laid) = lay(vec![file("src/b.rs", "b"), file("a.txt", "aa")]).expect("a folder of two files");
        assert_eq!(laid, Laid { files: 2, bytes: 3 });
        assert_eq!(base[0].path, "a.txt");
        let (now, _) = lay(vec![file("a.txt", "changed"), file("src/b.rs", "b"), file("c.md", "new")]).expect("the folder again");
        let seen = changed(&base, &now);
        assert!(seen.certain);
        assert_eq!(seen.paths, vec![ChangedPath { path: "a.txt".into(), change: PathChange::Changed }, ChangedPath { path: "c.md".into(), change: PathChange::Added }]);
        let (fewer, _) = lay(vec![file("a.txt", "aa")]).expect("one file");
        assert_eq!(changed(&base, &fewer).paths, vec![ChangedPath { path: "src/b.rs".into(), change: PathChange::Removed }]);
        assert_eq!(read_back(&now, "a.txt").map(|f| f.text.as_str()), Some("changed"));
    }

    #[test]
    fn a_path_outside_the_folder_or_named_twice_is_refused() {
        assert!(lay(vec![file("../x", "x")]).is_err());
        assert!(lay(vec![file("/etc/x", "x")]).is_err());
        assert!(lay(vec![file("a", "1"), file("a", "2")]).is_err());
    }
}
