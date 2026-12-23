//! The forms of `skills` this pack reads a version with, written once in the crate `forms-skills`.

pub use forms_skills::{FilePart, GetArgs, Got, SkillState};

/// The file every version of a skill has beside those `skills.get` lists.
pub const SKILL_FILE: &str = "SKILL.md";
