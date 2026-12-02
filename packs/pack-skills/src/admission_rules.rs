// PORTED FROM crates/oneiron/src/skill_hub/admission_view.rs @ fc850abbb26 (lines 13-41)
// PORTED FROM crates/oneiron/src/skill_hub/admission_guard.rs @ fc850abbb26 (lines 252-257, 405-476)
//! The admission of a skill and the authority of taken text, as rules over values: trust changes how an ask reads
//! and never whether a thing may land (ARCH-0053 #r4b-hubs-h); a project's fork of a tree skill goes in force only
//! when it changes nothing but its tree and its name and version lines, on a strict held-out win.

use std::collections::BTreeMap;

use crate::fork_identity::{FrontmatterFault, source_frontmatter};

/// The trust tier of the hub a skill was taken from. // NAMES[hubs]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubTrust {
    Verified,
    Community,
    Untrusted,
}

/// How an ask reads, in rising friction. No value decides whether the candidate lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AskSurface {
    OneTap,
    SummarizedReview,
    FullReview,
}

/// The ask's surface: by the hub's trust, and a full review whenever the scan asks for a person's review.
pub fn ask_surface(trust: HubTrust, scan_asks_review: bool) -> AskSurface {
    if scan_asks_review {
        return AskSurface::FullReview;
    }
    match trust {
        HubTrust::Verified => AskSurface::OneTap,
        HubTrust::Community => AskSurface::SummarizedReview,
        HubTrust::Untrusted => AskSurface::FullReview,
    }
}

/// Whether held-out scores `before` (the version in force) and `after` (the fork) are a strict win: both within
/// [0, 1] (so neither is NaN) and `after` above `before`.
pub fn held_out_strict_win(before: f32, after: f32) -> bool {
    (0.0..=1.0).contains(&before) && (0.0..=1.0).contains(&after) && after > before
}

/// The file of a skill that holds its task-type tree. // NAMES[task-types]
pub const TASK_TYPE_TREE_FILE: &str = "task-type-tree.json";

/// Why two packages could not be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeEditFault {
    /// A `SKILL.md` that is no UTF-8 text.
    NotUtf8,
    /// A `SKILL.md` whose frontmatter does not read.
    Frontmatter(FrontmatterFault),
}

/// Whether `fork`'s files are `head`'s with only the task-type tree and `SKILL.md`'s `name:` and `version:` lines
/// changed, and the fork carries a tree. Files are `(path, bytes)`.
pub fn tree_only_edit(head: &[(&str, &[u8])], fork: &[(&str, &[u8])]) -> Result<bool, TreeEditFault> {
    let (base, edited) = (files_beside_tree(head), files_beside_tree(fork));
    if base.len() != edited.len() || !fork.iter().any(|(path, _)| *path == TASK_TYPE_TREE_FILE) {
        return Ok(false);
    }
    for (path, content) in base {
        let Some(other) = edited.get(path) else {
            return Ok(false);
        };
        let same =
            if path == "SKILL.md" { without_identity(content)? == without_identity(other)? } else { content == *other };
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A package's files other than its task-type tree, by path.
fn files_beside_tree<'a>(files: &[(&'a str, &'a [u8])]) -> BTreeMap<&'a str, &'a [u8]> {
    files.iter().filter(|(path, _)| *path != TASK_TYPE_TREE_FILE).map(|(path, content)| (*path, *content)).collect()
}

/// `SKILL.md` without its frontmatter `name:` and `version:` lines, the two a tree fork may change; with no
/// frontmatter, as it is.
fn without_identity(content: &[u8]) -> Result<String, TreeEditFault> {
    let text = std::str::from_utf8(content).map_err(|_| TreeEditFault::NotUtf8)?;
    let Some(front) = source_frontmatter(text).map_err(TreeEditFault::Frontmatter)? else {
        return Ok(text.to_owned());
    };
    let kept: Vec<&str> =
        front.split('\n').filter(|line| !line.starts_with("name:") && !line.starts_with("version:")).collect();
    Ok(format!("{}\n---\n{}", kept.join("\n"), &text[4 + front.len() + 5..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trust changes how the ask reads; a scan that asks for review always reads in full.
    #[test]
    fn trust_shapes_the_ask_and_the_scan_raises_it() {
        assert_eq!(ask_surface(HubTrust::Verified, false), AskSurface::OneTap);
        assert_eq!(ask_surface(HubTrust::Community, false), AskSurface::SummarizedReview);
        assert_eq!(ask_surface(HubTrust::Untrusted, false), AskSurface::FullReview);
        assert_eq!(ask_surface(HubTrust::Verified, true), AskSurface::FullReview);
    }

    #[test]
    fn only_a_strict_win_within_bounds_admits() {
        assert!(held_out_strict_win(0.4, 0.5));
        assert!(!held_out_strict_win(0.5, 0.5));
        assert!(!held_out_strict_win(0.5, 0.4));
        assert!(!held_out_strict_win(0.4, 1.5));
        assert!(!held_out_strict_win(f32::NAN, 0.9));
        assert!(!held_out_strict_win(-0.1, 0.9));
    }

    #[test]
    fn a_tree_fork_changes_only_its_tree_name_and_version() {
        let head_md: &[u8] = b"---\nname: team-shape\nversion: 1\ndescription: d\n---\nbody\n";
        let fork_md: &[u8] = b"---\nname: team-shape.project.ab\nversion: 2\ndescription: d\n---\nbody\n";
        let head = [("SKILL.md", head_md), ("notes.md", &b"n"[..]), (TASK_TYPE_TREE_FILE, &b"{}"[..])];
        let fork = [("SKILL.md", fork_md), ("notes.md", &b"n"[..]), (TASK_TYPE_TREE_FILE, &b"{\"x\":1}"[..])];
        assert_eq!(tree_only_edit(&head, &fork), Ok(true));
        let other_desc: &[u8] = b"---\nname: x\nversion: 2\ndescription: changed\n---\nbody\n";
        assert_eq!(tree_only_edit(&head, &[("SKILL.md", other_desc), ("notes.md", b"n"), (TASK_TYPE_TREE_FILE, b"{}")]), Ok(false));
        assert_eq!(tree_only_edit(&head, &[("SKILL.md", fork_md), ("notes.md", b"changed"), (TASK_TYPE_TREE_FILE, b"{}")]), Ok(false));
        assert_eq!(tree_only_edit(&head, &[("SKILL.md", fork_md), ("notes.md", b"n")]), Ok(false));
        assert_eq!(tree_only_edit(&head, &[("SKILL.md", fork_md), ("other.md", b"n"), (TASK_TYPE_TREE_FILE, b"{}")]), Ok(false));
        assert_eq!(
            tree_only_edit(&head, &[("SKILL.md", &b"\xff"[..]), ("notes.md", b"n"), (TASK_TYPE_TREE_FILE, b"{}")]),
            Err(TreeEditFault::NotUtf8)
        );
    }
}
