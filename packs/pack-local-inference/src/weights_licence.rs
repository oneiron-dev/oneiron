// PORTED FROM crates/oneiron-server/src/model_artifacts/licence.rs (lines 23-107 the classes and the table,
// 186-231 the admission) @ fc850abbb26
//! THE LICENCE LINE. Which licence asks the person's yes before a want is taken. The class of a licence comes from
//! the table alone, compared without ASCII case after trimming; an id not in it is `Unknown` (so is the card's
//! catch-all `other`). A pin cannot call its own licence permissive: it names the id, never the class.
//!
//! Ruling (b) of the brief changes the old outcome, not the table: a licence is a third party's term, so nothing is
//! REFUSED for it. Where the old code refused (non-commercial and unknown without the owner's key; conditional
//! without a named decision), the want is answered `local.licence_shown` with the licence's line, and the same want
//! with the person's yes is taken. The person's yes is the "decision" the old conditional class asked a manifest
//! to name. `local.licences.noncommercial` true takes a non-commercial or unknown licence without the yes, as the
//! old `models.install.allow_noncommercial_licences` admitted it; it never stood for a conditional one.
//! Not kept: the vault handle the old policy was read through (the Setting comes in the act's values), the log line.

use crate::forms::Licence;

/// How a licence id is treated (old `LicenceClass`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenceClass {
    /// Commercial use and redistribution with notices: taken with no yes.
    Permissive,
    /// Usable on terms that need an individual decision: the person's yes.
    Conditional,
    /// No use for money.
    NonCommercial,
    /// Not in the table.
    Unknown,
}

impl LicenceClass {
    /// The old words of each class.
    pub fn as_str(self) -> &'static str {
        match self {
            LicenceClass::Permissive => "permissive",
            LicenceClass::Conditional => "conditional",
            LicenceClass::NonCommercial => "non-commercial",
            LicenceClass::Unknown => "unknown",
        }
    }
}

/// Every licence id the old build classified, as model cards declare them (`license:`). Kept row for row.
pub const LICENCE_CLASSES: &[(&str, LicenceClass)] = &[
    ("apache-2.0", LicenceClass::Permissive),
    ("mit", LicenceClass::Permissive),
    ("bsd-2-clause", LicenceClass::Permissive),
    ("bsd-3-clause", LicenceClass::Permissive),
    ("isc", LicenceClass::Permissive),
    ("cc0-1.0", LicenceClass::Permissive),
    ("cc-by-4.0", LicenceClass::Permissive),
    ("unlicense", LicenceClass::Permissive),
    ("openrail", LicenceClass::Conditional),
    ("openrail++", LicenceClass::Conditional),
    ("creativeml-openrail-m", LicenceClass::Conditional),
    ("bigscience-openrail-m", LicenceClass::Conditional),
    ("llama2", LicenceClass::Conditional),
    ("llama3", LicenceClass::Conditional),
    ("llama3.1", LicenceClass::Conditional),
    ("llama3.2", LicenceClass::Conditional),
    ("llama3.3", LicenceClass::Conditional),
    ("llama4", LicenceClass::Conditional),
    ("gemma", LicenceClass::Conditional),
    ("cc-by-sa-4.0", LicenceClass::Conditional),
    ("mpl-2.0", LicenceClass::Conditional),
    ("lgpl-3.0", LicenceClass::Conditional),
    ("gpl-3.0", LicenceClass::Conditional),
    ("agpl-3.0", LicenceClass::Conditional),
    ("cc-by-nc-2.0", LicenceClass::NonCommercial),
    ("cc-by-nc-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-4.0", LicenceClass::NonCommercial),
    ("cc-by-nc-nd-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-nd-4.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-2.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-4.0", LicenceClass::NonCommercial),
];

/// The class of a licence id; `Unknown` when the table does not name it.
pub fn classify(id: &str) -> LicenceClass {
    let id = id.trim();
    LICENCE_CLASSES.iter().find(|(known, _)| known.eq_ignore_ascii_case(id)).map_or(LicenceClass::Unknown, |(_, class)| *class)
}

