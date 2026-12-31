//! Member trees shipped as declared files. The caller decides what a folder means.

use crate::{ContentHash, Declaration, FileDecl, words};
use core_base::register::Refusal;
use core_rows::form;
use std::collections::BTreeMap;

/// A file's path within its member, alongside its original declaration in the pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedMemberFile {
    pub rel_path: String,
    pub file: FileDecl,
}

/// The files under one `<folder>/<name>/` prefix, ordered by relative path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedMember {
    pub folder: String,
    pub name: String,
    pub files: Vec<ShippedMemberFile>,
}

fn valid_segment(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
        && !part.contains(['/', '\\', '\0'])
        && !matches!(part.as_bytes(), [drive, b':'] if drive.is_ascii_alphabetic())
}

/// Check even files outside member trees. Splitting on `/` preserves empty segments.
pub fn validate_member_paths(decl: &Declaration) -> Result<(), Refusal> {
    for file in &decl.files {
        if !file.path.split('/').all(valid_segment) {
            return Err(Refusal::new(
                words::FILE_PATH,
                format!(
                    "the pack {} declares a file at {:?}, which is not a plain relative path",
                    decl.name, file.path
                ),
            ));
        }
    }
    Ok(())
}

/// Group files with at least three path segments, in folder and member name order.
pub fn shipped_members(decl: &Declaration) -> Result<Vec<ShippedMember>, Refusal> {
    validate_member_paths(decl)?;
    let mut groups = BTreeMap::<(&str, &str), Vec<ShippedMemberFile>>::new();
    for file in &decl.files {
        let Some((folder, rest)) = file.path.split_once('/') else {
            continue;
        };
        let Some((name, rel_path)) = rest.split_once('/') else {
            continue;
        };
        groups
            .entry((folder, name))
            .or_default()
            .push(ShippedMemberFile {
                rel_path: rel_path.to_owned(),
                file: file.clone(),
            });
    }
    Ok(groups
        .into_iter()
        .map(|((folder, name), mut files)| {
            files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
            ShippedMember {
                folder: folder.to_owned(),
                name: name.to_owned(),
                files,
            }
        })
        .collect())
}

/// Only the members of the requested top-level folder, not a path or prefix match.
pub fn shipped_members_under(
    decl: &Declaration,
    folder: &str,
) -> Result<Vec<ShippedMember>, Refusal> {
    if !valid_segment(folder) || folder.contains("..") {
        return Err(Refusal::new(
            words::FILE_PATH,
            format!("{folder:?} is not a plain member folder name"),
        ));
    }
    let mut members = shipped_members(decl)?;
    members.retain(|member| member.folder == folder);
    Ok(members)
}

/// Pin the member's identity and relative file hashes, independent of declaration order.
pub fn member_digest(member: &ShippedMember) -> ContentHash {
    let mut files: Vec<_> = member
        .files
        .iter()
        .map(|entry| (&entry.rel_path, entry.file.hash))
        .collect();
    files.sort_unstable();
    let tree = (&member.folder, &member.name, files);
    ContentHash::of(&form::encode(&tree).expect("a member holds only paths and hashes"))
}