/// The one plain line shown to the person: the model, the licence, its class and the reason in words.
pub fn licence_line(model: &str, licence: &Licence) -> String {
    let class = classify(&licence.id);
    let reason = match class {
        LicenceClass::Permissive => "it allows use for money and sharing with its notices",
        LicenceClass::Conditional => "its terms ask a decision of yours; read them in the pinned file",
        LicenceClass::NonCommercial => "its terms allow no use for money",
        LicenceClass::Unknown => "this build does not know its terms; read them in the pinned file",
    };
    format!("{model}: licence {} ({}), file {}: {reason}", licence.id.trim(), class.as_str(), licence.file)
}

/// What a want is answered for its licence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LicenceAnswer {
    /// The want is taken; `yes_given` says that the person's yes after the line was what took it.
    Taken { class: LicenceClass, yes_given: bool },
    /// Answer `local.licence_shown` with this line; the same want with the person's yes is taken.
    ShowFirst { line: String },
}

/// The admission of a want's licence (old `admit_terms`), under ruling (b): never a refusal.
pub fn admit_want(model: &str, licence: &Licence, noncommercial_without_yes: bool, yes: bool) -> LicenceAnswer {
    let class = classify(&licence.id);
    let needs_yes = match class {
        LicenceClass::Permissive => false,
        LicenceClass::Conditional => true,
        LicenceClass::NonCommercial | LicenceClass::Unknown => !noncommercial_without_yes,
    };
    match (needs_yes, yes) {
        (false, _) => LicenceAnswer::Taken { class, yes_given: false },
        (true, true) => LicenceAnswer::Taken { class, yes_given: true },
        (true, false) => LicenceAnswer::ShowFirst { line: licence_line(model, licence) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn licence(id: &str) -> Licence {
        Licence { id: id.into(), file: "LICENSE".into() }
    }

    #[test]
    fn the_class_comes_from_the_table_alone_without_case_and_with_trimming() {
        assert_eq!(classify("Apache-2.0"), LicenceClass::Permissive);
        assert_eq!(classify("  mit "), LicenceClass::Permissive);
        assert_eq!(classify("LLAMA3.1"), LicenceClass::Conditional);
        assert_eq!(classify("cc-by-nc-4.0"), LicenceClass::NonCommercial);
        assert_eq!(classify("other"), LicenceClass::Unknown);
        assert_eq!(classify(""), LicenceClass::Unknown);
    }

    #[test]
    fn a_permissive_licence_is_taken_with_no_yes() {
        assert_eq!(admit_want("m", &licence("apache-2.0"), false, false), LicenceAnswer::Taken { class: LicenceClass::Permissive, yes_given: false });
    }

    #[test]
    fn a_conditional_licence_is_shown_and_taken_on_the_yes_whatever_the_setting() {
        for setting in [false, true] {
            assert!(matches!(admit_want("m", &licence("gemma"), setting, false), LicenceAnswer::ShowFirst { .. }));
            assert_eq!(admit_want("m", &licence("gemma"), setting, true), LicenceAnswer::Taken { class: LicenceClass::Conditional, yes_given: true });
        }
    }

    #[test]
    fn the_setting_takes_a_noncommercial_or_unknown_licence_without_the_yes() {
        for id in ["cc-by-nc-4.0", "other"] {
            assert!(matches!(admit_want("m", &licence(id), false, false), LicenceAnswer::ShowFirst { .. }));
            assert!(matches!(admit_want("m", &licence(id), true, false), LicenceAnswer::Taken { yes_given: false, .. }));
        }
    }

    proptest! {
        /// Ruling (b): no licence, class or Setting ends in a refusal: a want with the yes is always taken.
        #[test]
        fn a_want_with_the_yes_is_always_taken(id in "\\PC{0,40}", setting: bool) {
            let taken = matches!(admit_want("m", &licence(&id), setting, true), LicenceAnswer::Taken { .. });
            prop_assert!(taken);
        }

        /// The line names the model, the id and the class, and it is one line.
        #[test]
        fn the_line_is_one_line_naming_the_licence(id in "[a-z0-9.+-]{1,30}") {
            let line = licence_line("org-model", &licence(&id));
            prop_assert!(!line.contains('\n'));
            prop_assert!(line.contains("org-model") && line.contains(&id) && line.contains(classify(&id).as_str()));
        }

        /// Case never changes the class (the old `eq_ignore_ascii_case`).
        #[test]
        fn case_never_changes_the_class(index in 0..LICENCE_CLASSES.len()) {
            let (id, class) = LICENCE_CLASSES[index];
            prop_assert_eq!(classify(&id.to_ascii_uppercase()), class);
        }
    }
}
